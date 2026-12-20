//! Run by the release check in an isolated Secret Service session or Windows VM.
#![cfg(any(target_os = "linux", windows))]

use anyhow::{Result, ensure};
use mooseoft_app::{Profile, Recovery, new_phrase};
use std::{env, path::PathBuf, process::Command};

#[test]
#[ignore = "requires an isolated native credential store and two verified packages"]
fn desktop_to_cli() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().join("profile");
    let cli = env::var_os("MOOSEOFT_PACKAGED_CLI").unwrap();
    let desktop = env::var_os("MOOSEOFT_PACKAGED_DESKTOP").unwrap();
    let driver = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/release_exchange.py");
    Profile::create(
        &home,
        "Release test",
        &Recovery::derive(&new_phrase()?)?,
        None,
    )?;
    let result = Command::new(env::var_os("MOOSEOFT_TEST_PYTHON").unwrap())
        .arg("-B")
        .arg(driver)
        .arg(home)
        .arg(cli)
        .arg(desktop)
        .status()?;
    ensure!(result.success(), "packaged Desktop to CLI exchange failed");
    Ok(())
}
