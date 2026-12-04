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
fn rejected_collection_leaves_contact_state_unchanged_in_both_recovery_paths() -> Result<()> {
    use mooseoft_file::{PackageSource, protect_payload};
    let home = tempdir()?;
    let replacement_home = tempdir()?;
    let root = owner()?;
    let alice = Profile::create(home.path(), "Alice", &owner()?, pass())?;
    let device = alice.unlock(pass())?;
    let bob = Profile::create(home.path(), "Bob", &root, pass())?;
    alice.import(&bob.introduction(&bob.unlock(pass())?)?, None)?;
    alice.confirm_device("Bob", bob.card.head())?;
    let fork = Profile::create(replacement_home.path(), "Bob", &root, pass())?;
    let mut invalid = Vec::new();
    protect_payload(
        PackageSource::VerifiedCollection(&mut &b"incomplete tar"[..]),
        &mut invalid,
        "folder",
        &fork.card,
        &fork.unlock(pass())?,
        std::slice::from_ref(&alice.card),
        false,
    )?;
    let path = alice.path().with_extension("contacts");
    let before = fs::read(&path)?;
    let reader = ReaderIdentity::daily(&alice, &device)?;
    assert!(reader.check_file(&invalid[..]).is_err());
    assert!(reader.check_archive(&invalid[..], &device).is_err());
    assert_eq!(fs::read(path)?, before);
    Ok(())
}

#[test]
fn replacement_and_exposure_survive_replay_and_restart() -> Result<()> {
    let home = tempdir()?;
    let clean = tempdir()?;
    let root = owner()?;
    let alice = Profile::create(home.path(), "Alice", &owner()?, pass())?;
    let old = Profile::create(home.path(), "Bob", &root, pass())?;
    let old_card = old.introduction(&old.unlock(pass())?)?;
    let id = old.card.fingerprint();
    alice.import(&old_card, None)?;
    alice.confirm_device("Bob", old.card.head())?;
    let new =
        Profile::create_replacement(clean.path(), "Bob", &root, pass(), Some(old.card.head()))?;
    let update = new.introduction(&new.unlock(pass())?)?;
    assert!(
        owner()?
            .authorize_replacement(old.card.head(), &new.card)
            .is_err()
    );
    let other = Profile::create(home.path(), "Other", &owner()?, pass())?;
    let proof = root.authorize_replacement(old.card.head(), &new.card)?;
    assert!(
        old.card.replaced_device(&proof).is_err() && other.card.replaced_device(&proof).is_err()
    );
    alice.import(&update, None)?;
    assert!(
        alice
            .contacts()?
            .resolve("Bob")?
            .1
            .for_encryption()
            .is_err()
    );
    assert!(alice.confirm_device("Bob", old.card.head()).is_err());
    alice.confirm_device("Bob", new.card.head())?;
    alice.import(&old_card, None)?;
    alice.import(&update, None)?;
    let alice = Profile::load(home.path(), alice.card.fingerprint())?;
    assert_eq!(
        alice.contacts()?.resolve("Bob")?.1.for_encryption()?.head(),
        new.card.head()
    );
    let mut latest = Vec::new();
    alice.encrypt(
        &alice.unlock(pass())?,
        &b"after replacement"[..],
        Destination::Stream(&mut latest),
        "letter",
        &["Bob".into()],
        false,
    )?;
    assert!(
        ReaderIdentity::daily(&old, &old.unlock(pass())?)?
            .check_file(&latest[..])
            .is_err()
    );
    assert!(
        ReaderIdentity::daily(&new, &new.unlock(pass())?)?
            .check_file(&latest[..])
            .is_ok()
    );
    assert!(
        alice
            .retire_checked(id, old.card.head(), Retirement::LostDevice)
            .is_err()
    );
    alice.retire_checked(id, new.card.head(), Retirement::ExposedIdentity)?;
    alice.import(&update, None)?;
    assert!(alice.confirm_device(id, new.card.head()).is_err());
    let fresh = Profile::create(clean.path(), "Bob", &owner()?, pass())?;
    alice.import(&fresh.introduction(&fresh.unlock(pass())?)?, None)?;
    alice.confirm_device("Bob", fresh.card.head())?;
    assert_eq!(
        alice.contacts()?.resolve("Bob")?.0,
        fresh.card.fingerprint()
    );
    assert!(
        alice
            .contacts()?
            .by_root(id)
            .unwrap()
            .for_encryption()
            .is_err()
    );
    Ok(())
}

#[test]
fn new_personal_archives_open_only_with_fresh_credentials() -> Result<()> {
    let folder = tempdir()?;
    let words = format!("{}art", "abandon ".repeat(23));
    let old_owner = Recovery::from_paper(&format!("v1: {words}"))?;
    assert!(Recovery::from_paper(&format!("v9: {words}")).is_err());
    let old = Profile::create(folder.path(), "Earlier", &old_owner, pass())?;
    let old_device = old.unlock(pass())?;
    old.retire_exposed_identity()?;
    assert!(old.introduction(&old_device).is_err());
    assert!(
        old.encrypt(
            &old_device,
            &b"x"[..],
            Destination::Stream(&mut Vec::new()),
            "x",
            &[],
            false
        )
        .is_err()
    );
    let fresh_owner = owner()?;
    let fresh = Profile::create(folder.path(), "Fresh", &fresh_owner, pass())?;
    let device = fresh.unlock(pass())?;
    let archive_reader = ReaderIdentity::recovery(&old_owner, Some(&old))?;
    for (name, fixture) in [
        (
            "file",
            &include_bytes!("../../../testdata/packages/signed-v1.moose.age")[..],
        ),
        (
            "folder",
            &include_bytes!("../../../testdata/packages/collection-v1.moose.age")[..],
        ),
    ] {
        assert!(archive_reader.check_archive(fixture, &old_device).is_err());
        let mut checked = archive_reader.check_file(fixture)?;
        let out = folder.path().join(name);
        assert!(
            checked
                .protect_personal_copy(&fresh, &device, &out, Report::require_verified)
                .is_err()
        );
        assert!(!out.exists());
        checked.protect_personal_copy(&fresh, &device, &out, |_| Ok(()))?;
        let bytes = fs::read(&out)?;
        assert!(archive_reader.check_file(&bytes[..]).is_err());
        let mut result =
            ReaderIdentity::recovery(&fresh_owner, Some(&fresh))?.check_file(&bytes[..])?;
        result.report().require_verified()?;
        assert_eq!(result.report().fingerprint, fresh.card.fingerprint());
        assert_eq!(result.report().name, checked.report().name);
        if name == "file" {
            let mut plain = Vec::new();
            result.save(Destination::Stream(&mut plain), Report::require_verified)?;
            assert_eq!(plain, include_bytes!("../../../testdata/age/message.txt"));
        } else {
            let tree = folder.path().join("tree");
            result.save(Destination::Directory(&tree), Report::require_verified)?;
            assert!(tree.join("Photos/Summer/Empty").is_dir());
            assert_eq!(fs::read(tree.join("Letter.txt"))?, b"Hello!\n");
        }
    }
    Ok(())
}

#[test]
fn unknown_formats_cannot_change_pins_or_select_another_profile() -> Result<()> {
    use mooseoft_identity::signed;

    let home = tempdir()?;
    let alice = Profile::create(home.path(), "Alice", &owner()?, pass())?;
    let bob = Profile::create(home.path(), "Bob", &owner()?, pass())?;
    let b = bob.unlock(pass())?;
    let introduction = bob.introduction(&b)?;
    alice.import(&introduction, None)?;
    alice.confirm_device("Bob", bob.card.head())?;
    let book_path = alice.path().with_extension("contacts");
    let pinned = fs::read(&book_path)?;

    // The future layout is deliberately incompatible with the v1 payload struct.
    let new_card = signed::sign(&("mooseoft.contact.v99", 7), &b.signer()?)?;
    assert!(
        alice
            .import(&new_card, None)
            .err()
            .unwrap()
            .to_string()
            .contains("mooseoft.contact.v99")
    );
    let new_membership = signed::sign(&("mooseoft.membership.v99", 7), &b.signer()?)?;
    assert!(
        Card::verify(&new_membership)
            .err()
            .unwrap()
            .to_string()
            .contains("mooseoft.membership.v99")
    );
    assert!(alice.import(bob.card.evidence(), None).is_err());
    assert_eq!(fs::read(&book_path)?, pinned);

    let future_book = br#"{"format":"mooseoft.contact-book","version":99,"data":["new layout"]}"#;
    fs::write(&book_path, future_book)?;
    let err = alice.import(&introduction, None).err().unwrap();
    assert!(matches!(
        err.downcast_ref(),
        Some(UnsupportedLocalFormat::Version { version: 99, .. })
    ));
    assert_eq!(fs::read(&book_path)?, future_book);

    let future_profile = br#"{"format":"mooseoft.profile","version":99,"data":["new layout"]}"#;
    fs::write(bob.path(), future_profile)?;
    let err = Profile::select(home.path(), None)
        .err()
        .expect("ambiguous profile selection");
    assert!(matches!(
        err.downcast_ref(),
        Some(UnsupportedLocalFormat::Version { version: 99, .. })
    ));
    assert!(Profile::select(home.path(), Some(alice.card.fingerprint())).is_ok());
    assert_eq!(fs::read(bob.path())?, future_profile);
    Ok(())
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
    assert!(alice.confirm_device("Bob", alice.card.head()).is_err());
    alice.confirm_device("Bob", bob.card.head())?;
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
            serde_bytes::Bytes::new(alice.card.evidence()),
        ),
        &a.signer()?,
    )?;
    bob.import(&expired_card, Some("Alice from work"))?;
    bob.confirm_device("Alice from work", alice.card.head())?;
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

    // Transplanting a current package into age fails even for the intended reader.
    // Adding a valid current wrap for a stranger still grants no signed role.
    let stranger = owner()?;
    let mut inner = Vec::new();
    mooseoft_file::open_signed(&cipher[..], &b.signed_reading()?)?.read_to_end(&mut inner)?;
    let weaker = age::encrypt(&b.reading().to_public(), &inner)?;
    assert!(
        daily
            .check_file(&weaker[..])
            .err()
            .unwrap()
            .to_string()
            .contains("suite mismatch")
    );
    let mut rewrapped = Vec::new();
    mooseoft_file::encrypt_signed(
        &[stranger.signed_reading.to_public()],
        &mut rewrapped,
        |w| Ok(w.write_all(&inner)?),
    )?;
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
    mooseoft_file::open_signed(&saved[..], &reopened.signed_reading()?)?
        .read_to_end(&mut preserved)?;
    assert_eq!(preserved, inner);
    ReaderIdentity::daily(&later, &reopened)?.decrypt(
        &saved[..],
        Destination::Stream(&mut pipe),
        |_| Ok(()),
    )?;
    assert_eq!(pipe, b"report");

    // Root-only confirmation cannot select between two valid recovery branches.
    restored.import(&alice.introduction(&a)?, None)?;
    restored.confirm_device("Alice", alice.card.head())?;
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
    assert!(alice.confirm_device("Bob", bob_id).is_err());
    alice.confirm_device("Bob", restored.card.head())?;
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
    let prototype = include_bytes!("../../../testdata/packages/rejected-ed25519.moose.age");
    let error = reader
        .decrypt(&prototype[..], Destination::Stream(&mut out), |_| {
            panic!("prototype signature reached sender review")
        })
        .err()
        .expect("prototype signature must be rejected");
    assert!(error.to_string().contains("signature format"));
    assert!(out.is_empty());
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
        (&b"raw data"[..], "expected a signed Mooseoft package"),
        (
            &b"MOOSEPK\x63"[..],
            "Unsupported Mooseoft package version 99.",
        ),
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

#[test]
fn trust_changes_while_reading_cancel_file_and_stream_publication() -> Result<()> {
    use std::{io, sync::mpsc, thread, time::Duration};

    // Let another operation commit its update after recipient selection and
    // before EOF. A bounded wait also catches holding the lock while reading.
    struct PausedInput(mpsc::Sender<()>, mpsc::Receiver<()>);
    impl Read for PausedInput {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.send(()).map_err(io::Error::other)?;
            self.1
                .recv_timeout(Duration::from_secs(10))
                .map_err(io::Error::other)?;
            Ok(0)
        }
    }

    let home = tempdir()?;
    let other_home = tempdir()?;
    let sender = Profile::create(home.path(), "Sender", &owner()?, pass())?;
    let device = sender.unlock(pass())?;
    let recipient_owner = owner()?;
    let original = Profile::create(home.path(), "Recipient", &recipient_owner, pass())?;
    let replacement = Profile::create(other_home.path(), "Recipient", &recipient_owner, pass())?;

    sender.import(&original.introduction(&original.unlock(pass())?)?, None)?;
    sender.confirm_device("Recipient", original.card.head())?;
    let introduction = replacement.introduction(&replacement.unlock(pass())?)?;
    let checkpoint = |card: &Card| sender.confirm_device("Recipient", card.head());

    let destination_dir = tempdir()?;
    let path = destination_dir.path().join("pending.age");
    let mut stream = Vec::new();
    let to = ["Recipient".to_owned()];
    for select_replacement in [false, true] {
        if select_replacement {
            checkpoint(&original.card)?;
        }
        let destination = if select_replacement {
            Destination::Stream(&mut stream)
        } else {
            Destination::File(&path)
        };
        thread::scope(|scope| -> Result<()> {
            let (at_read, start_update) = mpsc::channel();
            let (updated, resume) = mpsc::channel();
            let sender = &sender;
            let introduction = &introduction;
            let next = &replacement.card;
            let directory = destination_dir.path();
            let update = scope.spawn(move || -> Result<()> {
                start_update.recv_timeout(Duration::from_secs(10))?;
                assert!(fs::read_dir(directory)?.next().is_none());
                if select_replacement {
                    checkpoint(next)?;
                } else {
                    sender.import(introduction, None)?;
                }
                updated.send(())?;
                Ok(())
            });
            let result = sender.encrypt(
                &device,
                PausedInput(at_read, resume),
                destination,
                "data",
                &to,
                false,
            );
            update.join().unwrap()?;
            let message = result.unwrap_err().to_string();
            assert!(
                message.contains(if select_replacement {
                    "membership changed during encryption"
                } else {
                    "conflicting membership"
                }),
                "{message}"
            );
            Ok(())
        })?;
        assert!(!path.exists() && stream.is_empty());
    }
    sender.encrypt(
        &device,
        &b"retry"[..],
        Destination::File(&path),
        "data",
        &to,
        false,
    )?;
    let replacement_reader = ReaderIdentity::daily(&replacement, &replacement.unlock(pass())?)?;
    replacement_reader.decrypt(
        fs::File::open(path)?,
        Destination::Stream(&mut stream),
        |_| Ok(()),
    )?;
    assert_eq!(stream, b"retry");
    Ok(())
}

#[test]
fn staging_limits_apply_to_content_and_to_the_entire_recovered_archive() -> Result<()> {
    let home = tempdir()?;
    let owner = owner()?;
    let profile = Profile::create(home.path(), "Reader", &owner, pass())?;
    let device = profile.unlock(pass())?;
    // Span more than one frame so the budget must accumulate across writes.
    let data = vec![19; 65537];
    let mut archive = Vec::new();
    profile.encrypt(
        &device,
        data.as_slice(),
        Destination::Stream(&mut archive),
        "test",
        &[],
        false,
    )?;
    let mut inner = Vec::new();
    mooseoft_file::open_signed(archive.as_slice(), &owner.signed_reading)?
        .read_to_end(&mut inner)?;
    let reader = |limit| -> Result<_> {
        Ok(ReaderIdentity::daily(&profile, &device)?.with_staging_limit(limit))
    };
    let path = home.path().join("restored.age");
    let mut output = Vec::new();
    let length = data.len() as u64;
    let inner_length = inner.len() as u64;
    assert!(inner_length > length);
    let error = reader(length - 1)?
        .decrypt(archive.as_slice(), Destination::Stream(&mut output), |_| {
            panic!("over-budget file reached review")
        })
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "temporary staging byte limit exceeded");
    assert!(output.is_empty());
    reader(length)?.decrypt(
        archive.as_slice(),
        Destination::Stream(&mut output),
        Report::require_verified,
    )?;
    assert_eq!(output, data);
    let error = reader(inner_length - 1)?
        .recover_archive(archive.as_slice(), &path, &device, |_| {
            panic!("over-budget archive reached review")
        })
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "temporary staging byte limit exceeded");
    assert!(!path.exists());
    reader(inner_length)?.recover_archive(
        archive.as_slice(),
        &path,
        &device,
        Report::require_verified,
    )?;
    let mut restored = Vec::new();
    mooseoft_file::open_signed(fs::File::open(&path)?, &owner.signed_reading)?
        .read_to_end(&mut restored)?;
    assert_eq!(restored, inner);

    // Raw age is an explicit, independently bounded compatibility format.
    output.clear();
    assert!(
        raw_decrypt_with_limit(
            &archive[..],
            Destination::Stream(&mut output),
            &owner.reading,
            inner_length
        )
        .is_err()
    );
    let raw = age::encrypt(&owner.reading.to_public(), &inner)?;
    assert!(
        raw_decrypt_with_limit(
            &raw[..],
            Destination::Stream(&mut output),
            &owner.reading,
            inner_length - 1
        )
        .is_err()
    );
    assert!(output.is_empty());
    raw_decrypt_with_limit(
        &raw[..],
        Destination::Stream(&mut output),
        &owner.reading,
        inner_length,
    )?;
    assert_eq!(output, inner);
    Ok(())
}

#[test]
fn an_open_sender_report_requires_new_approval_after_a_conflict() -> Result<()> {
    let home = tempdir()?;
    let replacement_home = tempdir()?;
    let identity = owner()?;
    let original = Profile::create(home.path(), "Alice", &identity, pass())?;
    let device = original.unlock(pass())?;
    let replacement = Profile::create(replacement_home.path(), "Alice", &identity, pass())?;
    let update = replacement.introduction(&replacement.unlock(pass())?)?;
    let mut cipher = Vec::new();
    original.encrypt(
        &device,
        &b"original"[..],
        Destination::Stream(&mut cipher),
        "data",
        &[],
        true,
    )?;
    let daily = ReaderIdentity::daily(&original, &device)?;
    let mut checked = daily.check_file(cipher.as_slice())?;
    let mut archive = ReaderIdentity::recovery(&identity, Some(&original))?
        .check_archive(cipher.as_slice(), &device)?;
    let destination = home.path().join("restored.age");

    let mut plain = Vec::new();
    let err = checked
        .save(Destination::Stream(&mut plain), |report| {
            report.require_verified()?;
            // Simulate a contact import in another client while the user is reviewing.
            original.import(&update, None)?;
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(err.downcast_ref(), Some(FileError::ReviewChanged)));
    assert!(plain.is_empty());
    let err = archive
        .save(Destination::File(&destination), Report::require_verified)
        .unwrap_err();
    assert!(matches!(err.downcast_ref(), Some(FileError::ReviewChanged)));
    assert!(!destination.exists());

    for report in [checked.report(), archive.report()] {
        assert!(report.warnings.contains(&WARN_CONFLICT));
    }
    assert!(
        checked
            .save(Destination::Stream(&mut plain), Report::require_verified)
            .is_err()
    );
    checked.save(Destination::Stream(&mut plain), |_| Ok(()))?;
    assert_eq!(plain, b"original");
    archive.save(Destination::File(&destination), |_| Ok(()))?;
    assert!(destination.is_file());

    // Recovery may start before another window enrolls a profile in the same folder.
    let clean = tempdir()?;
    let mut paper = ReaderIdentity::recovery(&identity, None)?
        .with_recovery_home(Some(clean.path()))
        .check_file(cipher.as_slice())?;
    assert!(!paper.report().warnings.contains(&WARN_CONFLICT));
    Profile::create(clean.path(), "Alice", &identity, pass())?;
    let mut pending = Vec::new();
    let err = paper
        .save(Destination::Stream(&mut pending), |_| Ok(()))
        .unwrap_err();
    assert!(matches!(err.downcast_ref(), Some(FileError::ReviewChanged)));
    assert!(paper.report().warnings.contains(&WARN_CONFLICT));
    assert!(pending.is_empty());
    Ok(())
}

#[test]
fn paper_restores_the_tree_and_rewrap_preserves_the_signed_collection() -> Result<()> {
    let source = tempdir()?;
    let photos = source.path().join("Photos");
    let empty = photos.join("Summer/Empty");
    fs::create_dir_all(&empty)?;
    let long = format!("{}.bin", "a".repeat(110));
    let bytes = (0..160_000).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    fs::write(photos.join("Summer").join(&long), &bytes)?;
    fs::write(photos.join("Empty file"), [])?;
    let letter = source.path().join("Letter.txt");
    fs::write(&letter, b"Hello!")?;
    let words = new_phrase()?;
    let cipher = {
        let home = tempdir()?;
        let p = Profile::create(home.path(), "Sender", &Recovery::derive(&words)?, pass())?;
        let selection = Collection::from_paths(&[letter, photos.clone()])?;
        let mut cipher = Vec::new();
        p.encrypt_collection(
            &p.unlock(pass())?,
            &selection,
            Destination::Stream(&mut cipher),
            "Delivery",
            &[],
            true,
        )?;
        let checked =
            ReaderIdentity::recovery(Recovery::derive(&words)?, None)?.check_file(&cipher[..])?;
        assert_eq!(checked.report().length, selection.staging_bytes());
        cipher
    };
    source.close()?;
    let scratch = tempdir()?;
    let new_tree = scratch.path().join("Paper restore");
    let reader = ReaderIdentity::recovery(Recovery::derive(&words)?, None)?;
    let mut checked = reader.check_file(&cipher[..])?;
    let index = checked.collection().unwrap();
    assert_eq!((index.file_count(), index.byte_length()), (3, 160_006));
    assert!(
        checked
            .save(Destination::Directory(&new_tree), Report::require_verified)
            .is_err()
    );
    assert!(!new_tree.exists());
    let mut stdout = Vec::new();
    assert!(
        checked
            .save(Destination::Stream(&mut stdout), |_| Ok(()))
            .is_err()
    );
    assert!(stdout.is_empty());
    checked.save(Destination::Directory(&new_tree), |_| Ok(()))?;
    let verify = |out: &std::path::Path| -> Result<()> {
        assert_eq!(fs::read(out.join("Photos/Summer").join(&long))?, bytes);
        assert!(out.join("Photos/Summer/Empty").is_dir());
        assert_eq!(fs::read_dir(out.join("Photos/Summer/Empty"))?.count(), 0);
        assert!(fs::read(out.join("Photos/Empty file"))?.is_empty());
        assert_eq!(fs::read(out.join("Letter.txt"))?, b"Hello!");
        Ok(())
    };
    verify(&new_tree)?;
    // A conflicting destination, a tight staging limit, or damaged ciphertext cannot publish a tree.
    assert!(
        checked
            .save(Destination::Directory(&new_tree), |_| Ok(()))
            .is_err()
    );
    let denied = scratch.path().join("denied");
    assert!(
        ReaderIdentity::recovery(Recovery::derive(&words)?, None)?
            .with_staging_limit(bytes.len() as u64)
            .decrypt(&cipher[..], Destination::Directory(&denied), |_| panic!(
                "unexpected review"
            ))
            .is_err()
    );
    let mut truncated = cipher.clone();
    truncated.pop();
    assert!(
        reader
            .decrypt(&truncated[..], Destination::Directory(&denied), |_| panic!(
                "unexpected review"
            ))
            .is_err()
    );
    assert!(!denied.exists());

    let new_home = tempdir()?;
    let owner = Recovery::derive(&words)?;
    let p = Profile::create(new_home.path(), "Replacement", &owner, pass())?;
    let device = p.unlock(pass())?;
    let archive = scratch.path().join("replacement.age");
    ReaderIdentity::recovery(&owner, Some(&p))?.recover_archive(
        &cipher[..],
        &archive,
        &device,
        |_| Ok(()),
    )?;
    let mut original = Vec::new();
    mooseoft_file::open_signed(&cipher[..], &owner.signed_reading)?.read_to_end(&mut original)?;
    let mut restored = Vec::new();
    mooseoft_file::open_signed(fs::File::open(&archive)?, &device.signed_reading()?)?
        .read_to_end(&mut restored)?;
    assert_eq!(original, restored);
    let daily = scratch.path().join("Daily restore");
    ReaderIdentity::daily(&p, &device)?.decrypt(
        fs::File::open(archive)?,
        Destination::Directory(&daily),
        |_| Ok(()),
    )?;
    verify(&daily)
}

#[test]
fn single_folder_exports_its_contents_including_an_empty_root() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("Project");
    fs::create_dir(&root)?;
    let words = owner()?;
    let p = Profile::create(dir.path(), "Owner", &words, pass())?;
    let device = p.unlock(pass())?;
    for (count, output) in [(0, "empty"), (1, "populated")] {
        if count == 1 {
            fs::write(root.join(".notes"), b"notes")?;
        }
        let plan = Collection::from_paths(std::slice::from_ref(&root))?;
        let mut cipher = Vec::new();
        p.encrypt_collection(
            &device,
            &plan,
            Destination::Stream(&mut cipher),
            plan.suggested_name(),
            &[],
            true,
        )?;
        let mut checked = ReaderIdentity::daily(&p, &device)?.check_file(&cipher[..])?;
        assert_eq!(checked.report().name, "Project");
        let out = dir.path().join(output);
        checked.save(Destination::Directory(&out), Report::require_verified)?;
        assert_eq!(fs::read_dir(&out)?.count(), count);
        if count == 1 {
            assert_eq!(fs::read(out.join(".notes"))?, b"notes");
        }
    }
    let mut cipher = Vec::new();
    let tar = [0; 1024];
    p.encrypt(
        &device,
        &tar[..],
        Destination::Stream(&mut cipher),
        "backup.tar",
        &[],
        true,
    )?;
    let mut checked = ReaderIdentity::daily(&p, &device)?.check_file(&cipher[..])?;
    assert!(checked.collection().is_none());
    let saved = dir.path().join("backup.tar");
    checked.save(Destination::File(&saved), Report::require_verified)?;
    assert_eq!(fs::read(saved)?, tar);
    Ok(())
}

#[cfg(unix)]
#[test]
fn changed_source_link_aborts_collection_encryption_before_publication() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempdir()?;
    let root = dir.path().join("Folder");
    fs::create_dir(&root)?;
    fs::write(root.join("selected"), b"public")?;
    let plan = Collection::from_paths(std::slice::from_ref(&root))?;
    fs::rename(root.join("selected"), dir.path().join("outside"))?;
    symlink(dir.path().join("outside"), root.join("selected"))?;
    assert!(Collection::from_paths(&[root]).is_err());
    let p = Profile::create(dir.path(), "Sender", &owner()?, pass())?;
    let out = dir.path().join("delivery.age");
    assert!(
        p.encrypt_collection(
            &p.unlock(pass())?,
            &plan,
            Destination::File(&out),
            "Folder",
            &[],
            true
        )
        .is_err()
    );
    assert!(!out.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn plans_a_deep_tree_with_a_small_file_descriptor_limit() -> Result<()> {
    use std::{path::PathBuf, process::Command};
    const CHILD: &str = "MOOSEOFT_TEST_DEEP_TREE";
    if let Some(path) = std::env::var_os(CHILD) {
        let collection = Collection::from_paths(&[PathBuf::from(path)])?;
        assert_eq!((collection.file_count(), collection.byte_length()), (1, 4));
        return Ok(());
    }

    let root = tempdir()?;
    let mut leaf = root.path().to_owned();
    for _ in 0..127 {
        leaf.push("d");
    }
    fs::create_dir_all(&leaf)?;
    fs::write(leaf.join("file"), b"deep")?;
    // Only the child gets a lower soft limit. Parallel tests and fixture cleanup
    // retain the test runner's original descriptor budget.
    let output = Command::new("sh")
        .args(["-c", r#"ulimit -n 64 && exec "$@""#, "sh"])
        .arg(std::env::current_exe()?)
        .args([
            "--exact",
            "plans_a_deep_tree_with_a_small_file_descriptor_limit",
            "--nocapture",
        ])
        .env(CHILD, root.path())
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn paper_opens_current_archive_with_an_older_device_profile_installed() -> Result<()> {
    let home = tempdir()?;
    let vector: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../testdata/identity/recovery-v1.json"
    ))?;
    let paper = Recovery::from_paper(vector["mnemonic"].as_str().unwrap())?;
    fs::write(
        home.path().join(format!("{}.profile", paper.fingerprint())),
        include_bytes!("../../../testdata/identity/legacy-v1.profile"),
    )?;
    let old = Profile::load(home.path(), &paper.fingerprint())?;
    assert!(old.card.needs_encryption_upgrade());
    let archive = include_bytes!("../../../testdata/packages/signed-v1.moose");
    for profile in [None, Some(&old)] {
        let mut out = Vec::new();
        ReaderIdentity::recovery(&paper, profile)?.decrypt(
            &archive[..],
            Destination::Stream(&mut out),
            |_| Ok(()),
        )?;
        assert_eq!(out, include_bytes!("../../../testdata/age/message.txt"));
    }
    Ok(())
}

#[test]
fn existing_profile_and_contact_upgrade_without_changing_paper_or_raw_age() -> Result<()> {
    let home = tempdir()?;
    let fixture = include_bytes!("../../../testdata/identity/legacy-v1.profile");
    let vector: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../testdata/identity/recovery-v1.json"
    ))?;
    let owner = Recovery::from_paper(vector["mnemonic"].as_str().unwrap())?;
    let vault = || Some(SecretString::from("public fixture"));
    let id = owner.fingerprint();
    let path = home.path().join(format!("{id}.profile"));
    fs::write(&path, fixture)?;
    let old = Profile::load(home.path(), &id)?;
    let old_device = old.unlock(vault())?;
    let saved_card = old.introduction(&old_device)?;
    let raw = age::encrypt(&old_device.reading().to_public(), b"old daily recipient")?;

    let peer = Profile::create(
        home.path(),
        "Peer",
        &Recovery::derive(&new_phrase()?)?,
        pass(),
    )?;
    let signer = peer.unlock(pass())?;
    peer.import(&saved_card, Some("Contact"))?;
    peer.confirm_device("Contact", old.card.head())?;
    let encrypt = |out: &mut Vec<u8>| {
        peer.encrypt(
            &signer,
            &b"upgrade"[..],
            Destination::Stream(out),
            "message",
            &["Contact".into()],
            false,
        )
    };
    let mut out = Vec::new();
    assert!(encrypt(&mut out).is_err());
    assert!(out.is_empty());
    // Choosing replacement in a restored folder must never retain the lost daily key,
    // even with the correct vault passphrase and the optional device code omitted.
    assert!(Profile::create_replacement(home.path(), "Owner", &owner, vault(), None).is_err());
    assert!(old.upgrade_encryption("Owner", &owner, pass()).is_err());
    assert_eq!(fs::read(&path)?, fixture);
    let clean = tempdir()?;
    let replacement = Profile::create_replacement(clean.path(), "Owner", &owner, vault(), None)?;
    assert_ne!(replacement.card.state().reading, old.card.state().reading);
    assert_eq!(replacement.card.state().recovery, old.card.state().recovery);
    let upgraded = old.upgrade_encryption("Owner", &owner, vault())?;
    assert_eq!(upgraded.card.fingerprint(), old.card.fingerprint());
    assert_eq!(upgraded.card.state().reading, old.card.state().reading);
    assert_eq!(upgraded.card.state().recovery, old.card.state().recovery);
    assert_ne!(upgraded.card.head(), old.card.head());
    let device = upgraded.unlock(vault())?;
    assert!(upgraded.contacts()?.by_root(&id).is_none());
    upgraded.import(&saved_card, None)?;
    let reopened = Profile::load(home.path(), &id)?;
    let book = reopened.contacts()?;
    let own = book.by_root(&id).unwrap();
    assert!(own.device_retired(old.card.head()));
    assert!(!own.conflicted());
    assert_eq!(own.selected_head(), Some(upgraded.card.head()));
    assert!(reopened.confirm_device(&id, old.card.head()).is_err());
    assert_eq!(
        age::decrypt(&device.reading(), &raw)?,
        b"old daily recipient"
    );

    peer.import(&upgraded.introduction(&device)?, None)?;
    assert!(encrypt(&mut out).is_err());
    assert!(out.is_empty());
    peer.confirm_device("Contact", upgraded.card.head())?;
    encrypt(&mut out)?;
    assert!(out.starts_with(mooseoft_file::ENVELOPE_PREFIX));
    for reader in [
        ReaderIdentity::daily(&upgraded, &device)?,
        ReaderIdentity::recovery(&owner, None)?,
    ] {
        let mut recovered = Vec::new();
        reader.decrypt(out.as_slice(), Destination::Stream(&mut recovered), |_| {
            Ok(())
        })?;
        assert_eq!(recovered, b"upgrade");
    }
    Ok(())
}

#[test]
fn restored_profile_remembers_retirement_without_its_contacts() -> Result<()> {
    for retirement in [Retirement::ExposedIdentity, Retirement::LostDevice] {
        let home = tempdir()?;
        let backup = tempdir()?;
        let alice = Profile::create(home.path(), "Alice", &owner()?, pass())?;
        let device = alice.unlock(pass())?;
        let mut archive = Vec::new();
        alice.encrypt(
            &device,
            &b"work"[..],
            Destination::Stream(&mut archive),
            "work",
            &[],
            false,
        )?;
        alice.retire_checked(alice.card.fingerprint(), alice.card.head(), retirement)?;
        let name = alice.path();
        let mut legacy: serde_json::Value = serde_json::from_slice(&fs::read(&name)?)?;
        let recorded = legacy["data"]
            .as_object_mut()
            .unwrap()
            .remove("self_retirement")
            .unwrap();
        // An installation whose older client recorded retirement only in its contact book
        // must persist the same restriction before it can be backed up as a standalone profile.
        fs::write(&name, serde_json::to_vec(&legacy)?)?;
        Profile::load(home.path(), alice.card.fingerprint())?;
        let migrated: serde_json::Value = serde_json::from_slice(&fs::read(&name)?)?;
        assert_eq!(migrated["data"]["self_retirement"], recorded);
        fs::copy(&name, backup.path().join(name.file_name().unwrap()))?;
        let restored = Profile::load(backup.path(), alice.card.fingerprint())?;
        let restored_device = restored.unlock(pass())?;
        assert!(restored.introduction(&restored_device).is_err());
        let mut output = Vec::new();
        assert!(
            restored
                .encrypt(
                    &restored_device,
                    &b"new"[..],
                    Destination::Stream(&mut output),
                    "new",
                    &[],
                    false
                )
                .is_err()
        );
        assert!(output.is_empty());
        ReaderIdentity::daily(&restored, &restored_device)?.decrypt(
            &archive[..],
            Destination::Stream(&mut output),
            |report| {
                assert!(report.requires_review());
                Ok(())
            },
        )?;
        assert_eq!(output, b"work");
    }
    Ok(())
}
