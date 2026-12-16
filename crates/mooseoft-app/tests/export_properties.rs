//! Generate only sizes, choices and revisions. Never give the test runner secret or file bytes.
use anyhow::Result;
use mooseoft_app::*;
use mooseoft_file::{encrypt_signed, open_signed, protect};
use proptest::{prelude::*, test_runner::RngSeed};
use std::{fs, io::Read};
use tempfile::tempdir;

fn cases(count: u32) -> ProptestConfig {
    ProptestConfig {
        cases: count,
        rng_seed: RngSeed::Fixed(47),
        failure_persistence: None,
        max_shrink_iters: 16,
        ..ProptestConfig::default()
    }
}

fn length() -> impl Strategy<Value = usize> {
    prop_oneof![Just(0), 1..8192usize, 65_535..=65_537usize]
}

fn contents(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

fn owner() -> Result<Recovery> {
    Recovery::derive(&new_phrase()?)
}

proptest! {
    #![proptest_config(cases(8))]

    #[test]
    fn only_approved_verified_bytes_leave_staging(len in length(), bit in 0..8u8) {
        check_file(len, bit).expect("file export property");
    }

    #[test]
    fn collection_members_round_trip(lengths in prop::collection::vec(length(), 1..=4)) {
        check_collection(&lengths).expect("collection export property");
    }
}

fn check_file(len: usize, bit: u8) -> Result<()> {
    let (device, sender) = Device::enroll(&owner()?, "Sender")?;
    let words = new_phrase()?;
    let recipient = Recovery::derive(&words)?;
    let (_, card) = Device::enroll(&recipient, "Reader")?;
    let data = contents(len);
    let mut archive = Vec::new();
    protect(
        &data[..],
        &mut archive,
        "report",
        &sender,
        &device,
        &[card],
        false,
    )?;
    let restored = Recovery::derive(&words)?;
    assert!(restored.fingerprint() == recipient.fingerprint());
    let reader = ReaderIdentity::recovery(&restored, None)?;
    let mut checked = reader.check_file(&archive[..])?;
    assert!(checked.report().requires_review() && checked.report().trusted_name.is_none());

    let home = tempdir()?;
    let path = home.path().join("export");
    let mut stdout = Vec::new();
    let mut inner = Vec::new();
    open_signed(&archive[..], &restored.signed_reading)?.read_to_end(&mut inner)?;
    // A valid envelope alone grants no authority. Test both a missing signed
    // role and a damaged membership signature inside a fresh valid envelope.
    let stranger = owner()?;
    for (who, wrong_role) in [(&stranger, true), (&restored, false)] {
        if !wrong_role {
            *inner.last_mut().unwrap() ^= 1 << bit;
        }
        let mut rewrapped = Vec::new();
        encrypt_signed(&[who.signed_reading.to_public()], &mut rewrapped, |w| {
            Ok(w.write_all(&inner)?)
        })?;
        let denied = ReaderIdentity::recovery(who, None)?;
        for dest in [Destination::File(&path), Destination::Stream(&mut stdout)] {
            let error = denied
                .decrypt(&rewrapped[..], dest, |_| panic!("unexpected review"))
                .err()
                .expect("unauthorized export");
            assert_eq!(
                matches!(error.downcast_ref(), Some(FileError::WrongAudience)),
                wrong_role
            );
        }
        assert!(!path.exists() && stdout.is_empty());
    }
    for dest in [Destination::File(&path), Destination::Stream(&mut stdout)] {
        assert!(checked.save(dest, |_| anyhow::bail!("declined")).is_err());
    }
    assert!(!path.exists() && stdout.is_empty());

    archive.fill(0);
    fs::write(&path, b"existing")?;
    assert!(checked.save(Destination::File(&path), |_| Ok(())).is_err());
    assert!(fs::read(path)? == b"existing");
    checked.save(Destination::Stream(&mut stdout), |_| Ok(()))?;
    assert!(stdout == data);
    Ok(())
}

fn check_collection(lengths: &[usize]) -> Result<()> {
    let home = tempdir()?;
    let source = home.path().join("bundle");
    fs::create_dir(&source)?;
    for (i, len) in lengths.iter().enumerate() {
        fs::write(source.join(i.to_string()), contents(*len))?;
    }
    let identity = owner()?;
    let (device, card) = Device::enroll(&identity, "Sender")?;
    let selection = Collection::from_paths(&[source])?;
    let mut archive = Vec::new();
    mooseoft_file::protect_payload(
        mooseoft_file::PackageSource::Collection(&selection),
        &mut archive,
        "bundle",
        &card,
        &device,
        std::slice::from_ref(&card),
        false,
    )?;
    let reader = ReaderIdentity::recovery(identity, None)?;
    let mut checked = reader.check_file(&archive[..])?;
    assert_eq!(checked.collection().unwrap().file_count(), lengths.len());
    let output = home.path().join("opened");
    assert!(
        checked
            .save(Destination::Directory(&output), |_| anyhow::bail!(
                "declined"
            ))
            .is_err()
    );
    assert!(!output.exists());
    checked.save(Destination::Directory(&output), |_| Ok(()))?;
    for (i, len) in lengths.iter().enumerate() {
        assert!(fs::read(output.join(i.to_string()))? == contents(*len));
    }
    Ok(())
}

proptest! {
    #![proptest_config(cases(4))]

    #[test]
    fn enrolled_writes_follow_the_latest_policy(
        revision in 1..1000u64,
        share in any::<bool>(),
        explicit in any::<bool>(),
        retain in any::<bool>(),
    ) {
        check_policy(revision, share, explicit, retain).expect("enrollment property");
    }
}

fn check_policy(revision: u64, share: bool, explicit: bool, retain: bool) -> Result<()> {
    let home = tempdir()?;
    let vault = || Some(SecretString::from("disposable test vault"));
    let owner_key = owner()?;
    let company = owner()?;
    let mut sender = Profile::create(home.path(), "Sender", &owner_key, vault())?;
    let device = sender.unlock(vault())?;
    let recovery = Profile::create(home.path(), "Company", &company, vault())?;
    let colleague = Profile::create(home.path(), "Colleague", &owner()?, vault())?;
    for contact in [&recovery, &colleague] {
        sender.import(&contact.introduction(&contact.unlock(vault())?)?, None)?;
        sender.confirm_device(contact.card.fingerprint(), contact.card.head())?;
    }

    // Another client enrolls the profile while a personal archive is under review.
    let mut personal = Vec::new();
    let data = contents(4097);
    sender.encrypt(
        &device,
        &data[..],
        Destination::Stream(&mut personal),
        "data",
        &[],
        false,
    )?;
    let mut pending = ReaderIdentity::recovery(&owner_key, Some(&sender))?
        .check_archive(&personal[..], &device)?;
    let policy = company.sign_company_policy(&recovery.card, revision)?;
    let path = home.path().join("copy.moose");
    let error = pending
        .save(Destination::File(&path), |report| {
            report.require_verified()?;
            sender.install_company_policy(&policy, &company.fingerprint())
        })
        .unwrap_err();
    assert!(error.to_string().contains("company policy changed") && !path.exists());

    let newer = company.sign_company_policy(&recovery.card, revision + 1)?;
    sender.install_company_policy(&newer, &company.fingerprint())?;
    assert!(
        sender
            .install_company_policy(&policy, &company.fingerprint())
            .is_err()
    );
    let sender = Profile::load(home.path(), sender.card.fingerprint())?;
    assert_eq!(sender.company_policy().unwrap().revision, revision + 1);
    let mut to = Vec::new();
    if share {
        to.push("Colleague".into());
    }
    if explicit {
        to.push("Company".into());
    }
    let mut archive = Vec::new();
    let recipients = sender.encrypt(
        &device,
        &data[..],
        Destination::Stream(&mut archive),
        "data",
        &to,
        retain,
    )?;
    for (profile, expected) in [
        (&recovery, true),
        (&colleague, share),
        (&sender, to.is_empty() || retain),
    ] {
        assert_eq!(
            recipients
                .iter()
                .filter(|r| r.fingerprint == profile.card.fingerprint())
                .count(),
            usize::from(expected)
        );
    }
    let daily = recovery.unlock(vault())?;
    for reader in [
        ReaderIdentity::daily(&recovery, &daily)?,
        ReaderIdentity::recovery(&company, None)?,
    ] {
        let mut output = Vec::new();
        reader.decrypt(&archive[..], Destination::Stream(&mut output), |_| Ok(()))?;
        assert!(output == data);
    }
    Ok(())
}
