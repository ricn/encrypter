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
    alice.verify_contact("Bob", bob.card.fingerprint(), None)?;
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
fn interrupted_migration_can_retry_into_an_empty_destination() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let legacy = legacy_dir(home);
    let new = home.join(".mooseoft/encrypter");
    let output = cli(home).args(["identity", "list"]).output()?;
    assert!(output.status.success() && output.stdout.is_empty());
    assert!(!legacy.exists() && !new.exists());
    fs::create_dir_all(&new)?;
    let owner = Recovery::derive(&new_phrase()?)?;
    let profile = Profile::create(&legacy, "Owner", &owner, Some("test vault".into()))?;
    let contacts = profile.path().with_extension("contacts");
    symlink(legacy.join("missing"), &contacts)?;
    let failed = cli(home).args(["identity", "list"]).output()?;
    assert!(!failed.status.success());
    assert!(fs::read_dir(&new)?.next().is_none());
    assert!(profile.path().is_file());
    fs::remove_file(contacts)?;
    let retried = cli(home).args(["identity", "list"]).output()?;
    assert!(retried.status.success());
    assert!(String::from_utf8(retried.stdout)?.contains(owner.fingerprint().as_str()));
    Ok(())
}
