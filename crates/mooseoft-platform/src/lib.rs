//! Private state, device-secret protection and conditional publication.
mod directory;
mod home;
mod secrets;
mod space;
pub use space::{DiskSpace, directory_volume, disk_space};
mod state;
use anyhow::{Result, ensure};
pub use directory::{publish, publish_directory};
pub use home::default_home;
pub use secrets::*;
pub use state::{create_state, lock_home, open_home, open_state, remove_state, replace_state};
#[cfg(test)]
use std::{fs, io::Write};
use std::{fs::File, io::Read, path::Path};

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

/// Make a published directory entry durable before retiring an external credential.
pub fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    state::sync_directory(&open_home(parent(path), false)?)?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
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
