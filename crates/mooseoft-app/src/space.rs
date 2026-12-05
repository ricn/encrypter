//! Working space for private staging and atomic publication of file operations.
use anyhow::{Context, Result};
use mooseoft_platform::{DiskSpace, directory_volume, disk_space};
use std::{
    borrow::BorrowMut,
    fs::File,
    io::{self, Write},
    path::Path,
};

#[derive(Clone, Copy)]
pub(crate) enum Location {
    Temporary,
    Destination,
    Shared,
}

impl Location {
    fn label(self) -> &'static str {
        match self {
            Self::Temporary => "temporary drive",
            Self::Destination => "destination drive",
            Self::Shared => "drive holding both the temporary and destination copies",
        }
    }

    pub(crate) fn budget(self, space: DiskSpace, needed: u64) -> io::Result<u64> {
        // Leave room for filesystem metadata and other users of the volume.
        let reserve = (space.total / 100).min(64 << 20);
        let usable = space.available.saturating_sub(reserve);
        if needed > usable {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                format!(
                    "Not enough space on the {}. This step needs {} MiB and {} MiB are available to Mooseoft.",
                    self.label(),
                    needed.div_ceil(1 << 20),
                    usable >> 20,
                ),
            ));
        }
        Ok(usable)
    }

    pub(crate) fn check(self, file: &File, needed: u64) -> io::Result<u64> {
        self.budget(
            disk_space(file).map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("Could not check free space on the {}: {e}", self.label()),
                )
            })?,
            needed,
        )
    }
}

/// Plan the working copies on the drives selected for a file operation.
#[derive(Clone, Copy)]
pub enum FileOperation {
    Protect,
    Decrypt,
    EncryptAge,
}

impl FileOperation {
    pub fn check_space(self, input_bytes: u64, destination: Option<&Path>) -> Result<()> {
        let bytes = match self {
            Self::Protect => mooseoft_file::signed_content_size(input_bytes),
            // Encrypted input length is an estimate until the contents have been verified.
            Self::Decrypt | Self::EncryptAge => input_bytes,
        };
        let stage = if matches!(self, Self::EncryptAge) {
            0
        } else {
            bytes
        };
        check_file_space(stage, destination.map(|p| (p, bytes)))
    }
}

/// Check the peak additional space before starting work with a known input size.
/// Callers pass only the new allocation when a checked copy is already staged.
fn check_file_space(temporary: u64, output: Option<(&Path, u64)>) -> Result<()> {
    let stage = (temporary > 0)
        .then(|| directory_volume(&std::env::temp_dir()))
        .transpose()
        .context("check the temporary folder")?;
    if let Some((path, bytes)) = output {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let (destination, volume) = directory_volume(parent)
            .with_context(|| format!("check the destination folder {}", parent.display()))?;
        if let Some((ref temp, temp_volume)) = stage
            && temp_volume == volume
        {
            let needed = temporary
                .checked_add(bytes)
                .context("working size exceeds the filesystem size range")?;
            Location::Shared.check(temp, needed)?;
            // The destination may be subject to a tighter directory quota.
            Location::Destination.check(&destination, bytes)?;
            return Ok(());
        }
        Location::Destination.check(&destination, bytes)?;
    }
    if let Some((temp, _)) = stage {
        Location::Temporary.check(&temp, temporary)?;
    }
    Ok(())
}

/// Poll the actual open file as it grows, including for pipes with no length hint.
/// Cache at most 4 MiB of write allowance between filesystem queries.
pub(crate) struct DiskWriter<F> {
    file: F,
    location: Location,
    until_check: u64,
}
impl<F> DiskWriter<F> {
    pub(crate) fn new(file: F, location: Location) -> Self {
        Self {
            file,
            location,
            until_check: 0,
        }
    }
    pub(crate) fn into_inner(self) -> F {
        self.file
    }
}
impl<F: BorrowMut<File>> Write for DiskWriter<F> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let size = data.len() as u64;
        if size > self.until_check {
            self.until_check = self.location.check(self.file.borrow(), size)?.min(4 << 20);
        }
        let count = self.file.borrow_mut().write(data)?;
        self.until_check = self.until_check.saturating_sub(count as u64);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.borrow_mut().flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_on_the_same_volume_share_the_available_space() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (file, _) = directory_volume(dir.path())?;
        let room = Location::Temporary.check(&file, 0)?;
        let bytes = room / 2 + room / 4;
        let output = dir.path().join("new-file");
        check_file_space(bytes, None)?;
        check_file_space(0, Some((&output, bytes)))?;
        let error = check_file_space(bytes, Some((&output, bytes))).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::StorageFull
        );
        assert!(error.to_string().contains("both"));
        assert!(!output.exists());
        Ok(())
    }

    #[test]
    fn budget_depends_on_available_space_and_volume_size() {
        let space = DiskSpace {
            total: 10 << 30,
            available: 3 << 30,
            allocation_unit: 4096,
        };
        assert!(Location::Temporary.budget(space, 2 << 30).is_ok());
        assert_eq!(
            Location::Temporary
                .budget(space, 3 << 30)
                .unwrap_err()
                .kind(),
            io::ErrorKind::StorageFull
        );
        let small = DiskSpace {
            total: 10000,
            available: 500,
            allocation_unit: 1,
        };
        assert_eq!(Location::Destination.budget(small, 400).unwrap(), 400);
        assert!(Location::Destination.budget(small, 401).is_err());
    }
}
