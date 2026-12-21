//! Open trust state relative to verified directories. Check handles, not path metadata.
use crate::parent;
use anyhow::{Context, Result, ensure};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use io_lifetimes::AsFilelike;
use std::{
    fs::File,
    io,
    path::{Component, Path},
};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
use crate::directory::windows::check_state_access as check_access;
#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
pub(super) use unix::{check_access, check_owner};

pub fn open_home(path: &Path, create: bool) -> Result<Dir> {
    let path = std::path::absolute(path)?;
    // Darwin installs these root-owned aliases on the read-only system volume.
    #[cfg(target_vendor = "apple")]
    let path = ["var", "tmp", "etc"]
        .iter()
        .find_map(|name| {
            let alias = Path::new("/").join(name);
            path.strip_prefix(&alias)
                .ok()
                .map(|tail| Path::new("/private").join(name).join(tail))
        })
        .unwrap_or(path);

    let mut components = path.components();
    let mut root = std::path::PathBuf::new();
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = components.next() {
        root.push(prefix.as_os_str());
    }
    ensure!(
        components.next() == Some(Component::RootDir),
        "expected an absolute profile directory"
    );
    root.push(std::path::MAIN_SEPARATOR_STR);
    let mut dir = Dir::open_ambient_dir(root, ambient_authority())?;
    let has_parents = components.clone().any(|c| c == Component::ParentDir);
    let mut ancestors = Vec::new();
    for component in components {
        check_access(&dir.as_filelike_view::<File>(), true)?;
        let name = match component {
            Component::Normal(name) => name,
            Component::ParentDir => {
                if let Some(parent) = ancestors.pop() {
                    dir = parent;
                }
                continue;
            }
            _ => anyhow::bail!("invalid component in profile path"),
        };
        let next = match dir.open_dir_nofollow(name) {
            Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                #[cfg(unix)]
                let created = {
                    use cap_std::fs::{DirBuilder, DirBuilderExt};
                    dir.create_dir_with(name, DirBuilder::new().mode(0o700))
                };
                #[cfg(windows)]
                let created = crate::directory::windows::create_state_dir(&dir, name);
                match created {
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                    result => result?,
                }
                // A new home must survive alongside the enrollment intent written inside it.
                sync_directory(&dir)?;
                dir.open_dir_nofollow(name)?
            }
            result => result?,
        };
        if has_parents {
            ancestors.push(dir);
        }
        dir = next;
    }
    check_access(&dir.as_filelike_view::<File>(), false)
        .with_context(|| format!("profile directory must be protected: {}", path.display()))?;
    Ok(dir)
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    options
}

fn checked_file(dir: &Dir, name: &std::ffi::OsStr, options: &OpenOptions) -> Result<File> {
    let file = dir
        .open_with(name, options)
        .with_context(|| format!("open state file {name:?}"))?
        .into_std();
    ensure!(file.metadata()?.is_file(), "expected a regular state file");
    check_access(&file, false)?;
    Ok(file)
}

fn io_kind(e: &anyhow::Error) -> Option<io::ErrorKind> {
    e.downcast_ref::<io::Error>().map(io::Error::kind)
}

pub fn lock_home(home: &Path) -> Result<File> {
    let dir = open_home(home, true)?;
    let name = "state.lock".as_ref();
    let open = || checked_file(&dir, name, options().write(true));
    let file = match open() {
        Err(e) if io_kind(&e) == Some(io::ErrorKind::NotFound) => {
            match checked_file(&dir, name, options().write(true).create_new(true)) {
                Err(e)
                    if matches!(
                        io_kind(&e),
                        Some(io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound)
                    ) =>
                {
                    open()?
                }
                result => result?,
            }
        }
        result => result?,
    };
    file.lock().context("lock profile state")?;
    Ok(file)
}

pub fn open_state(path: &Path) -> Result<File> {
    checked_file(
        &open_home(parent(path), false)?,
        path.file_name().context("missing state filename")?,
        &options(),
    )
}

pub fn remove_state(path: &Path) -> Result<()> {
    let dir = open_home(parent(path), false)?;
    dir.remove_file(path.file_name().context("missing state filename")?)?;
    sync_directory(&dir)
}

pub(super) fn sync_directory(dir: &Dir) -> Result<()> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, openat};
        // cap-std may use O_PATH on Linux. fsync needs a readable descriptor.
        crate::sync_file(&File::from(openat(
            dir,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?))?;
    }
    #[cfg(windows)]
    let _ = dir;
    Ok(())
}

pub fn replace_state(path: &Path, bytes: &[u8]) -> Result<()> {
    write_state(path, bytes, true)
}

pub fn create_state(path: &Path, bytes: &[u8]) -> Result<()> {
    write_state(path, bytes, false)
}

fn write_state(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let dir = open_home(parent(path), false)?;
    let name = path.file_name().context("missing state filename")?;
    let temp = crate::directory::stage_name()?;
    #[cfg(windows)]
    crate::directory::windows::write_state(&dir, name, &temp, bytes, replace)?;
    #[cfg(unix)]
    {
        let mut file = checked_file(&dir, temp.as_ref(), options().write(true).create_new(true))?;
        let result = (|| -> Result<()> {
            file.write_all(bytes)?;
            crate::sync_file(&file)?;
            if replace {
                dir.rename(&temp, &dir, name)?;
            } else {
                use rustix::fs::{RenameFlags, renameat_with};
                renameat_with(&dir, &temp, &dir, name, RenameFlags::NOREPLACE)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = dir.remove_file(&temp);
        }
        result?;
    }
    sync_directory(&dir).context(
        "State published, but syncing its directory failed. Reopen the profile before retrying.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::fs;

    #[test]
    fn state_access_checks_the_home_and_uses_its_open_handle() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("home");
        let dir = open_home(&path, true)?;
        create_state(&path.join("sample"), b"original")?;
        assert_eq!(
            open_home(&path.join("../home"), false)?.read("sample")?,
            b"original"
        );
        assert!(create_state(&path.join("sample"), b"second").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            fs::rename(&path, temp.path().join("moved"))?;
            fs::create_dir(&path)?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o777))?;
            assert!(open_home(&path, false).is_err());
            assert!(lock_home(&path.join("nested")).is_err());
            assert!(!path.join("nested").exists());
            assert_eq!(dir.read("sample")?, b"original");
            symlink(temp.path().join("moved"), temp.path().join("alias"))?;
            assert!(open_home(&temp.path().join("alias"), false).is_err());
            let moved = temp.path().join("moved");
            symlink(moved.join("sample"), moved.join("link"))?;
            assert!(open_state(&moved.join("link")).is_err());
        }
        #[cfg(windows)]
        {
            use std::process::Command;
            assert_eq!(dir.read("sample")?, b"original");
            drop(dir);
            let junction = temp.path().join("junction");
            ensure!(
                Command::new("cmd")
                    .args(["/d", "/c", "mklink", "/j"])
                    .arg(&junction)
                    .arg(&path)
                    .status()?
                    .success(),
                "create test junction"
            );
            assert!(open_home(&junction, false).is_err());
            std::fs::remove_dir(&junction)?;
            ensure!(
                Command::new("icacls")
                    .arg(&path)
                    .args(["/grant", "*S-1-1-0:(OI)(CI)M"])
                    .status()?
                    .success(),
                "set test ACL"
            );
            assert!(open_home(&path, false).is_err());
            assert!(open_state(&path.join("sample")).is_err());
        }
        Ok(())
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn trust_state_checks_extended_write_permissions() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("private");
        open_home(&path, true)?;
        let owner = std::process::Command::new("id").arg("-un").output()?;
        ensure!(owner.status.success(), "get test ACL owner");
        let grant = format!(
            "user:{} allow add_file",
            std::str::from_utf8(&owner.stdout)?.trim()
        );
        ensure!(
            std::process::Command::new("chmod")
                .args(["+a", &grant])
                .arg(&path)
                .status()?
                .success(),
            "set owner-only test ACL"
        );
        open_home(&path, false)?;
        ensure!(
            std::process::Command::new("chmod")
                .args(["+a", "everyone allow delete_child"])
                .arg(&path)
                .status()?
                .success(),
            "set test ACL"
        );
        assert!(open_home(&path, false).is_err());
        Ok(())
    }
}
