#![cfg(any(target_os = "linux", target_os = "macos"))]

use anyhow::Result;
use mooseoft_app::{Profile, Recovery, SecretString, new_phrase};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Stdio},
};

fn cli(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mooseoft"));
    cmd.env("HOME", home)
        .env_remove("MOOSEOFT_HOME")
        .env("XDG_DATA_HOME", home.join("custom-xdg"));
    cmd
}

fn legacy_dir(home: &Path) -> std::path::PathBuf {
    #[cfg(target_os = "linux")]
    let path = home.join("custom-xdg/encrypter");
    #[cfg(target_os = "macos")]
    let path = home.join("Library/Application Support/com.Mooseoft.Encrypter");
    path
}

#[test]
fn identity_show_reports_a_closed_pipe_without_panicking() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    Profile::create(
        home,
        "Test",
        &Recovery::derive(&new_phrase()?)?,
        Some("vault".into()),
    )?;
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    let result = cli(home)
        .arg("--home")
        .arg(home)
        .args(["identity", "show"])
        .stdout(writer)
        .output()?;
    assert_eq!(result.status.code(), Some(1));
    assert!(!String::from_utf8(result.stderr)?.contains("panicked"));
    Ok(())
}

#[test]
fn default_home_reconciles_legacy_intents_even_after_migration() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let legacy = legacy_dir(home);
    let new = home.join(".mooseoft/encrypter");
    let pending = legacy.join(".native-enrollment");
    // A copied intent must be discarded without contacting the native store.
    let copied = br#"{"directory":[0,0],"evidence":""}"#;
    fs::create_dir_all(&legacy)?;
    let list = || cli(home).args(["identity", "list"]).output();
    fs::write(&pending, copied)?;
    assert!(list()?.status.success());
    assert!(!pending.exists(), "an intent alone must trigger cleanup");
    assert!(!new.exists());

    let owner = Recovery::derive(&new_phrase()?)?;
    Profile::create(&legacy, "Reader", &owner, Some("test vault".into()))?;
    fs::write(&pending, copied)?;
    assert!(list()?.status.success());
    assert!(!pending.exists() && !new.join(".native-enrollment").exists());
    Profile::select(&new, None)?.unlock(Some("test vault".into()))?;

    fs::write(&pending, copied)?;
    assert!(list()?.status.success());
    assert!(
        !pending.exists(),
        "an older migration may have skipped cleanup"
    );
    // The old path may be repurposed once the migration has finished.
    fs::rename(&legacy, home.join("backup"))?;
    fs::write(&legacy, b"unrelated file")?;
    let active = list()?;
    assert!(
        active.status.success(),
        "a retired backup path blocked the current home"
    );
    assert!(String::from_utf8(active.stdout)?.contains(owner.fingerprint().as_str()));
    Ok(())
}

#[test]
fn default_moves_to_dot_directory_and_overrides_select_their_own_store() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let legacy = legacy_dir(home);
    let new = home.join(".mooseoft/encrypter");
    let env_store = home.join("env-store");
    let pass = || Some(SecretString::from("test vault"));
    let alice = Profile::create(&legacy, "Alice", &Recovery::derive(&new_phrase()?)?, pass())?;
    let bob = Profile::create(
        &env_store,
        "Bob",
        &Recovery::derive(&new_phrase()?)?,
        pass(),
    )?;
    alice.import(&bob.introduction(&bob.unlock(pass())?)?, None)?;
    alice.confirm_device("Bob", bob.card.head())?;
    fs::write(legacy.join("unrelated"), b"keep in place")?;

    let overridden = cli(home)
        .env("MOOSEOFT_HOME", &env_store)
        .args(["identity", "show"])
        .output()?;
    assert!(overridden.status.success());
    assert!(String::from_utf8(overridden.stdout)?.contains(bob.path().to_str().unwrap()));
    let flagged = cli(home)
        .env("MOOSEOFT_HOME", &env_store)
        .arg("--home")
        .arg(&legacy)
        .args(["identity", "show"])
        .output()?;
    assert!(flagged.status.success());
    assert!(String::from_utf8(flagged.stdout)?.contains(alice.path().to_str().unwrap()));
    assert!(!new.exists());

    let mut readers = Vec::new();
    for _ in 0..3 {
        readers.push(
            cli(home)
                .args(["identity", "show"])
                .stdout(Stdio::piped())
                .spawn()?,
        );
    }
    let new_profile = new.join(alice.path().file_name().unwrap());
    for reader in readers {
        let output = reader.wait_with_output()?;
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout)?.contains(new_profile.to_str().unwrap()));
    }
    let restored = Profile::load(&new, alice.card.fingerprint())?;
    restored.unlock(pass())?;
    assert!(
        restored
            .contacts()?
            .by_root(bob.card.fingerprint())
            .unwrap()
            .pinned()
    );
    assert_eq!(fs::read(&new_profile)?, fs::read(alice.path())?);
    assert_eq!(fs::metadata(&new)?.permissions().mode() & 0o777, 0o700);
    assert_eq!(
        fs::metadata(new_profile)?.permissions().mode() & 0o777,
        0o600
    );
    assert!(!new.join("unrelated").exists());

    Profile::create(&legacy, "Later", &Recovery::derive(&new_phrase()?)?, pass())?;
    let output = cli(home).args(["identity", "list"]).output()?;
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout)?.lines().count(), 1);
    Ok(())
}

#[test]
fn interrupted_migration_can_retry_and_completed_migration_only_runs_once() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let legacy = legacy_dir(home);
    let new = home.join(".mooseoft/encrypter");
    let output = cli(home).args(["identity", "list"]).output()?;
    assert!(output.status.success() && output.stdout.is_empty());
    assert!(!legacy.exists() && !new.exists());
    let owner = Recovery::derive(&new_phrase()?)?;
    let profile = Profile::create(&legacy, "Owner", &owner, Some("test vault".into()))?;
    let contacts = profile.path().with_extension("contacts");
    symlink(legacy.join("missing"), &contacts)?;
    let failed = cli(home).args(["identity", "list"]).output()?;
    assert!(!failed.status.success());
    assert!(!new.exists());
    assert!(profile.path().is_file());
    fs::remove_file(contacts)?;
    let retried = cli(home).args(["identity", "list"]).output()?;
    assert!(retried.status.success());
    assert!(String::from_utf8(retried.stdout)?.contains(owner.fingerprint().as_str()));
    fs::remove_dir_all(&new)?;
    let removed = cli(home).args(["identity", "list"]).output()?;
    assert!(removed.status.success() && removed.stdout.is_empty());
    assert!(!new.exists() && profile.path().is_file());
    Ok(())
}

#[test]
fn an_existing_default_folder_stays_authoritative_after_removal() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let new = home.join(".mooseoft/encrypter");
    let legacy = legacy_dir(home);
    fs::create_dir_all(&new)?;
    fs::create_dir_all(&legacy)?;
    // A migration would copy this file and report an invalid profile.
    fs::write(
        legacy.join(format!("{}.profile", "0".repeat(64))),
        b"old backup",
    )?;
    for _ in 0..2 {
        let empty = cli(home).args(["identity", "list"]).output()?;
        assert!(empty.status.success() && empty.stdout.is_empty());
        if new.exists() {
            fs::remove_dir(&new)?;
        }
    }
    assert!(!new.exists());
    Ok(())
}

#[test]
fn legacy_profiles_are_reported_separately_and_never_used_as_hybrid_profiles() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let classic = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/identity/legacy-x25519/2acd97b0e978ff4bf0d38a5503e97d26d1585c38dd4485bae4bb14601ca69f20.profile");
    let original = fs::read(&classic)?;
    let installed = home.join(classic.file_name().unwrap());
    fs::write(&installed, &original)?;
    let old_id = classic.file_stem().unwrap().to_str().unwrap();
    let old_owner = Recovery::derive(&mooseoft_app::parse_phrase(&format!(
        "{}art",
        "abandon ".repeat(23)
    ))?)?;
    assert_ne!(old_owner.fingerprint(), old_id);
    let current = Profile::create(home, "Current", &old_owner, Some("test vault".into()))?;
    let list = cli(home)
        .arg("--home")
        .arg(home)
        .args(["identity", "list"])
        .output()?;
    assert!(list.status.success());
    assert_eq!(
        String::from_utf8(list.stdout)?,
        format!("{}  Current\n", current.card.fingerprint())
    );
    assert!(String::from_utf8(list.stderr)?.contains("experimental profile"));
    assert_eq!(
        Profile::select(home, None)?.card.fingerprint(),
        current.card.fingerprint()
    );
    assert!(
        Profile::select(home, Some(old_id))
            .err()
            .unwrap()
            .is::<mooseoft_app::UnsupportedLocalFormat>()
    );

    fs::copy(
        current.path(),
        home.join(format!("{}.profile", "0".repeat(64))),
    )?;
    let inventory = Profile::discover(home)?;
    assert_eq!(inventory.available.len(), 1);
    assert_eq!(inventory.unavailable.len(), 2);
    assert!(
        inventory
            .unavailable
            .iter()
            .any(|issue| !issue.is_prototype()
                && issue.error.to_string() == "profile fingerprint mismatch")
    );
    assert!(Profile::select(home, None).is_err());
    assert_eq!(fs::read(installed)?, original);
    Ok(())
}
