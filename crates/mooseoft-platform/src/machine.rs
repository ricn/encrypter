//! A machine-wide public policy store, independent of any employee's profile or environment.
//! The protected directory is the requirement marker. A missing record inside it is an error.
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

const LIMIT: usize = 1024 * 1024;
#[cfg(feature = "test-support")]
thread_local! {
    static FIXTURE: std::cell::RefCell<Option<PathBuf>> = const {std::cell::RefCell::new(None)};
}
#[cfg(feature = "test-support")]
pub fn test_location(root: &Path) -> impl Drop {
    struct Reset(Option<PathBuf>, std::marker::PhantomData<std::rc::Rc<()>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            FIXTURE.replace(self.0.take());
        }
    }
    Reset(
        FIXTURE.replace(Some(root.join("managed"))),
        std::marker::PhantomData,
    )
}

#[cfg(windows)]
fn system_path() -> Result<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr};
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath},
    };
    let mut raw = ptr::null_mut();
    // SAFETY: pass a valid known-folder identifier and output pointer. On success
    // the shell supplies a NUL-terminated UTF-16 allocation freed after copying.
    unsafe {
        let hr = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, ptr::null_mut(), &mut raw);
        ensure!(
            hr >= 0 && !raw.is_null(),
            "cannot locate machine program files"
        );
        let mut len = 0;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(raw, len));
        CoTaskMemFree(raw.cast());
        Ok(PathBuf::from(path).join("Mooseoft-Policy"))
    }
}
#[cfg(unix)]
fn system_path() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    return Ok("/private/etc/mooseoft".into());
    #[cfg(not(target_os = "macos"))]
    Ok("/etc/mooseoft".into())
}

fn check(file: &File, ancestor: bool, fixture: bool) -> Result<()> {
    #[cfg(unix)]
    {
        if fixture {
            super::state::check_access(file, ancestor)?;
        } else {
            // No current-user exception for root-owned machine files or their ACLs.
            super::state::check_owner(file, false, 0)?;
        }
    }
    #[cfg(windows)]
    super::directory::windows::check_access(file, ancestor, !fixture)?;
    Ok(())
}

fn open(path: &Path, dir: bool, write: bool, create: bool) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(write).create(create);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        let mut flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
        if dir {
            flags |= OFlags::DIRECTORY;
        }
        opts.mode(0o644).custom_flags(flags.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        opts.custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT | if dir { FILE_FLAG_BACKUP_SEMANTICS } else { 0 },
        );
    }
    opts.open(path)
}

/// Only regular, non-link kit files may reach the privileged deployment parser.
pub fn open_kit_file(path: &Path) -> Result<File> {
    let file = open(path, false, false, false)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "expected a regular public kit file");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "reparse point in public kit"
        );
    }
    Ok(file)
}

pub struct MachineStore {
    dir: PathBuf,
    fixture: bool,
    writable: bool,
    _lock: File,
}
impl MachineStore {
    pub fn read() -> Result<Option<Self>> {
        Self::access(false, false)
    }
    pub fn administer(install: bool) -> Result<Self> {
        Self::access(true, install)?.context("no managed installation")
    }
    fn access(write: bool, install: bool) -> Result<Option<Self>> {
        #[cfg(feature = "test-support")]
        let override_path = FIXTURE.with_borrow(Clone::clone);
        #[cfg(not(feature = "test-support"))]
        let override_path: Option<PathBuf> = None;
        let fixture = override_path.is_some();
        let dir = match override_path {
            Some(p) => p,
            None => {
                #[cfg(unix)]
                ensure!(
                    !write || rustix::process::geteuid().is_root(),
                    "IT administrator privileges required"
                );
                system_path()?
            }
        };
        // Walk from the machine anchor down. Only administrators may replace
        // an existing component, so later name-based opens remain anchored.
        if !fixture {
            let ancestors = dir.ancestors().skip(1).collect::<Vec<_>>();
            for (i, p) in ancestors.into_iter().enumerate().rev() {
                check(&open(p, true, false, false)?, i != 0, false)?;
            }
        }
        let directory = match open(&dir, true, false, false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && install => {
                fs::create_dir(&dir)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
                    super::sync_file(&File::open(
                        dir.parent().context("missing machine parent")?,
                    )?)?;
                }
                open(&dir, true, false, false)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            r => r?,
        };
        check(&directory, false, fixture)?;
        let lock = open(&dir.join("lock"), false, write, install)?;
        check(&lock, false, fixture)?;
        ensure!(lock.metadata()?.is_file(), "invalid machine lock");
        if write {
            lock.lock()?;
        } else {
            lock.lock_shared()?;
        }
        #[cfg(unix)]
        if install {
            use std::os::unix::fs::PermissionsExt;
            lock.set_permissions(fs::Permissions::from_mode(0o644))?;
        }
        Ok(Some(Self {
            dir,
            fixture,
            writable: write,
            _lock: lock,
        }))
    }
    pub fn state(&self) -> Result<Option<Vec<u8>>> {
        let file = match open(&self.dir.join("state"), false, false, false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            r => r?,
        };
        check(&file, false, self.fixture)?;
        ensure!(file.metadata()?.is_file(), "invalid machine policy file");
        Ok(Some(super::bounded_read(file, LIMIT)?))
    }
    pub fn replace(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            self.writable && bytes.len() <= LIMIT,
            "invalid machine state write"
        );
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))?;
        }
        check(tmp.as_file(), false, self.fixture)?;
        super::sync_file(tmp.as_file())?;
        tmp.persist(self.dir.join("state")).map_err(|e| e.error)?;
        #[cfg(unix)]
        super::sync_file(&File::open(&self.dir)?)?;
        Ok(())
    }
}
