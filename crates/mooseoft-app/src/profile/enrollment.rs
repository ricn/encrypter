//! A durable intent precedes each write to an external native credential store.
//! All changes to the intent and profile are serialized by the home lock.
use super::*;
use mooseoft_platform::{NATIVE_ENROLLMENT as INTENT, create_state, remove_state};
use std::os::unix::fs::MetadataExt;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    directory: (u64, u64),
    evidence: String,
}

fn directory_id(home: &Path) -> Result<(u64, u64)> {
    let dir = open_home(home, false)?.into_std_file().metadata()?;
    Ok((dir.dev(), dir.ino()))
}

pub(super) fn begin(home: &Path, card: &Card) -> Result<()> {
    ensure!(
        !Protected::system_entry_exists(&store_id(card))?,
        "device generation already exists in the native store"
    );
    let intent = Intent {
        directory: directory_id(home)?,
        evidence: hex::encode(card.evidence()),
    };
    create_state(&home.join(INTENT), &serde_json::to_vec(&intent)?)
}

pub(super) fn reconcile(home: &Path) -> Result<()> {
    reconcile_pending(home, None, Protected::remove_system_entry)
}

pub(super) fn reconcile_legacy(legacy: &Path, home: &Path) -> Result<()> {
    reconcile_pending(legacy, Some(home), Protected::remove_system_entry)
}

fn installed(home: &Path, card: &Card) -> Result<bool> {
    match read_stored(&profile_path(home, card.fingerprint())) {
        Ok(stored) => {
            let current = Card::verify(&hex::decode(stored.evidence)?)?;
            Ok(stored.credentials.is_system_entry() && store_id(&current) == store_id(card))
        }
        Err(e) if is_missing(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

fn reconcile_pending(
    home: &Path,
    migrated_home: Option<&Path>,
    remove_credential: impl FnOnce(&str) -> Result<()>,
) -> Result<()> {
    let path = home.join(INTENT);
    let file = match open_state(&path) {
        Err(e) if is_missing(&e) => return Ok(()),
        result => result?,
    };
    let intent: Intent = serde_json::from_slice(&bounded_read(file, 160 * 1024)?)?;
    // A copy in a different profile home has no authority over the source home's credential.
    if intent.directory == directory_id(home)? {
        let card = Card::verify(&hex::decode(intent.evidence)?)?;
        // A previous migration may have published the profile in the new home already.
        let published = installed(home, &card)?
            || migrated_home.map_or(Ok(false), |other| installed(other, &card))?;
        // Establish the observed directory state durably before retiring an external key.
        mooseoft_platform::sync_parent(&path)?;
        if !published {
            remove_credential(&store_id(&card))?;
        }
    }
    remove_state(&path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mooseoft_platform::migrate_home;

    fn pending_record(home: &Path, card: &Card) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&Intent {
            directory: directory_id(home)?,
            evidence: hex::encode(card.evidence()),
        })?)
    }

    #[test]
    fn interrupted_cleanup_retries_only_the_unpublished_generation() -> Result<()> {
        let home = tempfile::tempdir()?;
        let restored = tempfile::tempdir()?;
        let owner = Recovery::derive(&new_phrase()?)?;
        let profile = Profile::create(home.path(), "Installed", &owner, Some("test vault".into()))?;
        let (_, pending) = Device::enroll(&owner, "Pending")?;
        let record = pending_record(home.path(), &pending)?;
        let path = home.path().join(INTENT);
        create_state(&path, &record)?;

        let copy = restored.path().join(INTENT);
        create_state(&copy, &record)?;
        reconcile_pending(restored.path(), None, |_| {
            panic!("a copied intent cannot remove a credential")
        })?;
        assert!(!copy.try_exists()?);

        let pending_id = store_id(&pending);
        let error = reconcile_pending(home.path(), None, |id| {
            assert_eq!(id, pending_id);
            anyhow::bail!("test store is locked")
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "test store is locked");
        assert_eq!(std::fs::read(&path)?, record);

        let mut removed = None;
        reconcile_pending(home.path(), None, |id| {
            removed = Some(id.to_owned());
            Ok(())
        })?;
        assert_eq!(removed.as_deref(), Some(pending_id.as_str()));
        assert!(!path.try_exists()?);
        reconcile_pending(home.path(), None, |_| panic!("cleanup already completed"))?;
        profile.unlock(Some("test vault".into()))?;
        Ok(())
    }

    #[test]
    fn migration_retries_before_publishing_the_new_home() -> Result<()> {
        let legacy = tempfile::tempdir()?;
        let parent = tempfile::tempdir()?;
        let home = parent.path().join("encrypter");
        let owner = Recovery::derive(&new_phrase()?)?;
        let pass = || Some("test vault".into());
        let profile = Profile::create(legacy.path(), "Installed", &owner, pass())?;
        let (_, pending) = Device::enroll(&owner, "Pending")?;
        let record = pending_record(legacy.path(), &pending)?;
        let path = legacy.path().join(INTENT);
        create_state(&path, &record)?;

        let error = migrate_home(legacy.path(), &home, |old, new| {
            assert!(matches!(
                File::open(old.join("state.lock"))?.try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            ));
            reconcile_pending(old, Some(new), |id| {
                assert_eq!(id, store_id(&pending));
                anyhow::bail!("test store is locked")
            })
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "test store is locked");
        assert_eq!(std::fs::read(&path)?, record);
        assert!(!home.try_exists()?);
        profile.unlock(pass())?;

        let mut removed = None;
        migrate_home(legacy.path(), &home, |old, new| {
            reconcile_pending(old, Some(new), |id| {
                removed = Some(id.to_owned());
                Ok(())
            })
        })?;
        assert_eq!(removed, Some(store_id(&pending)));
        assert!(!path.try_exists()? && !home.join(INTENT).try_exists()?);
        Profile::select(&home, None)?.unlock(pass())?;
        Ok(())
    }

    #[test]
    fn published_native_generation_keeps_its_credential() -> Result<()> {
        let parent = tempfile::tempdir()?;
        let home = tempfile::tempdir_in(parent.path())?;
        let owner = Recovery::derive(&new_phrase()?)?;
        let profile = Profile::create(home.path(), "Installed", &owner, Some("test vault".into()))?;
        let mut stored = read_stored(&profile.path())?;
        stored.credentials = Protected::System;
        let published = stored.encode()?;
        mooseoft_platform::replace_state(&profile.path(), &published)?;
        let path = home.path().join(INTENT);
        create_state(&path, &pending_record(home.path(), &profile.card)?)?;
        reconcile_pending(home.path(), None, |_| {
            panic!("published credential must be kept")
        })?;
        assert!(!path.try_exists()?);
        assert_eq!(std::fs::read(profile.path())?, published);

        // A legacy intent left behind by a prior migration must also respect the new home.
        let legacy = tempfile::tempdir()?;
        let leftover = legacy.path().join(INTENT);
        create_state(&leftover, &pending_record(legacy.path(), &profile.card)?)?;
        migrate_home(legacy.path(), home.path(), |old, new| {
            reconcile_pending(old, Some(new), |_| {
                panic!("migrated credential must be kept")
            })
        })?;
        assert!(!leftover.try_exists()?);
        assert_eq!(std::fs::read(profile.path())?, published);
        Ok(())
    }
}
