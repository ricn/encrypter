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
    if !trusted_owner || !protected_entries {
        return Ok(false);
    }
    #[cfg(target_vendor = "apple")]
    {
        if rustix::fs::fstatfs(dir)?.f_flags & libc::MNT_IGNORE_OWNERSHIP as u32 != 0 {
            return Ok(false);
        }
        no_extended_acl(dir)
    }
    #[cfg(not(target_vendor = "apple"))]
    Ok(true)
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
    // acl_get_fd returns an owned ACL or ENOENT when FILESEC_ACL is absent.
    let acl = unsafe { acl_get_fd(dir.as_raw_fd()) };
    if acl.is_null() {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound {
            return Ok(true);
        }
        return Err(error.into());
    }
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
    published: bool,
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !self.published {
            let _ = self.parent.remove_dir_all(self.name);
        }
    }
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
    destination.into_std_file().sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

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
