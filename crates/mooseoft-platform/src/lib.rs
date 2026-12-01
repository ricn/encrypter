//! Private state, device-secret protection and conditional publication.
mod directory;
mod home;
mod secrets;
use anyhow::{Result, ensure};
pub use directory::publish_directory;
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
            stage.write("partial", b"partial")?;
            anyhow::bail!("interrupted")
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        let raced = publish_directory(&out, |stage| {
            stage.write("complete", b"complete")?;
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
