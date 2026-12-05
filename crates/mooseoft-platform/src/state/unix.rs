use anyhow::{Result, ensure};
use rustix::{fs::fstat, process::geteuid};
use std::fs::File;

pub(super) fn check_access(file: &File, ancestor: bool) -> Result<()> {
    let stat = fstat(file)?;
    ensure!(
        stat.st_uid == geteuid().as_raw() || (ancestor && stat.st_uid == 0),
        "untrusted owner in profile path"
    );
    ensure!(
        stat.st_mode & 0o022 == 0 || (ancestor && stat.st_mode & 0o1000 != 0),
        "another account can write to the profile path"
    );
    #[cfg(target_vendor = "apple")]
    {
        ensure!(
            rustix::fs::fstatfs(file)?.f_flags & libc::MNT_IGNORE_OWNERSHIP as u32 == 0,
            "profile filesystem ignores ownership"
        );
        check_acl(file)?;
    }
    Ok(())
}

#[cfg(target_vendor = "apple")]
fn check_acl(file: &File) -> Result<()> {
    use std::{
        ffi::{c_int, c_void},
        io,
        os::fd::AsRawFd,
        ptr,
    };
    unsafe extern "C" {
        fn acl_get_fd(fd: c_int) -> *mut c_void;
        fn acl_get_entry(acl: *mut c_void, index: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag: *mut c_int) -> c_int;
        fn acl_get_permset_mask_np(entry: *mut c_void, mask: *mut u64) -> c_int;
        fn acl_get_qualifier(entry: *mut c_void) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> c_int;
        fn mbr_uid_to_uuid(uid: libc::uid_t, uuid: *mut u8) -> c_int;
    }
    // Darwin sys/acl.h: write/append data, delete, delete-child, write attributes,
    // write extended attributes, write security, or change owner.
    const WRITE: u64 =
        (1 << 2) | (1 << 4) | (1 << 5) | (1 << 6) | (1 << 8) | (1 << 10) | (1 << 12) | (1 << 13);
    let acl = unsafe { acl_get_fd(file.as_raw_fd()) };
    if acl.is_null() {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e.into())
        };
    }
    let result = (|| {
        let mut entry = ptr::null_mut();
        let mut index = 0; // ACL_FIRST_ENTRY
        loop {
            if unsafe { acl_get_entry(acl, index, &mut entry) } != 0 {
                let e = io::Error::last_os_error();
                // Darwin returns EINVAL at the end of the entry list.
                return if e.raw_os_error() == Some(libc::EINVAL) {
                    Ok(())
                } else {
                    Err(e.into())
                };
            }
            index = -1; // ACL_NEXT_ENTRY
            let mut tag = 0;
            let mut mask = 0;
            ensure!(
                unsafe { acl_get_tag_type(entry, &mut tag) } == 0
                    && unsafe { acl_get_permset_mask_np(entry, &mut mask) } == 0,
                "could not verify profile ACL"
            );
            match tag {
                2 => continue,                      // ACL_EXTENDED_DENY
                1 if mask & WRITE == 0 => continue, // ACL_EXTENDED_ALLOW
                1 => {
                    // Darwin returns an allocated 16-byte principal UUID for an allow ACE.
                    let qualifier = unsafe { acl_get_qualifier(entry) }.cast::<[u8; 16]>();
                    ensure!(!qualifier.is_null(), "missing profile ACL principal");
                    let principal = unsafe { *qualifier };
                    unsafe { acl_free(qualifier.cast()) };
                    let trusted = [geteuid().as_raw(), 0].into_iter().any(|uid| {
                        let mut uuid = [0; 16];
                        unsafe { mbr_uid_to_uuid(uid, uuid.as_mut_ptr()) == 0 && uuid == principal }
                    });
                    ensure!(
                        trusted,
                        "profile ACL grants write access to another account"
                    );
                }
                _ => anyhow::bail!("unsupported profile ACL entry"),
            }
        }
    })();
    unsafe { acl_free(acl) };
    result
}
