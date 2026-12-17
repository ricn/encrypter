//! Atomic publication of verified directory exports.
use anyhow::{Context, Result, ensure};
use cap_std::fs::Dir;
use rand::{TryRng, rngs::SysRng};
use std::{fs::File, path::Path};

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
mod unix;
#[cfg(windows)]
pub(crate) mod windows;

pub(crate) fn stage_name() -> Result<String> {
    let mut random = [0; 16];
    SysRng.try_fill_bytes(&mut random)?;
    Ok(format!(".mooseoft-{:032x}", u128::from_be_bytes(random)))
}

/// Privately stage a regular file, then publish the same file to the selected directory.
pub fn publish<T>(path: &Path, write: impl FnOnce(&mut File) -> Result<T>) -> Result<T> {
    ensure!(!path.try_exists()?, "destination already exists");
    let name = path.file_name().context("choose a new output file")?;
    let stage = stage_name()?;
    #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
    return unix::publish_file(super::parent(path), name, &stage, write);
    #[cfg(windows)]
    return windows::publish_file(super::parent(path), name, &stage, write);
    #[cfg(not(any(
        windows,
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android"
    )))]
    anyhow::bail!("private file publication is unavailable on this platform")
}

/// The writer receives the open private tree. Publication requires a fresh destination.
pub fn publish_directory(path: &Path, write: impl FnOnce(&Dir) -> Result<()>) -> Result<()> {
    ensure!(!path.try_exists()?, "destination already exists");
    let name = path.file_name().context("choose a new output folder")?;
    let stage = stage_name()?;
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
