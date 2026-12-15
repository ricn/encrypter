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
pub use unix::{NATIVE_ENROLLMENT, default_home, migrate_home};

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

    pub const NATIVE_ENROLLMENT: &str = ".native-enrollment";

    pub fn default_home(reconcile: impl FnOnce(&Path, &Path) -> Result<()>) -> Result<PathBuf> {
        let user_home = std::env::home_dir()
            .filter(|p| p.is_absolute())
            .context("user home directory unavailable; supply --home")?;
        let home = user_home.join(".mooseoft/encrypter");
        let legacy = platform_data_dir()?;
        migrate_home(&legacy, &home, reconcile).with_context(|| {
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

    fn has_state_files(legacy: &Path) -> Result<bool> {
        let entries = match fs::read_dir(legacy) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            if is_state_file(&entry?.path()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Reconcile pending state in its original directory under the same lock as the copy.
    pub fn migrate_home(
        legacy: &Path,
        home: &Path,
        reconcile: impl FnOnce(&Path, &Path) -> Result<()>,
    ) -> Result<()> {
        if home == legacy {
            return Ok(());
        }
        let parent = home.parent().context("missing profile directory parent")?;
        let completed = parent.join(".encrypter-migration-complete");
        let migrated = completed.try_exists()?;
        let existing = home.try_exists()?;
        let pending = legacy.join(NATIVE_ENROLLMENT);
        if migrated || existing {
            if !migrated && legacy.is_dir() {
                // Even an empty destination is authoritative. Keep read-only stores usable.
                let _ = record_migration(&completed);
            }
            // Older versions could leave an intent behind. Access to the backup itself
            // is optional once the new home is authoritative.
            if pending.is_file() {
                let _lock = lock_home(legacy)?;
                reconcile(legacy, home)?;
            }
            return Ok(());
        }
        if !pending.try_exists()? && !has_state_files(legacy)? {
            return Ok(());
        }
        let _lock = lock_home(legacy)?;
        reconcile(legacy, home)?;
        // A first enrollment or another migration may have finished while we waited.
        if !home.try_exists()? && !completed.try_exists()? && has_state_files(legacy)? {
            copy_state(legacy, home)?;
            record_migration(&completed)?;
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

    #[test]
    fn migration_checks_for_a_published_profile_after_reconciliation() -> Result<()> {
        let legacy = tempfile::tempdir()?;
        let root = tempfile::tempdir()?;
        let home = root.path().join("encrypter");
        let name = format!("{}.profile", "a".repeat(64));
        fs::write(legacy.path().join(NATIVE_ENROLLMENT), b"pending")?;
        migrate_home(legacy.path(), &home, |old, _| {
            // Model a first enrollment that finished while migration waited for the lock.
            fs::write(old.join(&name), b"installed")?;
            fs::remove_file(old.join(NATIVE_ENROLLMENT))?;
            Ok(())
        })?;
        assert!(
            home.join(&name).is_file(),
            "the newly published profile was skipped"
        );
        assert_eq!(fs::read(home.join(name))?, b"installed");
        assert!(!home.join(NATIVE_ENROLLMENT).exists());
        Ok(())
    }
}
