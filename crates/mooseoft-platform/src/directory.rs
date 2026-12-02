//! Atomic publication of verified directory exports.
use anyhow::{Context, Result, ensure};
use cap_std::fs::Dir;
use rand::{RngCore, rngs::OsRng};
use std::path::Path;

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
mod unix;
#[cfg(windows)]
mod windows;

/// The writer receives the open private tree. Publication requires a fresh destination.
pub fn publish_directory(path: &Path, write: impl FnOnce(&Dir) -> Result<()>) -> Result<()> {
    ensure!(!path.try_exists()?, "destination already exists");
    let name = path.file_name().context("choose a new output folder")?;
    let mut random = [0; 16];
    OsRng.try_fill_bytes(&mut random)?;
    let stage = format!(".mooseoft-{:032x}", u128::from_be_bytes(random));
    #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
    return unix::publish(super::parent(path), name, &stage, write);
    #[cfg(windows)]
    return windows::publish(super::parent(path), name, &stage, write);
    #[cfg(not(any(
        windows,
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android"
    )))]
    {
        let _ = (name, stage, write);
        anyhow::bail!("atomic folder publication is unavailable on this platform")
    }
}
