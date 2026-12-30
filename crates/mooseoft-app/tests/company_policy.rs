use anyhow::Result;
use mooseoft_app::*;
use std::{
    fs,
    io::{self, Read},
};
use tempfile::tempdir;

fn pass() -> Option<SecretString> {
    Some("disposable pass".into())
}
fn owner() -> Result<Recovery> {
    Recovery::derive(&new_phrase()?)
}
fn trust(profile: &Profile, contact: &Profile) -> Result<()> {
    profile.import(&contact.introduction(&contact.unlock(pass())?)?, None)?;
    profile.confirm_device(contact.card.fingerprint(), contact.card.head())
}
fn protect(profile: &Profile, device: &Device, to: &[String]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    profile.encrypt(
        device,
        &b"project"[..],
        Destination::Stream(&mut bytes),
        "project",
        to,
        false,
    )?;
    Ok(bytes)
}
fn recover(owner: &Recovery, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    ReaderIdentity::recovery(owner, None)?
        .decrypt(bytes, Destination::Stream(&mut out), |_| Ok(()))?;
    Ok(out)
}

#[test]
fn policy_status_resolves_the_same_device_as_new_archives() -> Result<()> {
    let home = tempdir()?;
    let company = owner()?;
    let mut vault = Profile::create(home.path(), "Recovery", &company, pass())?;
    let mut work = Profile::create(home.path(), "Work", &owner()?, pass())?;
    let policy = company.sign_company_policy(&vault.card, 1)?;
    vault.install_company_policy(&policy, &company.fingerprint())?;
    assert!(matches!(
        vault.company_recovery_device()?,
        CompanyRecoveryDevice::ThisProfile
    ));
    trust(&work, &vault)?;
    work.install_company_policy(&policy, &company.fingerprint())?;
    let device = work.unlock(pass())?;
    let replacement_home = tempdir()?;
    let replacement = Profile::create_replacement(
        replacement_home.path(),
        "Recovery",
        &company,
        pass(),
        Some(vault.card.head()),
    )?;
    let check = |custodian: &Profile| -> Result<()> {
        let CompanyRecoveryDevice::VerifiedContact { code, .. } = work.company_recovery_device()?
        else {
            anyhow::bail!("expected a verified recovery contact")
        };
        assert_eq!(code, custodian.card.head());
        let archive = protect(&work, &device, &[])?;
        ReaderIdentity::daily(custodian, &custodian.unlock(pass())?)?.check_file(&archive[..])?;
        Ok(())
    };
    check(&vault)?;
    work.import(
        &replacement.introduction(&replacement.unlock(pass())?)?,
        None,
    )?;
    assert!(matches!(
        work.company_recovery_device()?,
        CompanyRecoveryDevice::NeedsConfirmation
    ));
    assert!(protect(&work, &device, &[]).is_err());
    work.confirm_device("Recovery", replacement.card.head())?;
    check(&replacement)?;
    Ok(())
}

#[test]
fn signed_policy_pins_authority_and_recipient_and_survives_restart() -> Result<()> {
    let home = tempdir()?;
    let admin = owner()?;
    let company = owner()?;
    let sender = owner()?;
    let mut alice = Profile::create(home.path(), "Alice", &sender, pass())?;
    let vault = Profile::create(home.path(), "Vault", &company, pass())?;
    let authority = Profile::create(home.path(), "IT", &admin, pass())?;
    let bob = Profile::create(home.path(), "Bob", &owner()?, pass())?;
    trust(&authority, &vault)?;
    let policy = authority.issue_company_policy(&admin, Some("Vault"), 2)?;
    let signer = admin.fingerprint();
    assert!(alice.install_company_policy(&policy, &signer).is_err());
    alice.import(&vault.introduction(&vault.unlock(pass())?)?, None)?;
    assert!(alice.install_company_policy(&policy, &signer).is_err());
    alice.confirm_device("Vault", vault.card.head())?;
    let mut damaged = policy.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(alice.install_company_policy(&damaged, &signer).is_err());
    assert!(
        alice
            .install_company_policy(&policy, &company.fingerprint())
            .is_err()
    );
    alice.install_company_policy(&policy, &signer)?;
    alice.install_company_policy(&policy, &signer)?;
    for invalid in [
        admin.sign_company_policy(&vault.card, 1)?,
        admin.sign_company_policy(&bob.card, 2)?,
    ] {
        assert!(alice.install_company_policy(&invalid, &signer).is_err());
    }
    assert!(
        alice
            .install_company_policy(
                &company.sign_company_policy(&vault.card, 3)?,
                &company.fingerprint()
            )
            .is_err()
    );
    let mut alice = Profile::load(home.path(), &sender.fingerprint())?;
    let device = alice.unlock(pass())?;
    assert_eq!(alice.company_policy().unwrap().revision, 2);
    let personal = protect(&alice, &device, &[])?;
    assert_eq!(recover(&company, &personal)?, b"project");
    assert_eq!(recover(&sender, &personal)?, b"project");
    let contacts_path = alice.path().with_extension("contacts");
    let mut contacts: serde_json::Value = serde_json::from_slice(&fs::read(&contacts_path)?)?;
    contacts["data"]["device-confirmations.v1"][vault.card.fingerprint()]["confirmed_at"] =
        0.into();
    fs::write(&contacts_path, serde_json::to_vec(&contacts)?)?;
    let error = protect(&alice, &device, &[]).unwrap_err();
    assert!(matches!(
        alice.company_recovery_device()?,
        CompanyRecoveryDevice::NeedsConfirmation
    ));
    let confirmation = error.downcast_ref::<DeviceConfirmationRequired>().unwrap();
    assert_eq!(confirmation.alias, "Vault");
    assert_eq!(confirmation.verification_target, vault.card.fingerprint());
    alice.confirm_device("Vault", vault.card.head())?;
    trust(&alice, &bob)?;
    let shared = protect(&alice, &device, &["Bob".into()])?;
    let explicit = protect(&alice, &device, &["Bob".into(), "Vault".into()])?;
    // Two identities, each with a daily and paper key.
    assert_eq!((shared[9], explicit[9]), (4, 4));
    assert_eq!(recover(&company, &shared)?, b"project");
    assert!(
        ReaderIdentity::daily(&bob, &bob.unlock(pass())?)?
            .check_file(&shared[..])
            .is_ok()
    );
    assert!(recover(&sender, &shared).is_err());
    assert!(recover(&admin, &shared).is_err());
    let replacement = admin.sign_company_policy(&bob.card, 3)?;
    alice.install_company_policy(&replacement, &signer)?;
    assert!(recover(&company, &protect(&alice, &device, &[])?).is_err());
    assert_eq!(recover(&company, &shared)?, b"project");
    assert!(bob.company_policy().is_none());
    alice.retire_checked(
        bob.card.fingerprint(),
        bob.card.head(),
        Retirement::LostDevice,
    )?;
    assert!(protect(&alice, &device, &[]).is_err());

    let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(alice.path())?)?;
    stored["data"]["credentials"] = "OtherNativeStore".into();
    fs::write(alice.path(), serde_json::to_vec(&stored)?)?;
    assert!(Profile::find_for_recovery(home.path(), &sender.fingerprint())?.is_none());
    stored["data"]["company_policy"]["revision"] = 1.into();
    fs::write(alice.path(), serde_json::to_vec(&stored)?)?;
    assert!(Profile::find_for_recovery(home.path(), &sender.fingerprint()).is_err());
    Ok(())
}

#[test]
fn enrollment_during_encryption_blocks_file_and_stdout_before_publication() -> Result<()> {
    struct ChangePolicy<F>(Option<F>);
    impl<F: FnOnce() -> Result<()>> Read for ChangePolicy<F> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if let Some(change) = self.0.take() {
                change().map_err(io::Error::other)?;
            }
            Ok(0)
        }
    }
    let home = tempdir()?;
    let company = owner()?;
    let vault = Profile::create(home.path(), "Recovery", &company, pass())?;
    let alice = Profile::create(home.path(), "Alice", &owner()?, pass())?;
    let device = alice.unlock(pass())?;
    trust(&alice, &vault)?;
    let mut installing = Profile::load(home.path(), alice.card.fingerprint())?;
    let path = home.path().join("blocked.moose");
    let mut pipe = Vec::new();
    for (i, dest) in [Destination::File(&path), Destination::Stream(&mut pipe)]
        .into_iter()
        .enumerate()
    {
        let sending = Profile::load(home.path(), alice.card.fingerprint())?;
        let issued = company.sign_company_policy(&vault.card, i as u64 + 1)?;
        let change = ChangePolicy(Some(|| {
            installing.install_company_policy(&issued, &company.fingerprint())
        }));
        let e = sending
            .encrypt(&device, change, dest, "test", &[], true)
            .unwrap_err();
        assert!(e.to_string().contains("policy changed"), "{e:#}");
    }
    assert!(!path.exists() && pipe.is_empty());
    let stored = installing.path();
    let original: serde_json::Value = serde_json::from_slice(&fs::read(&stored)?)?;
    assert_eq!(original["version"], 2);
    for field in ["signed", "revision", "authority"] {
        let mut damaged = original.clone();
        damaged["data"]["company_policy"][field] = match field {
            "signed" => "00".into(),
            "revision" => 1.into(),
            _ => alice.card.fingerprint().into(),
        };
        fs::write(&stored, serde_json::to_vec(&damaged)?)?;
        assert!(Profile::load(home.path(), alice.card.fingerprint()).is_err());
        assert!(protect(&installing, &device, &[]).is_err());
    }
    let mut missing = original.clone();
    missing["data"]
        .as_object_mut()
        .unwrap()
        .remove("company_policy");
    fs::write(&stored, serde_json::to_vec(&missing)?)?;
    assert!(Profile::load(home.path(), alice.card.fingerprint()).is_err());
    Ok(())
}

#[test]
fn recovery_copies_and_exposed_identity_replacement_honor_company_policy() -> Result<()> {
    let home = tempdir()?;
    let company = owner()?;
    let sender = owner()?;
    let vault = Profile::create(home.path(), "Vault", &company, pass())?;
    let mut alice = Profile::create(home.path(), "Alice", &sender, pass())?;
    let device = alice.unlock(pass())?;
    let old = protect(&alice, &device, &[])?;
    trust(&alice, &vault)?;
    let policy = company.sign_company_policy(&vault.card, 1)?;
    alice.install_company_policy(&policy, &company.fingerprint())?;
    let company_file = protect(&alice, &device, &[])?;
    let reader = ReaderIdentity::recovery(&sender, Some(&alice))?;
    let archive = home.path().join("restored.moose");
    assert!(
        reader
            .recover_archive(&old[..], &archive, &device, |_| Ok(()))
            .is_err()
    );
    assert!(!archive.exists());
    reader.recover_archive(&company_file[..], &archive, &device, |_| Ok(()))?;
    assert_eq!(recover(&company, &fs::read(&archive)?)?, b"project");
    let mut checked = reader.check_file(&company_file[..])?;
    alice.retire_exposed_identity()?;
    let fresh = alice.create_after_exposure("Replacement", &owner()?, pass())?;
    assert_eq!(alice.company_policy(), fresh.company_policy());
    assert!(protect(&fresh, &fresh.unlock(pass())?, &[]).is_err());
    trust(&fresh, &vault)?;
    // Open again after retirement to review the current sender warning.
    assert!(
        checked
            .protect_personal_copy(
                &fresh,
                &fresh.unlock(pass())?,
                &home.path().join("unused"),
                |_| Ok(())
            )
            .is_err()
    );
    let mut checked = reader.check_file(&company_file[..])?;
    let personal = Profile::create(home.path(), "Unmanaged", &owner()?, pass())?;
    let out = home.path().join("fresh.moose");
    assert!(
        checked
            .protect_personal_copy(&personal, &personal.unlock(pass())?, &out, |_| Ok(()))
            .is_err()
    );
    checked.protect_personal_copy(&fresh, &fresh.unlock(pass())?, &out, |_| Ok(()))?;
    let bytes = fs::read(out)?;
    assert_eq!(recover(&company, &bytes)?, b"project");
    assert!(recover(&sender, &bytes).is_err());
    Ok(())
}

#[test]
fn replacing_an_exposed_policy_issuer_requires_an_independently_confirmed_new_authority()
-> Result<()> {
    let home = tempdir()?;
    let compromised = owner()?;
    let mut old = Profile::create(home.path(), "Original authority", &compromised, pass())?;
    old.install_company_policy(
        &compromised.sign_company_policy(&old.card, 7)?,
        &compromised.fingerprint(),
    )?;
    let archive = protect(&old, &old.unlock(pass())?, &[])?;
    let new_authority = owner()?;
    let custodian = owner()?;
    let recovery = Profile::create(home.path(), "New custodian", &custodian, pass())?;
    let employee = owner()?;
    let mut target = Profile::create(home.path(), "Fresh profile", &employee, pass())?;
    let device = target.unlock(pass())?;
    trust(&target, &recovery)?;
    let pin = new_authority.fingerprint();
    target.install_company_policy(&new_authority.sign_company_policy(&recovery.card, 1)?, &pin)?;
    let reader = ReaderIdentity::recovery(&compromised, Some(&old))?;
    let out = home.path().join("protected.moose");
    let mut checked = reader.check_file(&archive[..])?;
    assert!(
        checked
            .protect_for(&target, &device, &out, Some(&pin), |_| Ok(()))
            .is_err()
    );
    old.retire_exposed_identity()?;
    let mut checked = reader.check_file(&archive[..])?;
    // The leaked signing key can issue a higher revision for an otherwise fresh identity.
    let mut stale = Profile::create(
        home.path(),
        "Still trusts exposed issuer",
        &owner()?,
        pass(),
    )?;
    stale.install_company_policy(
        &compromised.sign_company_policy(&stale.card, 8)?,
        &compromised.fingerprint(),
    )?;
    let stale_device = stale.unlock(pass())?;
    for confirmation in [None, Some(old.card.fingerprint())] {
        assert!(
            checked
                .protect_for(&stale, &stale_device, &out, confirmation, |_| Ok(()))
                .is_err()
        );
        assert!(!out.exists());
    }
    for unconfirmed in [
        None,
        Some(compromised.fingerprint().as_str()),
        Some(recovery.card.fingerprint()),
    ] {
        assert!(
            checked
                .protect_for(&target, &device, &out, unconfirmed, |_| Ok(()))
                .is_err()
        );
        assert!(!out.exists());
    }
    checked.protect_for(&target, &device, &out, Some(&pin), |_| Ok(()))?;
    let bytes = fs::read(out)?;
    assert_eq!(recover(&employee, &bytes)?, b"project");
    assert_eq!(recover(&custodian, &bytes)?, b"project");
    assert!(recover(&compromised, &bytes).is_err());
    assert!(recover(&new_authority, &bytes).is_err());
    assert_eq!(
        Profile::load(home.path(), old.card.fingerprint())?.company_policy(),
        old.company_policy()
    );
    Ok(())
}

#[cfg(feature = "guest-candidate")]
#[test]
fn guest_review_pins_the_verified_contact_and_policy_until_publication() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let company = owner()?;
    let vault = Profile::create(root, "Vault", &company, pass())?;
    let mut work = Profile::create(root, "Work", &owner()?, pass())?;
    let device = work.unlock(pass())?;
    let input = root.join("note");
    let out = root.join("share");
    fs::write(&input, b"project")?;
    trust(&work, &vault)?;
    work.install_company_policy(
        &company.sign_company_policy(&vault.card, 1)?,
        &company.fingerprint(),
    )?;
    let stored = fs::read(work.path())?;
    for field in ["signed", "revision"] {
        let plan = work.preview_guest(&input, None, false)?;
        let mut damaged: serde_json::Value = serde_json::from_slice(&stored)?;
        damaged["data"]["company_policy"][field] = if field == "signed" {
            "00".into()
        } else {
            2.into()
        };
        fs::write(work.path(), serde_json::to_vec(&damaged)?)?;
        assert!(work.preview_guest(&input, None, false).is_err());
        assert!(work.publish_guest(&device, plan, &out).is_err());
        assert!(!out.exists());
        fs::write(work.path(), &stored)?;
    }
    let contacts = work.path().with_extension("contacts");
    let original = fs::read(&contacts)?;
    let mut stale: serde_json::Value = serde_json::from_slice(&original)?;
    stale["data"]["device-confirmations.v1"][vault.card.fingerprint()]["confirmed_at"] = 0.into();
    for invalid in [
        None,
        Some(b"broken".to_vec()),
        Some(serde_json::to_vec(&stale)?),
    ] {
        let plan = work.preview_guest(&input, None, false)?;
        match invalid {
            None => fs::remove_file(&contacts)?,
            Some(bytes) => fs::write(&contacts, bytes)?,
        }
        assert!(work.preview_guest(&input, None, false).is_err());
        assert!(work.publish_guest(&device, plan, &out).is_err());
        assert!(!out.exists());
        fs::write(&contacts, &original)?;
    }

    let plan = work.preview_guest(&input, None, false)?;
    let replacement = Profile::create_replacement(
        &root.join("replacement"),
        "Vault",
        &company,
        pass(),
        Some(vault.card.head()),
    )?;
    work.import(
        &replacement.introduction(&replacement.unlock(pass())?)?,
        None,
    )?;
    assert!(work.preview_guest(&input, None, false).is_err());
    work.confirm_device("Vault", replacement.card.head())?;
    assert!(work.publish_guest(&device, plan, &out).is_err());
    assert!(!out.exists());

    let plan = work.preview_guest(&input, None, true)?;
    let other = Profile::create(root, "Other", &owner()?, pass())?;
    trust(&work, &other)?;
    work.install_company_policy(
        &company.sign_company_policy(&other.card, 2)?,
        &company.fingerprint(),
    )?;
    let work = Profile::load(root, work.card.fingerprint())?;
    assert!(work.publish_guest(&device, plan, &out).is_err());
    let plan = work.preview_guest(&input, None, false)?;
    work.retire_checked(
        other.card.fingerprint(),
        other.card.head(),
        Retirement::LostDevice,
    )?;
    assert!(work.preview_guest(&input, None, true).is_err());
    assert!(work.publish_guest(&device, plan, &out).is_err());
    assert!(!out.exists());
    Ok(())
}

#[cfg(feature = "guest-candidate")]
#[test]
fn guest_company_role_survives_omitting_a_sender_who_is_the_custodian() -> Result<()> {
    let dir = tempdir()?;
    let paper = owner()?;
    let mut vault = Profile::create(dir.path(), "Recovery", &paper, pass())?;
    vault.install_company_policy(
        &paper.sign_company_policy(&vault.card, 1)?,
        &paper.fingerprint(),
    )?;
    let input = dir.path().join("note");
    fs::write(&input, b"project")?;
    let device = vault.unlock(pass())?;
    for retain in [false, true] {
        let plan = vault.preview_guest(&input, None, retain)?;
        let out = dir.path().join(format!("share-{retain}"));
        vault.publish_guest(&device, plan, &out)?;
        let bytes = fs::read(out)?;
        let checked = ReaderIdentity::daily(&vault, &device)?.check_file(&bytes[..])?;
        assert_eq!(checked.report().retained_copy, retain);
        assert_eq!(recover(&paper, &bytes)?, b"project");
    }
    Ok(())
}

#[cfg(all(feature = "guest-candidate", feature = "test-support"))]
#[test]
fn guest_managed_requirement_cannot_fall_back_to_an_identical_profile_policy() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let _scope = test_support::managed_machine(root);
    let (kit, pins, code) = test_support::managed_vector();
    let input = root.join("note");
    let out = root.join("share");
    fs::write(&input, b"project")?;
    let mut work = Profile::create(root, "Worker", &owner()?, pass())?;
    let device = work.unlock(pass())?;
    let card = work.import(&fs::read(kit.join("company.contact"))?, None)?;
    work.confirm_device(card.fingerprint(), &code)?;
    work.install_company_policy(&fs::read(kit.join("company.policy"))?, &pins.authority)?;
    let local = work.preview_guest(&input, None, false)?;
    provision::install(&kit, pins, &code, 1, 1)?;
    let reload = || Profile::load(root, work.card.fingerprint());
    let managed = reload()?;
    assert!(managed.publish_guest(&device, local, &out).is_err());
    let preview = || managed.preview_guest(&input, None, false);
    let plan = preview()?;
    assert_eq!(plan.company_recovery().unwrap().1, code);
    let state = root.join("managed/state");
    let saved = root.join("backup");
    fs::rename(&state, &saved)?;
    assert!(reload()?.preview_guest(&input, None, false).is_err());
    assert!(managed.publish_guest(&device, plan, &out).is_err());
    fs::write(&state, b"damaged")?;
    assert!(reload()?.preview_guest(&input, None, false).is_err());
    fs::remove_file(&state)?;
    fs::rename(&saved, &state)?;
    let plan = preview()?;
    {
        let _expired = test_support::at_time(1800000000 + 30 * 86400);
        assert!(managed.publish_guest(&device, plan, &out).is_err());
        assert!(reload()?.preview_guest(&input, None, false).is_err());
    }
    let plan = preview()?;
    provision::revoke()?;
    assert!(managed.publish_guest(&device, plan, &out).is_err());
    assert!(reload()?.preview_guest(&input, None, false).is_err());
    assert!(!out.exists());
    Ok(())
}
