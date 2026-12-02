use anyhow::{Context, Result, ensure};
use cap_std::{ambient_authority, fs::Dir};
use remove_dir_all::RemoveDir;
use std::{
    ffi::OsStr,
    fs::File,
    io,
    mem::{offset_of, size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_CREATE, FILE_DIRECTORY_FILE, FILE_DISPOSITION_INFORMATION,
            FILE_NON_DIRECTORY_FILE, FILE_RENAME_INFORMATION, FILE_SYNCHRONOUS_IO_NONALERT,
            FileDispositionInformation, FileRenameInformation, NtCreateFile, NtSetInformationFile,
        },
    },
    Win32::{
        Foundation::{
            HANDLE, NTSTATUS, OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, RtlNtStatusToDosError,
            UNICODE_STRING,
        },
        Security::{
            ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, AddAccessAllowedAceEx, CONTAINER_INHERIT_ACE,
            GetTokenInformation, InitializeAcl, InitializeSecurityDescriptor, OBJECT_INHERIT_ACE,
            SE_DACL_PROTECTED, SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE,
            SetSecurityDescriptorControl, SetSecurityDescriptorDacl, SetSecurityDescriptorOwner,
            TokenUser,
        },
        Storage::FileSystem::{
            FILE_ALL_ACCESS, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
            GetVolumeInformationByHandleW,
        },
        System::{
            IO::IO_STATUS_BLOCK,
            SystemServices::{FILE_PERSISTENT_ACLS, SE_TOKEN_USER, SECURITY_DESCRIPTOR_REVISION},
        },
    },
};

fn win32(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn nt_result(status: NTSTATUS) -> io::Result<()> {
    if status < 0 {
        Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ))
    } else {
        Ok(())
    }
}

fn effective_user(user: &mut SE_TOKEN_USER) -> io::Result<()> {
    let mut returned = 0;
    // GetCurrentThreadEffectiveToken() is a Windows SDK pseudo-handle macro.
    unsafe {
        win32(GetTokenInformation(
            -6isize as HANDLE,
            TokenUser,
            ptr::from_mut(user).cast(),
            size_of_val(user) as u32,
            &mut returned,
        ))
    }
}

fn create_private(parent: &Dir, name: &str, kind: u32) -> Result<Stage> {
    let mut flags = 0;
    unsafe {
        win32(GetVolumeInformationByHandleW(
            parent.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut flags,
            ptr::null_mut(),
            0,
        ))?;
    }
    ensure!(
        flags & FILE_PERSISTENT_ACLS != 0,
        "choose a filesystem that supports private Windows permissions"
    );

    let mut user = SE_TOKEN_USER::default();
    effective_user(&mut user)?;
    const ACL_BYTES: usize =
        size_of::<ACL>() + size_of::<ACCESS_ALLOWED_ACE>() + SECURITY_MAX_SID_SIZE as usize;
    let mut acl_storage = [0u32; ACL_BYTES.div_ceil(4)];
    let acl = acl_storage.as_mut_ptr().cast::<ACL>();
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let sd = ptr::from_mut(&mut descriptor).cast();
    // SE_TOKEN_USER includes aligned storage for the SID. All buffers referenced by
    // this absolute security descriptor remain live through NtCreateFile.
    unsafe {
        let sid = user.Anonymous1.User.Sid;
        win32(InitializeAcl(
            acl,
            size_of_val(&acl_storage) as u32,
            ACL_REVISION,
        ))?;
        win32(AddAccessAllowedAceEx(
            acl,
            ACL_REVISION,
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE,
            FILE_ALL_ACCESS,
            sid,
        ))?;
        win32(InitializeSecurityDescriptor(
            sd,
            SECURITY_DESCRIPTOR_REVISION,
        ))?;
        win32(SetSecurityDescriptorOwner(sd, sid, 0))?;
        win32(SetSecurityDescriptorDacl(sd, 1, acl, 0))?;
        win32(SetSecurityDescriptorControl(
            sd,
            SE_DACL_PROTECTED,
            SE_DACL_PROTECTED,
        ))?;
    }

    let mut wide: Vec<u16> = name.encode_utf16().collect();
    let length = u16::try_from(size_of_val(wide.as_slice()))?;
    let filename = UNICODE_STRING {
        Buffer: wide.as_mut_ptr(),
        Length: length,
        MaximumLength: length,
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &filename,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        SecurityDescriptor: &descriptor,
        ..Default::default()
    };
    let mut handle = ptr::null_mut();
    // Create and open in a single operation. Denying delete sharing pins the entry
    // even if another account has delete-child rights on the destination parent.
    unsafe {
        nt_result(NtCreateFile(
            &mut handle,
            FILE_ALL_ACCESS,
            &attributes,
            &mut IO_STATUS_BLOCK::default(),
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_CREATE,
            kind | FILE_SYNCHRONOUS_IO_NONALERT,
            ptr::null(),
            0,
        ))?;
        Ok(Stage {
            file: File::from_raw_handle(handle),
            directory: kind == FILE_DIRECTORY_FILE,
            published: false,
        })
    }
}

struct Stage {
    file: File,
    directory: bool,
    published: bool,
}

fn rename_handle(handle: HANDLE, parent: &Dir, name: &OsStr) -> Result<()> {
    let wide: Vec<u16> = name.encode_wide().collect();
    ensure!(
        !wide.contains(&0) && !wide.contains(&u16::from(b':')),
        "invalid destination name"
    );
    let bytes = size_of_val(wide.as_slice());
    let length = u32::try_from(size_of::<FILE_RENAME_INFORMATION>() + bytes)?;
    // FILE_RENAME_INFORMATION ends in a variable-length array. The word buffer
    // provides pointer alignment, and zero initialization leaves ReplaceIfExists false.
    let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    let raw = buffer.as_mut_ptr().cast::<u8>();
    unsafe {
        let info = raw.cast::<FILE_RENAME_INFORMATION>();
        (*info).RootDirectory = parent.as_raw_handle();
        (*info).FileNameLength = bytes as u32;
        ptr::copy_nonoverlapping(
            wide.as_ptr(),
            raw.add(offset_of!(FILE_RENAME_INFORMATION, FileName))
                .cast(),
            wide.len(),
        );
        nt_result(NtSetInformationFile(
            handle,
            &mut IO_STATUS_BLOCK::default(),
            raw.cast(),
            length,
            FileRenameInformation,
        ))?;
    }

    Ok(())
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        // Keep the root pinned while removing its private children, then mark the
        // root handle itself for deletion. Never close and delete by its old name.
        if self.directory
            && let Ok(mut dir) = self.file.try_clone()
        {
            let _ = dir.remove_dir_contents(None);
        }
        delete_handle(self.file.as_raw_handle());
    }
}

fn delete_handle(handle: HANDLE) {
    let delete = FILE_DISPOSITION_INFORMATION { DeleteFile: true };
    unsafe {
        NtSetInformationFile(
            handle,
            &mut IO_STATUS_BLOCK::default(),
            ptr::from_ref(&delete).cast(),
            size_of_val(&delete) as u32,
            FileDispositionInformation,
        );
    }
}

pub(super) fn publish_file<T>(
    path: &Path,
    name: &OsStr,
    temp_name: &str,
    write: impl FnOnce(&mut File) -> Result<T>,
) -> Result<T> {
    let destination = Dir::open_ambient_dir(path, ambient_authority())?;
    let mut stage = create_private(&destination, temp_name, FILE_NON_DIRECTORY_FILE)?;
    let value = write(&mut stage.file)?;
    stage.file.sync_all()?;
    rename_handle(stage.file.as_raw_handle(), &destination, name)?;
    stage.published = true;
    Ok(value)
}

pub(super) fn publish(
    path: &Path,
    name: &OsStr,
    temp_name: &str,
    write: impl FnOnce(&Dir) -> Result<()>,
) -> Result<()> {
    let destination = Dir::open_ambient_dir(path, ambient_authority())?;
    let mut stage = create_private(&destination, temp_name, FILE_DIRECTORY_FILE)
        .context("create private staging folder")?;
    write(&Dir::from_std_file(stage.file.try_clone()?))?;
    rename_handle(stage.file.as_raw_handle(), &destination, name)
        .context("publish completed folder")?;
    stage.published = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorControl,
            OWNER_SECURITY_INFORMATION,
        },
        System::SystemServices::ACCESS_ALLOWED_ACE_TYPE,
    };

    fn check_acl(handle: HANDLE, root: bool, inheritable: bool) -> Result<()> {
        let mut user = SE_TOKEN_USER::default();
        effective_user(&mut user)?;
        let mut owner = ptr::null_mut();
        let mut acl = ptr::null_mut();
        let mut sd = ptr::null_mut();
        // GetSecurityInfo returns pointers into one LocalAlloc-owned descriptor.
        unsafe {
            let code = GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut acl,
                ptr::null_mut(),
                &mut sd,
            );
            if code != 0 {
                return Err(io::Error::from_raw_os_error(code as i32).into());
            }
            let valid = (|| -> Result<bool> {
                if acl.is_null() || (*acl).AceCount != 1 {
                    return Ok(false);
                }
                let mut control = 0;
                let mut revision = 0;
                win32(GetSecurityDescriptorControl(
                    sd,
                    &mut control,
                    &mut revision,
                ))?;
                let mut ace = ptr::null_mut();
                win32(GetAce(acl, 0, &mut ace))?;
                let allow = ace.cast::<ACCESS_ALLOWED_ACE>();
                let inherit = (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE) as u8;
                let sid = user.Anonymous1.User.Sid;
                Ok((*allow).Header.AceType as u32 == ACCESS_ALLOWED_ACE_TYPE
                    && (*allow).Mask == FILE_ALL_ACCESS
                    && EqualSid(sid, ptr::addr_of_mut!((*allow).SidStart).cast()) != 0
                    && (!root
                        || (EqualSid(owner, sid) != 0
                            && control & SE_DACL_PROTECTED != 0
                            && (!inheritable || (*allow).Header.AceFlags & inherit == inherit))))
            })();
            LocalFree(sd);
            ensure!(valid?, "expected only the owner's full-control ACE");
        }
        Ok(())
    }

    #[test]
    fn regular_file_is_owner_only_and_pinned_through_publication() -> Result<()> {
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("export");
        crate::publish(&out, |file| {
            check_acl(file.as_raw_handle(), true, false)?;
            let stage = std::fs::read_dir(dir.path())?.next().unwrap()?.path();
            assert!(std::fs::rename(stage, dir.path().join("moved")).is_err());
            Ok(file.write_all(b"verified")?)
        })?;
        assert_eq!(std::fs::read(&out)?, b"verified");
        check_acl(File::open(out)?.as_raw_handle(), true, false)
    }

    #[test]
    fn staging_acl_is_private_before_writing_and_inherited_by_members() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("export");
        crate::publish_directory(&out, |tree| {
            check_acl(tree.as_raw_handle(), true, true)?;
            let stage = std::fs::read_dir(dir.path())?.next().unwrap()?.path();
            assert!(std::fs::rename(stage, dir.path().join("moved")).is_err());
            tree.create_dir("nested")?;
            let nested = tree.open_dir("nested")?;
            check_acl(nested.as_raw_handle(), false, false)?;
            nested.write("member", b"private")?;
            check_acl(nested.open("member")?.as_raw_handle(), false, false)
        })?;
        assert_eq!(std::fs::read(out.join("nested/member"))?, b"private");
        Ok(())
    }
}
