use anyhow::{Result, ensure};
use rustix::{fs::fstat, process::geteuid};
use std::fs::File;

pub(crate) fn check_access(file: &File, ancestor: bool) -> Result<()> {
    check_owner(file, ancestor, geteuid().as_raw())
}

pub(crate) fn check_owner(file: &File, ancestor: bool, trusted_uid: u32) -> Result<()> {
    let stat = fstat(file)?;
    ensure!(
        stat.st_uid == trusted_uid || (ancestor && stat.st_uid == 0),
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
        check_acl(file, trusted_uid)?;
    }
    Ok(())
}

#[cfg(target_vendor = "apple")]
fn check_acl(file: &File, trusted_uid: u32) -> Result<()> {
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
    // SAFETY: file keeps the fd open. The returned ACL is owned until acl_free below.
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
            // SAFETY: acl is live and entry is a writable out-pointer into that ACL.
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
            // SAFETY: both calls borrow the entry just returned by acl_get_entry
            // and write into local variables of the corresponding Darwin ABI types.
            let valid = unsafe {
                acl_get_tag_type(entry, &mut tag) == 0
                    && acl_get_permset_mask_np(entry, &mut mask) == 0
            };
            ensure!(valid, "could not verify profile ACL");
            match tag {
                2 => continue,                      // ACL_EXTENDED_DENY
                1 if mask & WRITE == 0 => continue, // ACL_EXTENDED_ALLOW
                1 => {
                    // SAFETY: the live allow entry yields an owned 16-byte principal UUID.
                    let qualifier = unsafe { acl_get_qualifier(entry) }.cast::<[u8; 16]>();
                    ensure!(!qualifier.is_null(), "missing profile ACL principal");
                    // SAFETY: copy the non-null UUID before releasing its allocation once.
                    let principal = unsafe {
                        let uuid = *qualifier;
                        acl_free(qualifier.cast());
                        uuid
                    };
                    let trusted = [trusted_uid, 0].into_iter().any(|uid| {
                        let mut uuid = [0; 16];
                        // SAFETY: uuid has exactly the 16 writable bytes required by uuid_t.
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
    // SAFETY: iteration is over and all references into the owned ACL are dead.
    unsafe { acl_free(acl) };
    result
}
