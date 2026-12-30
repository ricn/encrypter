//! Pin the selected leaf without following links or waiting for a pipe writer.
use anyhow::{Context, Result, ensure};
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use std::{fs::File, path::Path};

pub fn open_guest_input(path: &Path) -> Result<File> {
    let name = path.file_name().context("choose one regular file")?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => ensure!(
                    matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(_, _)),
                    "choose a disk file outside the device namespace"
                ),
                Component::Normal(part) => ensure!(
                    !part.as_encoded_bytes().contains(&b':'),
                    "alternate data streams are unavailable"
                ),
                _ => {}
            }
        }
    }
    let dir = Dir::open_ambient_dir(super::parent(path), ambient_authority())?;
    let file = dir.open_with(name, &options)?.into_std();
    guest_input_length(&file)?;
    Ok(file)
}

pub fn guest_input_length(file: &File) -> Result<u64> {
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "choose one regular file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o111 == 0,
            "guest sharing excludes executable files"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK, GetFileType,
        };
        // SAFETY: the borrowed File keeps this handle valid for the call.
        let kind = unsafe { GetFileType(file.as_raw_handle()) };
        ensure!(
            kind == FILE_TYPE_DISK && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "choose a disk file without reparse points"
        );
    }
    Ok(meta.len())
}
