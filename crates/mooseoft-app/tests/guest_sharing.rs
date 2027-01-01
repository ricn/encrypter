#![cfg(feature = "guest-candidate")]
use anyhow::Result;
use mooseoft_app::{
    Destination, Profile, ReaderIdentity, Recovery, guest, new_phrase, staging_limit_exceeded,
};
use std::fs;

#[test]
fn retained_reader_checks_guest_bytes_even_with_a_signed_archive_extension() -> Result<()> {
    let paper = Recovery::from_paper(
        serde_json::from_str::<serde_json::Value>(include_str!(
            "../../../testdata/identity/recovery-v1.json"
        ))?["mnemonic"]
            .as_str()
            .unwrap(),
    )?;
    let wire = include_bytes!("../../../testdata/packages/guest-v1/retained-sender.mguest");
    let reader = ReaderIdentity::recovery(&paper, None)?;
    let checked = reader.check_file(&wire[..])?;
    assert!(checked.report().retained_copy && checked.report().requires_review());
    Ok(())
}

#[test]
fn preview_pins_one_file_and_retention_controls_native_recovery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let paper = Recovery::derive(&new_phrase()?)?;
    let profile = Profile::create(&root.join("home"), "Sender", &paper, Some("vault".into()))?;
    let device = profile.unlock(Some("vault".into()))?;
    let source = root.join("note.txt");
    let daily = ReaderIdentity::daily(&profile, &device)?;
    let recovery = ReaderIdentity::recovery(&paper, None)?;
    for retain in [false, true] {
        let out = root.join(format!("share-{retain}.mguest"));
        fs::write(&source, b"original")?;
        let plan = profile.preview_guest(&source, Some("signed.txt"), retain)?;
        assert_eq!(plan.name(), "signed.txt");
        assert_eq!(plan.length(), 8);
        assert_eq!(plan.retained(), retain);
        fs::rename(&source, root.join(format!("pinned-{retain}")))?;
        fs::write(&source, b"replacement")?;
        let receipt = profile.publish_guest(&device, plan, &out)?;
        let mut wire = fs::read(&out)?;
        let review = guest::review(&wire, &receipt.key)?;
        assert_eq!(review.name(), "signed.txt");
        assert_eq!(&*review.approve(), b"original");
        assert!(
            daily
                .check_archive(&wire[..], &device)
                .err()
                .unwrap()
                .to_string()
                .contains("guest")
        );
        if !retain {
            assert!(daily.check_file(&wire[..]).is_err());
            assert!(recovery.check_file(&wire[..]).is_err());
            continue;
        }
        let limit = ReaderIdentity::daily(&profile, &device)?.with_staging_limit(7);
        assert!(staging_limit_exceeded(
            &limit.check_file(&wire[..]).err().unwrap()
        ));
        let mut checked = daily.check_file(&wire[..])?;
        assert!(checked.report().retained_copy);
        assert!(!checked.report().requires_review());
        let mut bytes = vec![];
        assert!(
            recovery
                .decrypt(
                    &wire[..],
                    Destination::Stream(&mut bytes),
                    |_| anyhow::bail!("cancel")
                )
                .is_err()
        );
        assert!(bytes.is_empty());
        recovery.decrypt(&wire[..], Destination::Stream(&mut bytes), |_| Ok(()))?;
        assert_eq!(bytes, b"original");
        *wire.last_mut().unwrap() ^= 1;
        assert!(daily.check_file(&wire[..]).is_err());
        assert!(
            checked
                .save(Destination::File(&source), |_| Ok(()))
                .is_err()
        );
        assert_eq!(fs::read(&source)?, b"replacement");
        checked.save(Destination::File(&root.join("saved")), |_| Ok(()))?;
        assert_eq!(fs::read(root.join("saved"))?, b"original");
    }
    Ok(())
}

#[test]
fn source_and_destination_refusals_leave_no_new_share() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let profile = Profile::create(
        &root.join("home"),
        "Sender",
        &Recovery::derive(&new_phrase()?)?,
        Some("vault".into()),
    )?;
    let device = profile.unlock(Some("vault".into()))?;
    let input = root.join("data");
    let out = root.join("out");
    let preview = || profile.preview_guest(&input, None, true);
    assert!(profile.preview_guest(root, None, true).is_err());
    fs::write(&input, b"#!")?;
    assert!(preview().is_err());
    fs::write(&input, b"ok")?;
    assert!(
        profile
            .preview_guest(&input, Some("run.ExE"), true)
            .is_err()
    );
    let exe = root.join(".cmd");
    fs::hard_link(&input, &exe)?;
    assert!(profile.preview_guest(&exe, Some("safe.txt"), true).is_err());
    let plan = preview()?;
    fs::write(&input, b"changed")?;
    assert!(profile.publish_guest(&device, plan, &out).is_err());
    let plan = preview()?;
    fs::write(&input, b"#!xxxxx")?;
    assert!(profile.publish_guest(&device, plan, &out).is_err());
    fs::write(&input, b"ok")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let link = root.join("link");
        symlink(&input, &link)?;
        assert!(profile.preview_guest(&link, None, true).is_err());
        let plan = preview()?;
        fs::set_permissions(&input, fs::Permissions::from_mode(0o601))?;
        assert!(preview().is_err());
        assert!(profile.publish_guest(&device, plan, &out).is_err());
        fs::set_permissions(&input, fs::Permissions::from_mode(0o600))?;
    }
    assert!(!out.exists());
    fs::write(&out, b"occupied")?;
    assert!(profile.publish_guest(&device, preview()?, &out).is_err());
    assert_eq!(fs::read(out)?, b"occupied");
    fs::File::create(&input)?.set_len(mooseoft_file::guest::MAX_FILE as u64 + 1)?;
    assert!(preview().is_err());
    Ok(())
}

#[test]
fn custodian_recovers_without_guest_key_and_rechecks_trust_at_save() -> Result<()> {
    use mooseoft_app::{FileError, WARN_UNVERIFIED};
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let pass = || Some("vault".into());
    let owner = Recovery::derive(&new_phrase()?)?;
    let company = Recovery::derive(&new_phrase()?)?;
    let mut sender = Profile::create(&root.join("sender"), "Sender", &owner, pass())?;
    let vault = Profile::create(&root.join("vault"), "Recovery", &company, pass())?;
    let device = sender.unlock(pass())?;
    let input = root.join("source");
    fs::write(&input, b"company sample")?;
    sender.import(&vault.introduction(&vault.unlock(pass())?)?, None)?;
    sender.confirm_device(vault.card.fingerprint(), vault.card.head())?;
    sender.install_company_policy(
        &company.sign_company_policy(&vault.card, 1)?,
        &company.fingerprint(),
    )?;
    let out = root.join("note.mguest");
    let plan = sender.preview_guest(&input, Some("note"), false)?;
    let receipt = sender.publish_guest(&device, plan, &out)?;
    let wire = fs::read(out)?;
    assert_eq!(
        &*guest::review(&wire, &receipt.key)?.approve(),
        b"company sample"
    );
    let unrelated = Recovery::derive(&new_phrase()?)?;
    assert!(
        ReaderIdentity::recovery(&unrelated, None)?
            .check_file(&wire[..])
            .is_err()
    );
    assert!(
        ReaderIdentity::daily(&sender, &device)?
            .check_file(&wire[..])
            .is_err()
    );
    assert!(
        ReaderIdentity::recovery(&owner, None)?
            .check_file(&wire[..])
            .is_err()
    );
    let destination = root.join("daily");
    let mut checked =
        ReaderIdentity::daily(&vault, &vault.unlock(pass())?)?.check_file(&wire[..])?;
    assert!(!checked.report().retained_copy);
    assert!(checked.report().warnings.contains(&WARN_UNVERIFIED));
    let err = checked
        .save(Destination::File(&destination), |_| {
            vault.import(&sender.introduction(&device)?, None)?;
            vault.confirm_device(sender.card.fingerprint(), sender.card.head())
        })
        .unwrap_err();
    assert!(matches!(err.downcast_ref(), Some(FileError::ReviewChanged)));
    assert!(!destination.exists());
    checked.save(Destination::File(&destination), |report| {
        report.require_verified()
    })?;
    assert_eq!(fs::read(destination)?, b"company sample");
    let mut plain = Vec::new();
    ReaderIdentity::recovery(&company, None)?.decrypt(
        &wire[..],
        Destination::Stream(&mut plain),
        |_| Ok(()),
    )?;
    assert_eq!(plain, b"company sample");
    Ok(())
}

#[test]
fn enrolled_or_retired_profiles_cannot_publish_an_old_plan() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let pass = || Some("vault".into());
    let paper = Recovery::derive(&new_phrase()?)?;
    let vault = Profile::create(root, "Vault", &paper, pass())?;
    let mut sender = Profile::create(root, "Sender", &Recovery::derive(&new_phrase()?)?, pass())?;
    let device = sender.unlock(pass())?;
    let input = root.join("note");
    let out = root.join("share");
    fs::write(&input, b"example")?;
    let preview = || sender.preview_guest(&input, None, false);
    assert!(
        vault
            .publish_guest(&vault.unlock(pass())?, preview()?, &out)
            .is_err()
    );
    assert!(
        sender
            .publish_guest(&device, preview()?, std::path::Path::new("-"))
            .is_err()
    );
    let stale = Profile::load(root, sender.card.fingerprint())?;
    let plan = preview()?;
    let other_plan = preview()?;
    sender.import(&vault.introduction(&vault.unlock(pass())?)?, None)?;
    sender.confirm_device(vault.card.fingerprint(), vault.card.head())?;
    sender.install_company_policy(
        &paper.sign_company_policy(&vault.card, 1)?,
        &paper.fingerprint(),
    )?;
    sender.preview_guest(&input, None, true)?;
    assert!(sender.publish_guest(&device, other_plan, &out).is_err());
    assert!(stale.publish_guest(&device, plan, &out).is_err());
    let old = vault.preview_guest(&input, None, true)?;
    let device = vault.unlock(pass())?;
    vault.retire_exposed_identity()?;
    assert!(vault.preview_guest(&input, None, false).is_err());
    assert!(vault.publish_guest(&device, old, &out).is_err());
    assert!(!out.exists());
    Ok(())
}
