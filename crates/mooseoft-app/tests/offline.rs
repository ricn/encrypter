use anyhow::Result;
use mooseoft_app::*;
use std::{fs, io::Read};
use tempfile::tempdir;

fn pass() -> Option<SecretString> {
    Some(SecretString::from("test vault passphrase"))
}
fn owner() -> Result<Recovery> {
    Recovery::derive(&new_phrase()?)
}

#[test]
fn contacts_archives_and_clean_device_recovery() -> Result<()> {
    let tmp = tempdir()?;
    let alice = Profile::create(tmp.path(), "Alice", &owner()?, pass())?;
    let bob_words = new_phrase()?;
    let bob_owner = || Recovery::derive(&bob_words);
    let bob = Profile::create(tmp.path(), "Bob", &bob_owner()?, pass())?;
    assert!(Profile::select(tmp.path(), None).is_err());
    let a = alice.unlock(pass())?;
    let b = bob.unlock(pass())?;
    assert!(bob.unlock(Some("invalid".into())).is_err());
    let bob_id = bob.card.fingerprint();
    alice.import(&bob.introduction(&b)?, None)?;
    let mut cipher = Vec::new();
    let encrypt = |out: &mut Vec<u8>, keep: bool| {
        alice.encrypt(
            &a,
            &b"report"[..],
            Destination::Stream(out),
            "a.txt",
            &["Bob".into()],
            keep,
        )
    };
    assert!(encrypt(&mut cipher, true).is_err());
    assert!(
        alice
            .verify_contact("Bob", alice.card.fingerprint(), None)
            .is_err()
    );
    alice.verify_contact("Bob", bob_id, None)?;
    encrypt(&mut cipher, true)?;
    let mut opened = Vec::new();
    let own = ReaderIdentity::daily(&alice, &a)?;
    assert!(
        own.decrypt(
            &cipher[..],
            Destination::Stream(&mut opened),
            Report::require_verified
        )?
        .retained_copy
    );
    assert_eq!(opened, b"report");
    let mut no_sender = Vec::new();
    encrypt(&mut no_sender, false)?;
    assert!(
        own.decrypt(
            &no_sender[..],
            Destination::Stream(&mut Vec::new()),
            Report::require_verified
        )
        .is_err()
    );

    let daily = ReaderIdentity::daily(&bob, &b)?;
    let out = tmp.path().join("out");
    assert!(
        daily
            .decrypt(
                &cipher[..],
                Destination::File(&out),
                Report::require_verified
            )
            .is_err()
    );
    assert!(!out.exists());
    let expired_card = mooseoft_identity::signed::sign(
        &(
            "mooseoft.contact.v1",
            0u64,
            30u64 * 86400,
            hex::encode(alice.card.evidence()),
        ),
        &a.signer(),
    )?;
    bob.import(&expired_card, Some("Alice from work"))?;
    bob.verify_contact("Alice from work", alice.card.fingerprint(), None)?;
    assert!(
        bob.contacts()?
            .resolve("Alice from work")?
            .1
            .for_encryption()
            .is_err()
    );
    let stale = daily.decrypt(
        &cipher[..],
        Destination::Stream(&mut Vec::new()),
        |_| Ok(()),
    )?;
    assert_eq!(
        stale.warnings,
        ["Valid signature; historical device status uncertain"]
    );
    bob.import(&alice.introduction(&a)?, None)?;
    let report = daily.decrypt(
        &cipher[..],
        Destination::File(&out),
        Report::require_verified,
    )?;
    assert_eq!(report.trusted_name.as_deref(), Some("Alice from work"));
    assert_eq!(fs::read(&out)?, b"report");
    assert!(
        daily
            .decrypt(
                &cipher[..],
                Destination::File(&out),
                Report::require_verified
            )
            .is_err()
    );
    let mut damaged = cipher.clone();
    *damaged.last_mut().unwrap() ^= 1;
    let mut pipe = Vec::new();
    assert!(
        daily
            .decrypt(&damaged[..], Destination::Stream(&mut pipe), |_| panic!(
                "reviewed invalid bytes"
            ))
            .is_err()
    );
    assert!(pipe.is_empty());

    // An additional age wrap alone grants no signed audience role.
    let stranger = owner()?;
    let mut inner = Vec::new();
    mooseoft_file::open_age(&cipher[..], &b.reading())?.read_to_end(&mut inner)?;
    let rewrapped = age::encrypt(&stranger.reading.to_public(), &inner)?;
    let err = ReaderIdentity::recovery(stranger, None)?
        .decrypt(&rewrapped[..], Destination::Stream(&mut pipe), |_| {
            panic!("reviewed ineligible audience")
        })
        .err()
        .unwrap();
    assert!(matches!(
        err.downcast_ref::<FileError>(),
        Some(FileError::WrongAudience)
    ));
    assert!(pipe.is_empty());

    // Only the words and ciphertext enter the replacement's home.
    let replacement_home = tempdir()?;
    let restored = Profile::create(replacement_home.path(), "Bob", &bob_owner()?, pass())?;
    assert_ne!(restored.card.head(), bob.card.head());
    let replacement = restored.unlock(pass())?;
    let archive = tmp.path().join("archive.moose.age");
    ReaderIdentity::recovery(bob_owner()?, Some(&restored))?.recover_archive(
        &cipher[..],
        &archive,
        &replacement,
        |r| {
            assert!(r.trusted_name.is_none() && !r.warnings.is_empty());
            Ok(())
        },
    )?;
    let later = Profile::select(replacement_home.path(), None)?;
    let reopened = later.unlock(pass())?;
    let saved = fs::read(&archive)?;
    let mut preserved = Vec::new();
    mooseoft_file::open_age(&saved[..], &reopened.reading())?.read_to_end(&mut preserved)?;
    assert_eq!(preserved, inner);
    ReaderIdentity::daily(&later, &reopened)?.decrypt(
        &saved[..],
        Destination::Stream(&mut pipe),
        |_| Ok(()),
    )?;
    assert_eq!(pipe, b"report");

    // Root-only confirmation cannot select between two valid recovery branches.
    restored.import(&alice.introduction(&a)?, None)?;
    restored.verify_contact("Alice", alice.card.fingerprint(), None)?;
    let mut reply = Vec::new();
    restored.encrypt(
        &replacement,
        &b"reply"[..],
        Destination::Stream(&mut reply),
        "reply",
        &["Alice".into()],
        false,
    )?;
    let mut denied = Vec::new();
    let result = own.decrypt(&reply[..], Destination::Stream(&mut denied), |r| {
        assert!(
            r.warnings
                .contains(&"Identity state conflicted; verification required")
        );
        r.require_verified()
    });
    assert!(result.is_err() && denied.is_empty());
    assert!(alice.contacts()?.resolve("Bob")?.1.conflicted());
    alice.import(&restored.introduction(&replacement)?, None)?;
    assert!(encrypt(&mut Vec::new(), false).is_err());
    assert!(alice.verify_contact("Bob", bob_id, None).is_err());
    alice.verify_contact(
        "Bob",
        bob_id,
        Some((&restored.card.state().generation, restored.card.head())),
    )?;
    assert_eq!(
        alice.contacts()?.resolve("Bob")?.1.for_encryption()?.head(),
        restored.card.head()
    );
    assert_eq!(alice.contacts()?.resolve("Bob")?.1.branches()?.len(), 2);
    Ok(())
}

#[test]
fn opens_retained_go_and_signed_archives_using_only_public_test_words() -> Result<()> {
    let vector: serde_json::Value =
        serde_json::from_str(include_str!("../../../testdata/identity/recovery-v1.json"))?;
    let words = parse_phrase(vector["mnemonic"].as_str().unwrap())?;
    let owner = Recovery::derive(&words)?;
    let message = include_bytes!("../../../testdata/age/message.txt");
    let mut out = Vec::new();
    raw_decrypt(
        &include_bytes!("../../../testdata/age/go-age-v1.age")[..],
        Destination::Stream(&mut out),
        &owner.reading,
    )?;
    assert_eq!(&out, message);
    out.clear();
    let reader = ReaderIdentity::recovery(owner, None)?;
    let archive = &include_bytes!("../../../testdata/packages/signed-v1.moose.age")[..];
    assert!(
        reader
            .decrypt(
                archive,
                Destination::Stream(&mut out),
                Report::require_verified
            )
            .is_err()
    );
    assert!(out.is_empty());
    let report = reader.decrypt(archive, Destination::Stream(&mut out), |r| {
        assert!(
            r.warnings
                .contains(&"Valid signature from an unverified identity")
        );
        Ok(())
    })?;
    assert!(!report.retained_copy);
    assert_eq!(&out, message);
    Ok(())
}

#[test]
fn archive_recovery_rejects_invalid_framing_before_reading_the_tail() -> Result<()> {
    let home = tempdir()?;
    let recovery = owner()?;
    let profile = Profile::create(home.path(), "Owner", &recovery, pass())?;
    let device = profile.unlock(pass())?;
    let key = recovery.reading.to_public();
    let reader = ReaderIdentity::recovery(recovery, Some(&profile))?;
    let dest = home.path().join("archive");
    for (prefix, expected) in [
        (&b"raw data"[..], "expected a signed Mooseoft v1 package"),
        (
            &b"MOOSEPK\x01\xff\xff\xff\xff"[..],
            "package block exceeds limit",
        ),
    ] {
        let mut plaintext = vec![0u8; 1024 * 1024];
        plaintext[..prefix.len()].copy_from_slice(prefix);
        let encrypted = age::encrypt(&key, &plaintext)?;
        let mut input = std::io::Cursor::new(&encrypted);
        let result = reader.recover_archive(&mut input, &dest, &device, |_| {
            panic!("reviewed invalid package")
        });
        assert_eq!(
            result
                .err()
                .expect("invalid package was accepted")
                .to_string(),
            expected
        );
        // Allow age to authenticate its first 64 KiB chunk and buffer ciphertext.
        assert!(input.position() <= 128 * 1024);
        assert!(!dest.exists());
    }
    Ok(())
}
