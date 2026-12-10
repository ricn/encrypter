//! A durable intent precedes each write to an external native credential store.
//! All changes to the intent and profile are serialized by the home lock.
use super::*;
use mooseoft_platform::{create_state, remove_state};
use std::os::unix::fs::MetadataExt;

const INTENT: &str = ".native-enrollment";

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
    reconcile_pending(home, Protected::remove_system_entry)
}

fn reconcile_pending(
    home: &Path,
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
        let installed = match read_stored(&profile_path(home, card.fingerprint())) {
            Ok(stored) => {
                let current = Card::verify(&hex::decode(stored.evidence)?)?;
                stored.credentials.is_system_entry() && store_id(&current) == store_id(&card)
            }
            Err(e) if is_missing(&e) => false,
            Err(e) => return Err(e),
        };
        // Establish the observed directory state durably before retiring an external key.
        mooseoft_platform::sync_parent(&path)?;
        if !installed {
            remove_credential(&store_id(&card))?;
        }
    }
    remove_state(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        reconcile_pending(restored.path(), |_| {
            panic!("a copied intent cannot remove a credential")
        })?;
        assert!(!copy.try_exists()?);

        let pending_id = store_id(&pending);
        let error = reconcile_pending(home.path(), |id| {
            assert_eq!(id, pending_id);
            anyhow::bail!("test store is locked")
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "test store is locked");
        assert_eq!(std::fs::read(&path)?, record);

        let mut removed = None;
        reconcile_pending(home.path(), |id| {
            removed = Some(id.to_owned());
            Ok(())
        })?;
        assert_eq!(removed.as_deref(), Some(pending_id.as_str()));
        assert!(!path.try_exists()?);
        reconcile_pending(home.path(), |_| panic!("cleanup already completed"))?;
        profile.unlock(Some("test vault".into()))?;
        Ok(())
    }

    #[test]
    fn published_native_generation_keeps_its_credential() -> Result<()> {
        let home = tempfile::tempdir()?;
        let owner = Recovery::derive(&new_phrase()?)?;
        let profile = Profile::create(home.path(), "Installed", &owner, Some("test vault".into()))?;
        let mut stored = read_stored(&profile.path())?;
        stored.credentials = Protected::System;
        let published = stored.encode()?;
        mooseoft_platform::replace_state(&profile.path(), &published)?;
        let path = home.path().join(INTENT);
        create_state(&path, &pending_record(home.path(), &profile.card)?)?;
        reconcile_pending(home.path(), |_| panic!("published credential must be kept"))?;
        assert!(!path.try_exists()?);
        assert_eq!(std::fs::read(profile.path())?, published);
        Ok(())
    }
}
