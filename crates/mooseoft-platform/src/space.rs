//! Space available to the current user on the filesystem of an open handle.
use std::{fs::File, io};

#[derive(Clone, Copy)]
pub struct DiskSpace {
    pub available: u64,
    pub total: u64,
    pub allocation_unit: u64,
}
impl DiskSpace {
    fn from_blocks(available: u64, total: u64, block: u64) -> Self {
        Self {
            available: available.saturating_mul(block),
            total: total.saturating_mul(block),
            allocation_unit: block.max(1),
        }
    }
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
pub fn disk_space(file: &File) -> io::Result<DiskSpace> {
    let stat = rustix::fs::fstatvfs(file)?;
    Ok(DiskSpace::from_blocks(
        stat.f_bavail,
        stat.f_blocks,
        if stat.f_frsize == 0 {
            stat.f_bsize
        } else {
            stat.f_frsize
        },
    ))
}

#[cfg(windows)]
pub fn disk_space(file: &File) -> io::Result<DiskSpace> {
    use std::{mem::size_of_val, os::windows::io::AsRawHandle};
    use windows_sys::{
        Wdk::{
            Storage::FileSystem::{FileFsFullSizeInformation, NtQueryVolumeInformationFile},
            System::SystemServices::FILE_FS_FULL_SIZE_INFORMATION,
        },
        Win32::{Foundation::RtlNtStatusToDosError, System::IO::IO_STATUS_BLOCK},
    };
    let mut info = FILE_FS_FULL_SIZE_INFORMATION::default();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: the staging handle stays open for this synchronous query. The output
    // and its byte count match FileFsFullSizeInformation.
    let status = unsafe {
        NtQueryVolumeInformationFile(
            file.as_raw_handle(),
            &mut status_block,
            (&mut info as *mut FILE_FS_FULL_SIZE_INFORMATION).cast(),
            size_of_val(&info) as u32,
            FileFsFullSizeInformation,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(
            // SAFETY: the conversion takes only the scalar NTSTATUS.
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    let block = u64::from(info.SectorsPerAllocationUnit) * u64::from(info.BytesPerSector);
    Ok(DiskSpace::from_blocks(
        info.CallerAvailableAllocationUnits.max(0) as u64,
        info.TotalAllocationUnits.max(0) as u64,
        block,
    ))
}

#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android"
)))]
pub fn disk_space(_: &File) -> io::Result<DiskSpace> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "disk space queries are unavailable",
    ))
}

pub fn directory_volume(path: &std::path::Path) -> io::Result<(File, u64)> {
    use cap_fs_ext::MetadataExt;
    let dir = cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority())?;
    let device = dir.dir_metadata()?.dev();
    Ok((dir.into_std_file(), device))
}
