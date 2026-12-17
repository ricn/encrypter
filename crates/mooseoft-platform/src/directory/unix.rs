use anyhow::{Context, Result, ensure};
use cap_std::fs::Dir;
use rustix::{
    fs::{Mode, OFlags, RenameFlags, fstat, mkdirat, openat, renameat_with},
    process::geteuid,
};
use std::{ffi::OsStr, fs::File, path::Path};

fn protected_parent(dir: &Dir) -> Result<bool> {
    let stat = fstat(dir)?;
    let trusted_owner = stat.st_uid == geteuid().as_raw() || stat.st_uid == 0;
    let protected_entries = stat.st_mode & 0o022 == 0 || stat.st_mode & 0o1000 != 0;
    let protected = trusted_owner && protected_entries;
    #[cfg(target_vendor = "apple")]
    let protected = protected
        && rustix::fs::fstatfs(dir)?.f_flags & libc::MNT_IGNORE_OWNERSHIP as u32 == 0
        && no_extended_acl(dir)?;
    Ok(protected)
}

// Darwin ACLs can grant delete-child rights or inheritable access beyond the mode bits.
// When an ACL is present, stage in a different protected directory on the same volume.
#[cfg(target_vendor = "apple")]
fn no_extended_acl(dir: &Dir) -> Result<bool> {
    use std::{
        ffi::{c_int, c_void},
        io,
        os::fd::AsRawFd,
    };
    unsafe extern "C" {
        fn acl_get_fd(fd: c_int) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> c_int;
    }
    // SAFETY: dir keeps the fd open. Success transfers ownership of one ACL.
    let acl = unsafe { acl_get_fd(dir.as_raw_fd()) };
    if acl.is_null() {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound {
            return Ok(true);
        }
        return Err(error.into());
    }
    // SAFETY: acl is the non-null allocation returned above.
    unsafe { acl_free(acl) };
    Ok(false)
}

fn stage_parent(destination: &Dir) -> Result<Dir> {
    if matches!(protected_parent(destination), Ok(true)) {
        return Ok(destination.try_clone()?);
    }
    let temp = Dir::from_std_file(File::open(std::env::temp_dir())?);
    ensure!(
        protected_parent(&temp)? && fstat(destination)?.st_dev == fstat(&temp)?.st_dev,
        "choose a private output location or a protected temporary directory on the same filesystem"
    );
    Ok(temp)
}

struct Stage<'a> {
    parent: &'a Dir,
    name: &'a str,
    directory: bool,
    published: bool,
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !self.published {
            if self.directory {
                let _ = self.parent.remove_dir_all(self.name);
            } else {
                let _ = self.parent.remove_file(self.name);
            }
        }
    }
}

pub(super) fn publish_file<T>(
    path: &Path,
    name: &OsStr,
    temp_name: &str,
    write: impl FnOnce(&mut File) -> Result<T>,
) -> Result<T> {
    let destination = Dir::from_std_file(File::open(path)?);
    let parent = stage_parent(&destination)?;
    let fd = openat(
        &parent,
        temp_name,
        OFlags::CREATE | OFlags::EXCL | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?;
    let mut file = File::from(fd);
    let mut stage = Stage {
        parent: &parent,
        name: temp_name,
        directory: false,
        published: false,
    };
    let stat = fstat(&file)?;
    ensure!(
        stat.st_uid == geteuid().as_raw() && stat.st_mode & 0o077 == 0,
        "filesystem cannot create a private staging file"
    );
    let value = write(&mut file)?;
    crate::sync_file(&file)?;
    renameat_with(
        &parent,
        temp_name,
        &destination,
        name,
        RenameFlags::NOREPLACE,
    )
    .context("publish completed file")?;
    stage.published = true;
    crate::sync_file(&destination.into_std_file())
        .context("Output published, but syncing its directory failed. Check the destination before retrying.")?;
    Ok(value)
}

pub(super) fn publish(
    path: &Path,
    name: &OsStr,
    temp_name: &str,
    write: impl FnOnce(&Dir) -> Result<()>,
) -> Result<()> {
    // All subsequent lookup, cleanup and rename operations use these same directory handles.
    let destination = Dir::from_std_file(File::open(path)?);
    let parent = stage_parent(&destination)?;
    mkdirat(&parent, temp_name, Mode::RWXU)?;
    let mut stage = Stage {
        parent: &parent,
        name: temp_name,
        directory: true,
        published: false,
    };
    let fd = openat(
        &parent,
        temp_name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let tree = Dir::from_std_file(File::from(fd));
    let stat = fstat(&tree)?;
    ensure!(
        stat.st_uid == geteuid().as_raw() && stat.st_mode & 0o077 == 0,
        "filesystem cannot create a private staging directory"
    );
    write(&tree)?;
    renameat_with(
        &parent,
        temp_name,
        &destination,
        name,
        RenameFlags::NOREPLACE,
    )
    .context("publish completed folder")?;
    stage.published = true;
    crate::sync_file(&destination.into_std_file())
        .context("Output published, but syncing its directory failed. Check the destination before retrying.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn shared_file_export_pins_parent_and_publishes_only_complete_private_file() -> Result<()> {
        use std::io::Write;
        let sandbox = tempfile::tempdir()?;
        let share = sandbox.path().join("share");
        let moved = sandbox.path().join("moved");
        fs::create_dir(&share)?;
        fs::set_permissions(&share, fs::Permissions::from_mode(0o777))?;
        crate::publish(&share.join("report"), |file| {
            assert_eq!(fs::read_dir(&share)?.count(), 0);
            assert_eq!(fstat(&*file)?.st_mode & 0o077, 0);
            fs::rename(&share, &moved)?;
            fs::create_dir(&share)?;
            Ok(file.write_all(b"verified")?)
        })?;
        assert_eq!(fs::read(moved.join("report"))?, b"verified");
        assert_eq!(fs::read_dir(&share)?.count(), 0);
        Ok(())
    }

    #[test]
    fn shared_destination_only_receives_the_completed_tree() -> Result<()> {
        let parent = tempfile::tempdir()?;
        fs::set_permissions(parent.path(), fs::Permissions::from_mode(0o777))?;
        let destination = parent.path().join("complete");
        crate::publish_directory(&destination, |tree| {
            assert_eq!(fs::read_dir(parent.path())?.count(), 0);
            assert_eq!(fstat(tree)?.st_mode & 0o777, 0o700);
            tree.write("member", b"verified")?;
            Ok(())
        })?;
        assert_eq!(fs::read(destination.join("member"))?, b"verified");
        assert_eq!(fs::read_dir(parent.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn export_uses_the_selected_parent_handle_through_commit() -> Result<()> {
        let sandbox = tempfile::tempdir()?;
        let original = sandbox.path().join("parent");
        let renamed = sandbox.path().join("renamed");
        fs::create_dir(&original)?;
        crate::publish_directory(&original.join("export"), |tree| {
            fs::rename(&original, &renamed)?;
            fs::create_dir(&original)?;
            tree.write("member", b"verified")?;
            Ok(())
        })?;
        assert_eq!(fs::read(renamed.join("export/member"))?, b"verified");
        assert_eq!(fs::read_dir(original)?.count(), 0);
        Ok(())
    }
}
