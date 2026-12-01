//! Private state, device-secret protection and conditional publication.
mod home;
mod secrets;
use anyhow::{Result, ensure};
pub use home::default_home;
pub use secrets::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub fn lock_home(home: &Path) -> Result<File> {
    create_private_dir(home)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("state.lock"))?;
    file.lock()?;
    Ok(file)
}

fn create_private_dir(path: &Path) -> Result<()> {
    let mut dir = fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    Ok(dir.create(path)?)
}

pub fn bounded_read(mut input: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    input
        .by_ref()
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "input exceeds size limit");
    Ok(data)
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(parent(path))?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub fn publish<T>(path: &Path, write: impl FnOnce(&mut File) -> Result<T>) -> Result<T> {
    ensure!(!path.try_exists()?, "destination already exists");
    let mut file = NamedTempFile::new_in(parent(path))?;
    let result = write(file.as_file_mut())?;
    file.as_file_mut().flush()?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    sync_parent(path)?;
    Ok(result)
}

/// Build the complete tree beside its destination and commit it without replacing another entry.
pub fn publish_directory(path: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    ensure!(!path.try_exists()?, "destination already exists");
    let mut builder = tempfile::Builder::new();
    builder.prefix(".mooseoft-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let stage = builder.tempdir_in(parent(path))?;
    write(stage.path())?;
    rename_directory_noclobber(stage.path(), path)?;
    let _ = stage.keep();
    sync_parent(path)
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn rename_directory_noclobber(from: &Path, to: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

#[cfg(windows)]
fn rename_directory_noclobber(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |path: &Path| -> Result<Vec<u16>> {
        let path: Vec<u16> = std::path::absolute(path)?
            .as_os_str()
            .encode_wide()
            .collect();
        ensure!(!path.contains(&0), "invalid destination path");
        Ok(path.into_iter().chain([0]).collect())
    };
    let (from, to) = (wide(from)?, wide(to)?);
    // Both strings are NUL-terminated. MoveFileW fails if the destination exists.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android"
)))]
fn rename_directory_noclobber(_: &Path, _: &Path) -> Result<()> {
    anyhow::bail!("atomic folder publication is unavailable on this platform")
}

/// Caller must hold the state lock. Only internal state files may be replaced.
pub fn replace_state(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = NamedTempFile::new_in(parent(path))?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    sync_parent(path)
}

pub fn private_stage() -> Result<File> {
    Ok(tempfile::tempfile()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn folder_publication_cleans_up_and_respects_a_concurrent_destination() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("export");
        let failed = publish_directory(&out, |stage| {
            fs::write(stage.join("partial"), b"partial")?;
            anyhow::bail!("interrupted")
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        let raced = publish_directory(&out, |stage| {
            fs::write(stage.join("complete"), b"complete")?;
            fs::create_dir(&out)?;
            Ok(())
        });
        assert!(raced.is_err());
        assert_eq!(fs::read_dir(out)?.count(), 0);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn publication_is_no_clobber_even_for_aliases_and_competing_writers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        let alias = dir.path().join("alias");
        fs::write(&source, b"original")?;
        fs::hard_link(&source, &alias)?;
        assert!(publish(&alias, |_| Ok(())).is_err());
        assert_eq!(fs::read(source)?, b"original");
        let out = dir.path().join("new");
        assert!(
            publish(&out, |f| -> Result<()> {
                f.write_all(b"incomplete")?;
                anyhow::bail!("canceled")
            })
            .is_err()
        );
        assert!(!out.exists());
        thread::scope(|s| {
            let handles: Vec<_> = (0..4)
                .map(|i| {
                    let path = &out;
                    s.spawn(move || publish(path, |f| Ok(f.write_all(&[i; 256])?)))
                })
                .collect();
            assert_eq!(
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap())
                    .filter(Result::is_ok)
                    .count(),
                1
            );
        });
        let winner = fs::read(out)?;
        assert_eq!(winner, vec![winner[0]; 256]);
        Ok(())
    }
}
