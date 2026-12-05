use anyhow::{Context, Result};
use std::path::PathBuf;

fn platform_data_dir() -> Result<PathBuf> {
    Ok(
        directories::ProjectDirs::from("com", "Mooseoft", "Encrypter")
            .context("user data directory unavailable; supply --home")?
            .data_local_dir()
            .to_owned(),
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn default_home() -> Result<PathBuf> {
    platform_data_dir()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix::default_home;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix {
    use super::*;
    use crate::{lock_home, open_home, open_state, sync_parent};
    use anyhow::ensure;
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use std::{
        fs::{self, File, OpenOptions},
        io::{self, ErrorKind},
        os::unix::fs::{OpenOptionsExt, PermissionsExt},
        path::Path,
    };

    pub fn default_home() -> Result<PathBuf> {
        let user_home = std::env::home_dir()
            .filter(|p| p.is_absolute())
            .context("user home directory unavailable; supply --home")?;
        let home = user_home.join(".mooseoft/encrypter");
        let legacy = platform_data_dir()?;
        migrate_home(&legacy, &home).with_context(|| {
            format!(
                "initializing {}; use --home {} to select the previous store",
                home.display(),
                legacy.display()
            )
        })?;
        Ok(home)
    }

    fn is_state_file(path: &Path) -> bool {
        matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("profile" | "contacts")
        ) && path.file_stem().and_then(|s| s.to_str()).is_some_and(|id| {
            id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
    }

    fn migrate_home(legacy: &Path, home: &Path) -> Result<()> {
        // An existing destination is authoritative, including a deliberately empty one.
        let parent = home.parent().context("missing profile directory parent")?;
        let completed = parent.join(".encrypter-migration-complete");
        if home == legacy || completed.try_exists()? {
            return Ok(());
        }
        if home.try_exists()? {
            // Older versions copied the profiles without recording the migration.
            // Remember that choice when possible, while keeping read-only stores usable.
            if legacy.is_dir() {
                let _ = record_migration(&completed);
            }
            return Ok(());
        }
        let entries = match fs::read_dir(legacy) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            if is_state_file(&entry?.path()) {
                let _lock = lock_home(legacy)?;
                // A concurrent migration may have finished while we waited.
                if !home.try_exists()? && !completed.try_exists()? {
                    copy_state(legacy, home)?;
                    record_migration(&completed)?;
                }
                break;
            }
        }
        Ok(())
    }

    fn record_migration(path: &Path) -> Result<()> {
        use cap_std::fs::OpenOptionsExt as _;
        let dir = open_home(path.parent().context("missing migration directory")?, false)?;
        match dir.open_with(
            path.file_name().context("missing marker name")?,
            cap_std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600),
        ) {
            Ok(marker) => {
                marker.sync_all()?;
                crate::state::sync_directory(&dir)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    fn copy_state(legacy: &Path, home: &Path) -> Result<()> {
        let parent = home.parent().context("missing profile directory parent")?;
        open_home(parent, true)?;
        let staging = tempfile::Builder::new()
            .prefix(".encrypter-migration-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(parent)?;
        for entry in fs::read_dir(legacy)? {
            let entry = entry?;
            if !is_state_file(&entry.path()) {
                continue;
            }
            ensure!(
                entry.file_type()?.is_file(),
                "expected a regular profile or contacts file at {}",
                entry.path().display()
            );
            let mut input = open_state(&entry.path())?;
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(staging.path().join(entry.file_name()))?;
            io::copy(&mut input, &mut output)?;
            output.sync_all()?;
        }
        File::open(staging.path())?.sync_all()?;
        // Staging on the destination volume also handles separate mounts.
        match renameat_with(CWD, staging.path(), CWD, home, RenameFlags::NOREPLACE) {
            Ok(()) => sync_parent(home),
            Err(rustix::io::Errno::EXIST) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
