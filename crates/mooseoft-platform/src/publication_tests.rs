use super::*;
use std::{
    cell::Cell,
    io,
    process::{self, Command},
};

#[derive(Clone, Copy)]
enum Fault {
    File,
    #[cfg(unix)]
    Directory,
    Exit,
}

thread_local! {
    static FAULT: Cell<Option<Fault>> = const { Cell::new(None) };
}

// Only the selected test thread can intercept a sync. Never expose a runtime switch.
pub(super) fn before_sync(file: &File) -> io::Result<()> {
    match FAULT.get() {
        None => return Ok(()),
        Some(Fault::Exit) => process::exit(73),
        #[cfg(unix)]
        Some(Fault::Directory) if !file.metadata()?.is_dir() => return Ok(()),
        Some(Fault::File) if !file.metadata()?.is_file() => return Ok(()),
        _ => {}
    }
    FAULT.set(None);
    Err(io::Error::other("injected sync failure"))
}

fn write_output(out: &Path, tree: bool) -> Result<()> {
    if tree {
        publish_directory(out, |stage| Ok(stage.write("member", b"complete")?))
    } else {
        publish(out, |stage| Ok(stage.write_all(b"complete")?))
    }
}

#[cfg(unix)]
#[test]
fn parent_sync_failure_reports_publication_and_blocks_overwrite() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for tree in [false, true] {
        let out = dir.path().join(if tree { "tree" } else { "file" });
        FAULT.set(Some(Fault::Directory));
        let error = write_output(&out, tree).unwrap_err();
        assert!(error.to_string().contains("published"), "{error:#}");
        assert_eq!(error.root_cause().to_string(), "injected sync failure");
        let bytes = if tree {
            out.join("member")
        } else {
            out.clone()
        };
        assert_eq!(fs::read(&bytes)?, b"complete");
        assert!(write_output(&out, tree).is_err());
        assert_eq!(fs::read(bytes)?, b"complete");
    }
    Ok(())
}

#[test]
fn failed_sync_preserves_prior_state_and_allows_retry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("export");
    FAULT.set(Some(Fault::File));
    assert!(write_output(&out, false).is_err());
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    write_output(&out, false)?;
    let home = dir.path().join("home");
    open_home(&home, true)?;
    let state = home.join("test.profile");
    create_state(&state, b"prior")?;
    FAULT.set(Some(Fault::File));
    assert!(replace_state(&state, b"next").is_err());
    assert_eq!(fs::read(&state)?, b"prior");
    assert_eq!(fs::read_dir(&home)?.count(), 1);
    replace_state(&state, b"next")?;
    assert_eq!(fs::read(&state)?, b"next");
    #[cfg(unix)]
    {
        FAULT.set(Some(Fault::Directory));
        let err = replace_state(&state, b"final").unwrap_err();
        assert!(err.to_string().contains("published"), "{err:#}");
        assert_eq!(fs::read(&state)?, b"final");
        assert!(create_state(&state, b"again").is_err());
    }
    Ok(())
}

struct ShortThenFull<'a>(&'a mut File, usize);
impl Write for ShortThenFull<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.1 == 0 {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let n = self.0.write(&data[..data.len().min(self.1)])?;
        self.1 -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[test]
fn short_write_then_full_disk_never_publishes_partial_data() -> Result<()> {
    for tree in [false, true] {
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("export");
        let write =
            |f: &mut File| -> Result<()> { Ok(ShortThenFull(f, 2).write_all(b"complete")?) };
        let result = if tree {
            publish_directory(&out, |stage| {
                stage.write("first", b"complete")?;
                write(&mut stage.create("second")?.into_std())
            })
        } else {
            publish(&out, write)
        };
        assert_eq!(
            result.unwrap_err().downcast::<io::Error>().unwrap().kind(),
            io::ErrorKind::StorageFull
        );
        assert!(!out.try_exists()?);
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        write_output(&out, tree)?;
    }
    Ok(())
}

#[test]
fn abrupt_exit_leaves_only_private_staging_and_retry_works() -> Result<()> {
    const WORKER: &str = "MOOSEOFT_TEST_PUBLICATION_EXIT";
    let out = Path::new("result");
    if let Ok(case) = std::env::var(WORKER) {
        match case.as_str() {
            "tree" => publish_directory(out, |tree| {
                tree.write("member", b"partial")?;
                process::exit(73)
            })?,
            "file" => publish(out, |file| {
                file.write_all(b"partial")?;
                process::exit(73)
            })?,
            "state" => {
                FAULT.set(Some(Fault::Exit));
                replace_state(out, b"new")?;
            }
            _ => unreachable!(),
        }
        panic!("worker completed");
    }
    for case in ["file", "tree", "state"] {
        let temp = tempfile::tempdir()?;
        let home = temp.path().join("home");
        open_home(&home, true)?;
        let target = home.join(out);
        if case == "state" {
            create_state(&target, b"prior")?;
        }
        let status = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "publication_tests::abrupt_exit_leaves_only_private_staging_and_retry_works",
            ])
            .current_dir(&home)
            .env(WORKER, case)
            .output()?
            .status;
        assert_eq!(status.code(), Some(73), "{case}");
        let mut stages = Vec::new();
        for entry in fs::read_dir(&home)? {
            let path = entry?.path();
            if path != target {
                stages.push(path);
            }
        }
        assert_eq!(stages.len(), 1);
        let stage = &stages[0];
        assert!(
            stage
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".mooseoft-")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(stage)?.permissions().mode() & 0o077, 0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
            let file = File::options()
                .read(true)
                .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS)
                .open(stage)?;
            directory::windows::tests::check_acl(file.as_raw_handle(), true, case == "tree")?;
        }
        if case == "state" {
            assert_eq!(fs::read(&target)?, b"prior");
            replace_state(&target, b"retry")?;
            assert_eq!(fs::read(&target)?, b"retry");
        } else {
            assert!(!target.try_exists()?);
            write_output(&target, case == "tree")?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a disposable small tmpfs"]
fn isolated_tmpfs_runs_out_of_space_before_publication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let handle = File::open(dir.path())?;
    let space = disk_space(&handle)?;
    ensure!(
        rustix::fs::fstatfs(&handle)?.f_type == 0x0102_1994 // TMPFS_MAGIC from linux/magic.h
            && (1_048_576..=8_388_608).contains(&space.total),
        "set TMPDIR to a disposable 1–8 MiB tmpfs"
    );
    let out = dir.path().join("export");
    let error = publish(&out, |file| {
        io::copy(&mut io::repeat(0).take(space.total + 1), file)?;
        Ok(())
    })
    .unwrap_err();
    assert_eq!(
        error.downcast::<io::Error>().unwrap().kind(),
        io::ErrorKind::StorageFull
    );
    assert!(!out.try_exists()?);
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    write_output(&out, false)
}
