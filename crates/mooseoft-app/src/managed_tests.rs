use crate::*;
use anyhow::Context;
use std::fs;
use tempfile::tempdir;
fn pass() -> Option<SecretString> {
    Some("synthetic".into())
}

#[test]
fn broken_machine_installation_blocks_new_homes_without_blocking_plaintext() -> Result<()> {
    let dir = tempdir()?;
    let _machine = mooseoft_platform::machine::test_location(dir.path());
    let owner = Recovery::derive(&new_phrase()?)?;
    let home = dir.path().join("employee");
    let employee = Profile::create(&home, "Employee", &owner, pass())?;
    let mut before = Vec::new();
    employee.encrypt(
        &employee.unlock(pass())?,
        &b"example"[..],
        Destination::Stream(&mut before),
        "a",
        &[],
        false,
    )?;
    let machine = dir.path().join("managed");
    fs::create_dir(&machine)?;
    fs::write(machine.join("lock"), b"")?;
    fs::write(machine.join("state"), b"broken")?;
    let alternate = Profile::create(&dir.path().join("other"), "Other", &owner, pass())?;
    assert!(
        alternate.preview_encryption("a", &[], true).is_err(),
        "damaged machine policy must block alternate profiles"
    );
    let mut out = Vec::new();
    assert!(
        employee
            .encrypt(
                &employee.unlock(pass())?,
                &b"a"[..],
                Destination::Stream(&mut out),
                "a",
                &[],
                false
            )
            .is_err()
    );
    assert!(out.is_empty());
    ReaderIdentity::recovery(&owner, None)?.decrypt(
        &before[..],
        Destination::Stream(&mut out),
        |_| Ok(()),
    )?;
    assert_eq!(out, b"example");
    Ok(())
}

use crate::provision::*;
use std::{
    io::{self, Read},
    path::Path,
};

const DAY: u64 = 86400;
const START: u64 = 1800000000;
fn at(day: u64) {
    CLOCK.set(Some(START + day * DAY));
}
fn owner() -> Result<Recovery> {
    Recovery::derive(&new_phrase()?)
}
struct Company {
    issuer: Recovery,
    signer: Profile,
    recovery: Recovery,
    vault: Profile,
    kit: tempfile::TempDir,
}
impl Company {
    fn new() -> Result<Self> {
        at(0);
        let kit = tempdir()?;
        let recovery = owner()?;
        let vault = Profile::create(kit.path(), "Vault", &recovery, pass())?;
        let signer = Profile::create(kit.path(), "IT", &owner()?, pass())?;
        let company = Self {
            issuer: owner()?,
            signer,
            recovery,
            vault,
            kit,
        };
        company.policy(&company.vault, 1)?;
        company.prepare(&company.vault, 1)?;
        Ok(company)
    }
    fn path(&self) -> &Path {
        self.kit.path()
    }
    fn pins(&self) -> Pins {
        Pins {
            organization: "Test Org".into(),
            authority: self.issuer.fingerprint(),
            signer: self.signer.card.head().into(),
        }
    }
    fn policy(&self, profile: &Profile, rev: u64) -> Result<()> {
        Ok(fs::write(
            self.path().join("company.policy"),
            self.issuer.sign_company_policy(&profile.card, rev)?,
        )?)
    }
    fn prepare(&self, vault: &Profile, sequence: u64) -> Result<()> {
        let card = vault.introduction(&vault.unlock(pass())?)?;
        fs::write(self.path().join("company.contact"), card)?;
        self.sign(vault, sequence)
    }
    fn sign(&self, vault: &Profile, sequence: u64) -> Result<()> {
        let bytes = self.signer.issue_renewal(
            &self.signer.unlock(pass())?,
            self.path(),
            &self.pins(),
            vault.card.head(),
            sequence,
        )?;
        Ok(fs::write(self.path().join("company.renewal"), bytes)?)
    }
    fn install(&self) -> Result<()> {
        install(self.path(), self.pins(), self.vault.card.head(), 1, 1)
    }
    fn assert_recovers(&self, bytes: &[u8]) -> Result<()> {
        for reader in [
            ReaderIdentity::daily(&self.vault, &self.vault.unlock(pass())?)?,
            ReaderIdentity::recovery(&self.recovery, None)?,
        ] {
            let mut out = Vec::new();
            reader.decrypt(bytes, Destination::Stream(&mut out), |_| Ok(()))?;
            assert_eq!(out, b"example");
        }
        Ok(())
    }
}
fn protect(employee: &Profile, to: &[String]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    employee.encrypt(
        &employee.unlock(pass())?,
        &b"example"[..],
        Destination::Stream(&mut out),
        "a",
        to,
        false,
    )?;
    Ok(out)
}

#[test]
fn provision_before_sign_in_and_renew_without_employee_interaction() -> Result<()> {
    let company = Company::new()?;
    let other = tempdir()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    assert!(!status(None).managed);
    let mut pins = company.pins();
    pins.organization = "Wrong".into();
    assert!(install(company.path(), pins, company.vault.card.head(), 1, 1).is_err());
    let mut pins = company.pins();
    pins.signer = company.vault.card.head().into();
    assert!(install(company.path(), pins, company.vault.card.head(), 1, 1).is_err());
    assert!(
        install(
            company.path(),
            company.pins(),
            company.vault.card.head(),
            1,
            2
        )
        .is_err()
    );
    company.install()?;
    company.install()?;
    update(company.path(), None)?;
    let alice = owner()?;
    let employee = Profile::create(work.path(), "Alice", &alice, pass())?;
    assert!(employee.is_managed());
    assert_eq!(employee.preview_encryption("a", &[], true)?.len(), 2);
    company.assert_recovers(&protect(&employee, &[])?)?;
    let share = protect(&employee, &[company.recovery.fingerprint()])?;
    company.assert_recovers(&share)?;
    assert!(
        ReaderIdentity::recovery(&alice, None)?
            .check_file(&share[..])
            .is_err()
    );
    assert!(matches!(
        employee.company_recovery_device()?,
        CompanyRecoveryDevice::VerifiedContact { .. }
    ));
    {
        let _offline = mooseoft_platform::machine::test_location(other.path());
        company.install()?;
    }
    let old_card = fs::read(company.path().join("company.contact"))?;
    let old = fs::read(company.path().join("company.renewal"))?;
    for (day, sequence) in [(25, 2), (50, 3)] {
        at(day);
        assert!(status(None).renew_soon);
        company.prepare(&company.vault, sequence)?;
        update(company.path(), None)?;
        assert_eq!(status(None).sequence, Some(sequence));
        at(day + 6);
        company.assert_recovers(&protect(&employee, &[])?)?;
        let _second = mooseoft_platform::machine::test_location(other.path());
        if sequence == 2 {
            assert!(!status(None).ready);
        }
        update(company.path(), None)?;
        let new = Profile::create(
            &other.path().join(sequence.to_string()),
            "Replacement",
            &alice,
            pass(),
        )?;
        company.assert_recovers(&protect(&new, &[])?)?;
    }
    let mut selected = Profile::select(work.path(), Some(&alice.fingerprint()))?;
    assert!(
        selected
            .install_company_policy(
                &fs::read(company.path().join("company.policy"))?,
                &company.issuer.fingerprint()
            )
            .is_err()
    );
    fs::write(company.path().join("company.contact"), old_card)?;
    fs::write(company.path().join("company.renewal"), old)?;
    assert!(update(company.path(), None).is_err());
    let info = status(Some(&employee));
    assert!(info.last_update_failed && info.ready);
    assert_eq!(info.exit_code(), 7);
    let report: serde_json::Value = serde_json::from_str(&info.json()?)?;
    assert_eq!(report["organization"], "Test Org");
    assert_eq!(report["profile"], alice.fingerprint());
    assert!(status(None).profile.is_none());
    at(80);
    assert_eq!(status(None).exit_code(), 6);
    assert!(
        !status(None).renew_soon,
        "an expired approval is already overdue"
    );
    assert!(protect(&employee, &[]).is_err());
    company.prepare(&company.vault, 4)?;
    update(company.path(), None)?;
    company.assert_recovers(&protect(&employee, &[])?)?;
    remove()?;
    assert!(!status(None).managed);
    assert!(!Profile::load(work.path(), &alice.fingerprint())?.is_managed());
    Ok(())
}

struct Change<F>(Option<F>);
impl<F: FnOnce() -> Result<()>> Read for Change<F> {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        if let Some(f) = self.0.take() {
            f().map_err(io::Error::other)?;
        }
        Ok(0)
    }
}

#[test]
fn change_during_encryption_blocks_publication_except_same_device_renewal() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    company.install()?;
    let profile = Profile::create(work.path(), "Worker", &owner()?, pass())?;
    let device = profile.unlock(pass())?;
    let path = work.path().join("result");
    let mut out = Vec::new();
    let renew = Change(Some(|| {
        at(24);
        company.prepare(&company.vault, 2)?;
        update(company.path(), None)
    }));
    profile.encrypt(
        &device,
        renew,
        Destination::Stream(&mut out),
        "a",
        &[],
        false,
    )?;
    assert!(!out.is_empty());
    out.clear();
    let expire = Change(Some(|| {
        at(54);
        Ok(())
    }));
    assert!(
        profile
            .encrypt(&device, expire, Destination::File(&path), "a", &[], false)
            .is_err()
    );
    assert!(!path.exists());
    company.prepare(&company.vault, 3)?;
    update(company.path(), None)?;
    let replacement = Profile::create(
        &company.path().join("new"),
        "Vault",
        &company.recovery,
        pass(),
    )?;
    company.prepare(&replacement, 4)?;
    assert!(update(company.path(), None).is_err());
    assert!(update(company.path(), Some(company.vault.card.head())).is_err());
    let change = Change(Some(|| {
        update(company.path(), Some(replacement.card.head()))
    }));
    assert!(
        profile
            .encrypt(
                &device,
                change,
                Destination::Stream(&mut out),
                "a",
                &[],
                false
            )
            .is_err()
    );
    assert!(out.is_empty());
    assert_eq!(
        status(None).device.as_deref(),
        Some(replacement.card.head())
    );
    company.prepare(&company.vault, 5)?;
    assert!(update(company.path(), Some(company.vault.card.head())).is_err());
    revoke()?;
    assert!(!status(None).ready);
    company.prepare(&replacement, 6)?;
    assert!(update(company.path(), None).is_err());
    let other = Profile::create(company.path(), "Different", &owner()?, pass())?;
    company.policy(&other, 1)?;
    company.prepare(&other, 7)?;
    assert!(update(company.path(), Some(other.card.head())).is_err());
    company.policy(&other, 2)?;
    company.prepare(&other, 8)?;
    update(company.path(), Some(other.card.head()))?;
    assert_eq!(status(None).revision, Some(2));
    Ok(())
}

#[test]
fn machine_policy_preserves_original_roles_and_protects_new_copies() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let owner_a = owner()?;
    let p = Profile::create(work.path(), "Original", &owner_a, pass())?;
    let personal = protect(&p, &[])?;
    company.install()?;
    assert!(protect(&p, &[]).is_err());
    let p = Profile::select(work.path(), None)?;
    let managed = protect(&p, &[])?;
    let reader = ReaderIdentity::recovery(&owner_a, Some(&p))?;
    let out = work.path().join("archive");
    let device = p.unlock(pass())?;
    assert!(
        reader
            .recover_archive(&personal[..], &out, &device, |_| Ok(()))
            .is_err()
    );
    assert!(!out.exists());
    reader.recover_archive(&managed[..], &out, &device, |_| Ok(()))?;
    company.assert_recovers(&fs::read(out)?)?;
    let target = Profile::create(work.path(), "New", &owner()?, pass())?;
    let copy = work.path().join("copy");
    reader.check_file(&personal[..])?.protect_personal_copy(
        &target,
        &target.unlock(pass())?,
        &copy,
        |_| Ok(()),
    )?;
    company.assert_recovers(&fs::read(copy)?)?;
    let mut staged = reader.check_archive(&managed[..], &device)?;
    let unavailable = work.path().join("unavailable");
    assert!(
        staged
            .save(Destination::File(&unavailable), |_| revoke())
            .is_err()
    );
    assert!(!unavailable.exists());
    let mut plaintext = Vec::new();
    reader.decrypt(
        &managed[..],
        Destination::Stream(&mut plaintext),
        |_| Ok(()),
    )?;
    assert_eq!(plaintext, b"example");
    Ok(())
}

#[test]
#[ignore = "generate a current, public-only kit for the isolated system installation drill"]
fn prepare_runner_kit() -> Result<()> {
    let output = std::env::var_os("MOOSEOFT_RUNNER_KIT").context("missing runner kit directory")?;
    let output = Path::new(&output);
    let company = Company::new()?;
    CLOCK.set(None);
    company.prepare(&company.vault, 1)?;
    for item in ["company.renewal", "company.contact", "company.policy"] {
        fs::copy(company.path().join(item), output.join(item))?;
    }
    let mut pins = serde_json::to_value(company.pins())?;
    pins["device"] = company.vault.card.head().into();
    fs::write(output.join("pins.json"), serde_json::to_vec(&pins)?)?;
    Ok(())
}

#[test]
fn managed_recipient_alias_cannot_select_a_personal_contact() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    company.install()?;
    let employee = Profile::create(work.path(), "Worker", &owner()?, pass())?;
    // A personal contact may share a display name with the locked recipient.
    let alias = &company.vault.card.state().name;
    employee.import(
        &company
            .signer
            .introduction(&company.signer.unlock(pass())?)?,
        Some(alias),
    )?;
    assert!(employee.check_contact_edit(alias).is_err());
    employee.check_contact_edit(company.signer.card.fingerprint())?;
    employee.confirm_device(
        company.signer.card.fingerprint(),
        company.signer.card.head(),
    )?;
    employee.check_contact_edit("Another contact")?;
    assert!(
        employee
            .import(&fs::read(company.path().join("company.contact"))?, None)
            .is_err()
    );
    let to = [alias.clone()];
    assert!(employee.preview_encryption("a", &to, false).is_err());
    let out = work.path().join("copy.moose");
    let result = employee.encrypt(
        &employee.unlock(pass())?,
        &b"example"[..],
        Destination::File(&out),
        "a",
        &to,
        false,
    );
    assert!(result.is_err());
    assert!(!out.try_exists()?);
    Ok(())
}

#[test]
fn refresh_cannot_extend_an_old_card_or_replace_a_pinned_device() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    company.install()?;
    let employee = Profile::create(work.path(), "Worker", &owner()?, pass())?;
    let first = fs::read(company.path().join("company.renewal"))?;
    at(5);
    company.sign(&company.vault, 2)?;
    update(company.path(), None)?;
    let report = status(None);
    assert_eq!(report.card_expires, Some(START + 30 * DAY));
    assert_eq!(report.confirmation_expires, Some(START + 35 * DAY));
    assert_eq!(report.effective_expiry, report.card_expires);
    at(4);
    let early = status(None);
    assert!(early.blocked.unwrap().contains("not yet valid"));
    assert!(!early.renew_soon);
    at(6);
    company.prepare(&company.vault, 3)?;
    let fresh = fs::read(company.path().join("company.renewal"))?;
    fs::write(company.path().join("company.renewal"), first)?;
    assert!(update(company.path(), None).is_err());
    fs::write(company.path().join("company.renewal"), fresh)?;
    at(5);
    assert!(update(company.path(), None).is_err());
    at(30);
    let late = status(None);
    assert!(!late.ready && !late.renew_soon);
    assert!(late.blocked.unwrap().contains("expired"));
    assert!(employee.preview_encryption("a", &[], true).is_err());
    update(company.path(), None)?;
    assert!(status(None).ready);
    assert!(employee.preview_encryption("a", &[], true).is_ok());
    company.prepare(&company.vault, 3)?;
    assert!(update(company.path(), None).is_err());
    assert_eq!(status(None).effective_expiry, Some(START + 36 * DAY));
    Ok(())
}

#[test]
fn preexisting_personal_policy_conflicts_survive_machine_management() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let authority = owner()?;
    let mut old = Profile::create(work.path(), "Existing", &authority, pass())?;
    old.install_company_policy(
        &authority.sign_company_policy(&old.card, 1)?,
        &authority.fingerprint(),
    )?;
    company.install()?;
    let existing = Profile::select(work.path(), None)?;
    assert!(!status(Some(&existing)).ready);
    assert!(protect(&existing, &[]).is_err());
    remove()?;
    let restored = Profile::select(work.path(), None)?;
    assert_eq!(restored.company_policy(), old.company_policy());
    assert!(protect(&restored, &[]).is_ok());
    Ok(())
}

#[test]
fn interrupted_installation_and_missing_renewable_files_fail_closed() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let control = work.path().join("managed");
    // Process stopped after creating the requirement and lock, before activation.
    drop(mooseoft_platform::machine::MachineStore::administer(true)?);
    let status_before = status(None);
    assert!(status_before.managed && !status_before.ready);
    company.install()?;
    let state = control.join("state");
    let original = fs::read(&state)?;
    company.prepare(&company.vault, 2)?;
    // A staged file left by interruption is inert. Retry must install from the kit.
    fs::write(control.join(".tmp-leftover"), b"partial update")?;
    assert_eq!(status(None).sequence, Some(1));
    update(company.path(), None)?;
    assert_eq!(status(None).sequence, Some(2));
    assert_ne!(original, fs::read(&state)?);
    fs::remove_file(company.path().join("company.renewal"))?;
    assert!(update(company.path(), None).is_err());
    assert!(status(None).ready && status(None).last_update_failed);
    fs::remove_file(&state)?;
    assert_eq!(status(None).exit_code(), 6);
    assert!(status(None).summary().contains("Contact IT"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        symlink(control.join(".tmp-leftover"), &state)?;
        assert!(!status(None).ready);
        fs::remove_file(&state)?;
        fs::write(&state, original)?;
        fs::set_permissions(&state, fs::Permissions::from_mode(0o666))?;
        assert!(!status(None).ready);
    }
    Ok(())
}

#[test]
fn managed_folder_and_preexisting_profile_require_the_company() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let worker = owner()?;
    let old = Profile::create(work.path(), "Old", &worker, pass())?;
    old.import(&fs::read(company.path().join("company.contact"))?, None)?;
    old.confirm_device(company.vault.card.fingerprint(), company.vault.card.head())?;
    company.install()?;
    let p = Profile::load(work.path(), &worker.fingerprint())?;
    let id = company.vault.card.fingerprint();
    let head = company.vault.card.head();
    assert!(p.confirm_device(id, head).is_err());
    assert!(p.retire_checked(id, head, Retirement::LostDevice).is_err());
    let folder = work.path().join("folder");
    fs::create_dir(&folder)?;
    fs::write(folder.join("data"), b"example")?;
    let collection = Collection::from_paths(&[folder])?;
    let mut buffer = Vec::new();
    p.encrypt_collection(
        &p.unlock(pass())?,
        &collection,
        Destination::Stream(&mut buffer),
        "folder",
        &[id.to_owned()],
        false,
    )?;
    let dir = work.path().join("recovered");
    ReaderIdentity::recovery(&company.recovery, None)?.decrypt(
        &buffer[..],
        Destination::Directory(&dir),
        |_| Ok(()),
    )?;
    assert_eq!(fs::read(dir.join("data"))?, b"example");
    Ok(())
}

#[test]
fn first_install_keeps_the_retirement_from_a_replacement_card() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let old = company.vault.card.head();
    let replacement = Profile::create_replacement(
        &company.path().join("replacement"),
        "Vault",
        &company.recovery,
        pass(),
        Some(old),
    )?;
    company.prepare(&replacement, 2)?;
    install(
        company.path(),
        company.pins(),
        replacement.card.head(),
        1,
        2,
    )?;
    company.prepare(&company.vault, 3)?;
    assert!(
        update(company.path(), Some(old)).is_err(),
        "an imported replacement proof retires its previous device even on a new computer"
    );
    assert_eq!(
        status(None).device.as_deref(),
        Some(replacement.card.head())
    );
    Ok(())
}

#[test]
fn routine_update_cannot_adopt_another_policy_revision() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    company.install()?;
    company.policy(&company.vault, 2)?;
    company.prepare(&company.vault, 2)?;
    assert!(
        update(company.path(), None).is_err(),
        "routine renewal must preserve the approved policy"
    );
    assert_eq!(status(None).revision, Some(1));
    update(company.path(), Some(company.vault.card.head()))?;
    assert_eq!(status(None).revision, Some(2));
    Ok(())
}

#[cfg(unix)]
#[test]
fn public_kit_must_contain_regular_files() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let card = company.path().join("company.contact");
    let other = company.path().join("elsewhere");
    fs::rename(&card, &other)?;
    std::os::unix::fs::symlink(&other, &card)?;
    assert!(company.install().is_err());
    assert!(!status(None).managed);
    Ok(())
}

#[cfg(feature = "guest-candidate")]
#[test]
fn guest_publication_rechecks_machine_enrollment_renewal_and_expiry() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let _fixture = mooseoft_platform::machine::test_location(work.path());
    let paper = owner()?;
    let home = work.path().join("employee");
    let employee = Profile::create(&home, "Employee", &paper, pass())?;
    let input = work.path().join("note");
    let out = work.path().join("share");
    fs::write(&input, b"example")?;
    let stage = |p: &Profile| p.preview_guest(&input, None, false);
    let device = employee.unlock(pass())?;
    let personal = employee.stage_guest(&device, stage(&employee)?, &out)?;
    company.install()?;
    assert!(personal.publish().is_err() && !out.exists());
    let employee = Profile::select(&home, None)?;
    let alternate = Profile::create(&work.path().join("other"), "Restored", &paper, pass())?;
    for sender in [&employee, &alternate] {
        let plan = stage(sender)?;
        let (policy, head) = plan.company_recovery().unwrap();
        assert_eq!(policy.recipient, company.vault.card.fingerprint());
        assert_eq!(head, company.vault.card.head());
        let pending = sender.stage_guest(&sender.unlock(pass())?, plan, &out)?;
        if sender.card.head() == employee.card.head() {
            at(24);
            company.prepare(&company.vault, 2)?;
            update(company.path(), None)?;
            // Cross the original deadline while the reviewed device is still valid.
            at(31);
        }
        let receipt = pending.publish()?;
        let bytes = fs::read(&out)?;
        fs::remove_file(&out)?;
        company.assert_recovers(&bytes)?;
        assert_eq!(&*guest::review(&bytes, &receipt.key)?.approve(), b"example");
        assert!(
            ReaderIdentity::recovery(&paper, None)?
                .check_file(&bytes[..])
                .is_err()
        );
    }
    let pending = employee.stage_guest(&device, stage(&employee)?, &out)?;
    at(54);
    assert!(pending.publish().is_err() && !out.exists());
    assert!(stage(&alternate).is_err());
    company.prepare(&company.vault, 3)?;
    update(company.path(), None)?;
    let pending = employee.stage_guest(&device, stage(&employee)?, &out)?;
    let old_plan = stage(&employee)?;
    let replacement = Profile::create(
        &company.path().join("new"),
        "Vault",
        &company.recovery,
        pass(),
    )?;
    company.prepare(&replacement, 4)?;
    update(company.path(), Some(replacement.card.head()))?;
    assert!(pending.publish().is_err() && !out.exists());
    let current = Profile::select(&home, None)?;
    assert!(current.publish_guest(&device, old_plan, &out).is_err() && !out.exists());
    assert_eq!(
        stage(&current)?.company_recovery().unwrap().1,
        replacement.card.head()
    );
    Ok(())
}

#[cfg(feature = "guest-candidate")]
#[test]
fn guest_paused_writes_preserve_existing_access() -> Result<()> {
    let company = Company::new()?;
    let work = tempdir()?;
    let root = work.path();
    let _fixture = mooseoft_platform::machine::test_location(root);
    let mut conflicting = Profile::create(root, "Personal", &owner()?, pass())?;
    let issuer = owner()?;
    conflicting.install_company_policy(
        &issuer.sign_company_policy(&conflicting.card, 1)?,
        &issuer.fingerprint(),
    )?;
    company.install()?;
    let input = root.join("note");
    let out = root.join("share");
    fs::write(&input, b"example")?;
    let conflict = Profile::load(root, conflicting.card.fingerprint())?;
    assert!(conflict.preview_guest(&input, None, false).is_err());
    let conflicting_device = Profile::create(root, "Vault", &company.recovery, pass())?;
    assert!(
        conflicting_device
            .preview_guest(&input, None, false)
            .is_err()
    );
    let home = root.join("employee");
    let employee = Profile::create(&home, "Employee", &owner()?, pass())?;
    let device = employee.unlock(pass())?;
    let preview = || employee.preview_guest(&input, None, true);
    let receipt = employee.publish_guest(&device, preview()?, &out)?;
    let bytes = fs::read(&out)?;
    fs::remove_file(&out)?;
    let state = root.join("managed/state");
    let backup = root.join("saved");
    for failure in ["missing", "damaged", "revoked"] {
        let pending = employee.stage_guest(&device, preview()?, &out)?;
        if failure == "revoked" {
            revoke()?;
        } else {
            fs::rename(&state, &backup)?;
            if failure == "damaged" {
                fs::write(&state, b"damaged")?;
            }
        }
        assert!(pending.publish().is_err() && !out.exists());
        let fresh = Profile::select(&home, None)?;
        assert!(fresh.preview_guest(&input, None, false).is_err());
        let mut plain = Vec::new();
        ReaderIdentity::daily(&fresh, &device)?.decrypt(
            &bytes[..],
            Destination::Stream(&mut plain),
            |_| Ok(()),
        )?;
        assert_eq!(plain, b"example");
        company.assert_recovers(&bytes)?;
        assert_eq!(&*guest::review(&bytes, &receipt.key)?.approve(), b"example");
        if failure != "revoked" {
            fs::rename(&backup, &state)?;
        }
    }
    Ok(())
}
