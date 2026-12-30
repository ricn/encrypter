//! Private state, device-secret protection and conditional publication.
mod directory;
mod guest;
mod home;
pub use guest::{guest_input_length, open_guest_input};
pub mod machine;
mod secrets;
mod space;
pub use space::{DiskSpace, directory_volume, disk_space};
mod state;
use anyhow::{Result, ensure};
pub use directory::{publish, publish_directory};
pub use home::default_home;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use home::{NATIVE_ENROLLMENT, migrate_home};
pub use secrets::*;
pub use state::{create_state, lock_home, open_home, open_state, remove_state, replace_state};
#[cfg(test)]
use std::{fs, io::Write};
use std::{fs::File, io::Read, path::Path};

pub fn bounded_read(mut input: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    input
        .by_ref()
        .take((limit as u64).saturating_add(1))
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
    fn bounded_reads_accept_exact_limits_and_stop_at_the_first_excess_byte() -> Result<()> {
        assert_eq!(bounded_read(&b"abc"[..], usize::MAX)?, b"abc");
        assert_eq!(bounded_read(&b"abc"[..], 3)?, b"abc");
        assert!(bounded_read(std::io::empty(), 0)?.is_empty());
        let mut input = &b"abcde"[..];
        assert!(bounded_read(&mut input, 3).is_err());
        assert_eq!(input, b"e");
        Ok(())
    }

    #[test]
    fn bounded_reads_keep_the_original_error_after_an_interruption() {
        use std::io::{self, ErrorKind};

        struct InterruptedReader(u8);
        impl Read for InterruptedReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if buf.is_empty() {
                    return Ok(0);
                }
                self.0 += 1;
                match self.0 {
                    1 => Err(ErrorKind::Interrupted.into()),
                    2 => {
                        buf[0] = 42;
                        Ok(1)
                    }
                    _ => Err(ErrorKind::BrokenPipe.into()),
                }
            }
        }

        let mut reader = InterruptedReader(0);
        let error = bounded_read(&mut reader, 2).unwrap_err();
        assert_eq!(reader.0, 3);
        assert_eq!(
            error.downcast::<io::Error>().unwrap().kind(),
            ErrorKind::BrokenPipe
        );
    }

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

#[cfg(test)]
mod publication_tests;

fn sync_file(file: &File) -> std::io::Result<()> {
    #[cfg(test)]
    publication_tests::before_sync(file)?;
    file.sync_all()
}
