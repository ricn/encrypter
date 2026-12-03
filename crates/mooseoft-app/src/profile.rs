use crate::{local_format::PROFILE_V1, *};
use anyhow::{Context, Result, ensure};
use mooseoft_identity::{Credentials, check_hex};
use mooseoft_platform::{Protected, lock_home};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
enum SystemRetirement {
    Pending(String), // Root-signed public membership of the previous native-store generation.
    Complete,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacement: Option<String>,
    credentials: Protected,
    sealed_reading_key: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    system_retirement: Option<SystemRetirement>,
}

impl Stored {
    fn finish_cleanup(
        &mut self,
        path: &Path,
        current: &Card,
        replacement: Option<&[u8]>,
        remove: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        let Some(SystemRetirement::Pending(evidence)) = &self.system_retirement else {
            return Ok(());
        };
        let old = Card::verify(&hex::decode(evidence)?)?;
        let retired =
            current.replaced_device(replacement.context("Missing device retirement notice")?)?;
        ensure!(
            old.fingerprint() == current.fingerprint()
                && old.head() == retired
                && old.state().generation != current.state().generation,
            "Invalid system credential retirement"
        );
        mooseoft_platform::sync_parent(path)?;
        #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
        native_tests::interrupt_at("before removal");
        remove(&store_id(&old))?;
        #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
        native_tests::interrupt_at("after removal");
        self.system_retirement = Some(SystemRetirement::Complete);
        mooseoft_platform::replace_state(path, &PROFILE_V1.encode(self)?)
    }
}

pub struct Profile {
    pub card: Card,
    pub(crate) replacement: Option<Vec<u8>>,
    protected: Protected,
    sealed_reading_key: Vec<u8>,
    system_retirement: Option<SystemRetirement>,
    pub(crate) home: PathBuf,
}

#[derive(Default)]
pub struct ProfileInventory {
    pub available: Vec<Profile>,
    pub unavailable: Vec<UnavailableProfile>,
}

pub struct UnavailableProfile {
    pub path: PathBuf,
    pub error: anyhow::Error,
}

impl UnavailableProfile {
    pub fn is_prototype(&self) -> bool {
        matches!(
            self.error.downcast_ref(),
            Some(UnsupportedLocalFormat::PrototypeProfile)
        )
    }
}

impl Profile {
    pub fn path(&self) -> PathBuf {
        profile_path(&self.home, self.card.fingerprint())
    }

    pub fn create(
        home: &Path,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
    ) -> Result<Self> {
        Self::create_replacement(home, name, owner, vault, None)
    }

    pub fn create_replacement(
        home: &Path,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
        lost_device: Option<&str>,
    ) -> Result<Self> {
        let _lock = lock_home(home)?;
        ensure!(
            !profile_path(home, &owner.fingerprint()).try_exists()?,
            "This identity already exists in this folder. For a lost device, recover in a new profile folder using --home."
        );
        let (device, card) = Device::enroll(owner, name)?;
        let replacement = lost_device
            .map(|head| owner.authorize_replacement(head, &card))
            .transpose()?;
        Self::install(home, device, card, replacement, vault, None)
    }

    pub fn upgrade_encryption(
        &self,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
    ) -> Result<Self> {
        let _lock = lock_home(&self.home)?;
        let old = Self::load(&self.home, &owner.fingerprint())?;
        ensure!(
            old.card.head() == self.card.head(),
            "The device changed. Reopen its profile to upgrade."
        );
        ensure!(
            old.card.needs_encryption_upgrade(),
            "This device already uses current signed encryption."
        );
        old.signing_contacts()?;
        let prior = old
            .open_device(vault.clone())
            .context("Unlock the existing device to upgrade its signed encryption.")?;
        let (device, card) = Device::enroll_with_age_key(owner, name, prior.reading())?;
        let replacement = owner.authorize_replacement(old.card.head(), &card)?;
        Self::install(
            &self.home,
            device,
            card,
            Some(replacement),
            vault,
            Some(&old),
        )
    }

    fn install(
        home: &Path,
        device: Device,
        card: Card,
        replacement: Option<Vec<u8>>,
        vault: Option<SecretString>,
        previous: Option<&Profile>,
    ) -> Result<Self> {
        let path = profile_path(home, card.fingerprint());
        let bytes = Zeroizing::new(serde_json::to_vec(device.credentials())?);
        // Each enrollment has a fresh random generation, including words-only restores.
        let sealed_reading_key = device.seal_reading_key()?;
        let protected = Protected::seal(&store_id(&card), &bytes, vault)?;
        let mut stored = Stored {
            evidence: hex::encode(card.evidence()),
            replacement: replacement.as_ref().map(hex::encode),
            credentials: protected,
            sealed_reading_key,
            system_retirement: replacement.as_ref().map(|_| match previous {
                Some(old) if old.protected.is_system_entry() => {
                    SystemRetirement::Pending(hex::encode(old.card.evidence()))
                }
                _ => SystemRetirement::Complete,
            }),
        };
        let bytes = PROFILE_V1.encode(&stored)?;
        if previous.is_some() {
            mooseoft_platform::replace_state(&path, &bytes)?;
            stored.finish_cleanup(&path, &card, replacement.as_deref(), Protected::remove_system_entry)
                .context("The upgrade is saved. Unlock the system secret store and reopen the device to finish retiring its previous credentials.")?;
        } else {
            publish(&path, |f| Ok(f.write_all(&bytes)?))?;
        }
        Ok(Self {
            card,
            replacement,
            protected: stored.credentials,
            sealed_reading_key: stored.sealed_reading_key,
            system_retirement: stored.system_retirement,
            home: home.into(),
        })
    }

    pub fn list(home: &Path) -> Result<Vec<Self>> {
        let inventory = Self::discover(home)?;
        if let Some(issue) = inventory
            .unavailable
            .into_iter()
            .find(|issue| inventory.available.is_empty() || !issue.is_prototype())
        {
            return Err(issue.error.context(issue.path.display().to_string()));
        }
        Ok(inventory.available)
    }

    pub fn discover(home: &Path) -> Result<ProfileInventory> {
        let mut inventory = ProfileInventory::default();
        let entries = match fs::read_dir(home) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(inventory),
            entries => entries?,
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "profile") {
                let result = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("invalid profile filename")
                    .and_then(|id| Self::load(home, id));
                match result {
                    Ok(profile) => inventory.available.push(profile),
                    Err(error) => inventory
                        .unavailable
                        .push(UnavailableProfile { path, error }),
                }
            }
        }
        inventory
            .available
            .sort_by(|a, b| a.card.fingerprint().cmp(b.card.fingerprint()));
        inventory.unavailable.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(inventory)
    }

    pub fn load(home: &Path, id: &str) -> Result<Self> {
        check_hex::<32>(id)?;
        let stored = read_stored(&profile_path(home, id))?;
        let evidence = hex::decode(stored.evidence)?;
        let card = Card::verify(&evidence)?;
        let replacement = stored.replacement.map(hex::decode).transpose()?;
        if let Some(proof) = &replacement {
            card.replaced_device(proof)?;
        }
        ensure!(card.fingerprint() == id, "profile fingerprint mismatch");
        Ok(Self {
            card,
            replacement,
            protected: stored.credentials,
            sealed_reading_key: stored.sealed_reading_key,
            system_retirement: stored.system_retirement,
            home: home.into(),
        })
    }

    pub fn find(home: &Path, id: &str) -> Result<Option<Self>> {
        match Self::load(home, id) {
            Ok(p) => Ok(Some(p)),
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    pub fn select(home: &Path, id: Option<&str>) -> Result<Self> {
        if let Some(id) = id {
            return Self::load(home, id);
        }
        let mut profiles = Self::list(home)?;
        ensure!(!profiles.is_empty(), "create or recover an identity first");
        ensure!(
            profiles.len() == 1,
            "select an active identity with --identity FINGERPRINT"
        );
        Ok(profiles.pop().expect("one profile"))
    }

    pub fn is_vault(&self) -> bool {
        self.protected.is_vault()
    }

    pub fn unlock(&self, passphrase: Option<SecretString>) -> Result<Device> {
        if matches!(self.system_retirement, Some(SystemRetirement::Pending(_)))
            || self.may_have_old_system_entry()
        {
            let _lock = lock_home(&self.home)?;
            let path = self.path();
            let mut stored = read_stored(&path)?;
            ensure!(
                stored.evidence == hex::encode(self.card.evidence()),
                "The active device changed. Reopen its profile."
            );
            stored.finish_cleanup(&path, &self.card, self.replacement.as_deref(), Protected::remove_system_entry)
                .context("Unlock the system secret store to finish retiring the previous device credentials.")?;
        }
        self.open_device(passphrase)
    }

    fn may_have_old_system_entry(&self) -> bool {
        cfg!(any(target_os = "macos", target_os = "linux"))
            && self.system_retirement.is_none()
            && self.replacement.is_some()
    }

    // Earlier signed-v1 upgrades saved the retired head, but omitted its store generation.
    // A verified old membership supplies that missing identifier. An in-place upgrade is
    // distinguishable from a clean replacement by its retained daily age address.
    pub(crate) fn remember_previous_system_entry(&self, old: &Card, _lock: &File) -> Result<()> {
        if !self.may_have_old_system_entry()
            || self.card.state().reading != old.state().reading
            || !self.is_own_predecessor(old)?
        {
            return Ok(());
        }
        let path = self.path();
        let mut stored = read_stored(&path)?;
        if stored.system_retirement.is_none()
            && stored.evidence == hex::encode(self.card.evidence())
        {
            // Older builds also allowed switching from a system entry to a portable vault.
            // Queue deletion there only with positive evidence from the original computer.
            if self.is_vault() && !Protected::system_entry_exists(&store_id(old)).unwrap_or(false) {
                return Ok(());
            }
            stored.system_retirement = Some(SystemRetirement::Pending(hex::encode(old.evidence())));
            mooseoft_platform::replace_state(&path, &PROFILE_V1.encode(&stored)?)?;
        }
        Ok(())
    }

    fn open_device(&self, passphrase: Option<SecretString>) -> Result<Device> {
        let bytes = self.protected.open(&store_id(&self.card), passphrase)?;
        let credentials: Credentials = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid device credentials"))?;
        credentials.open(&self.sealed_reading_key, &self.card)
    }
}

fn read_stored(path: &Path) -> Result<Stored> {
    PROFILE_V1.decode(&bounded_read(File::open(path)?, 128 * 1024)?)
}

fn profile_path(home: &Path, id: &str) -> PathBuf {
    home.join(format!("{id}.profile"))
}

fn store_id(card: &Card) -> String {
    format!("{}/{}", card.fingerprint(), card.state().generation)
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod native_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_system_cleanup_retries_only_the_signed_predecessor() -> Result<()> {
        let home = tempfile::tempdir()?;
        let vector: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../testdata/identity/recovery-v1.json"
        ))?;
        let owner = Recovery::from_paper(vector["mnemonic"].as_str().unwrap())?;
        let path = profile_path(home.path(), &owner.fingerprint());
        fs::write(
            &path,
            include_bytes!("../../../testdata/identity/legacy-v1.profile"),
        )?;
        let old = Profile::load(home.path(), &owner.fingerprint())?;
        let pass = || Some(SecretString::from("public fixture"));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let old_card = old.introduction(&old.unlock(pass())?)?;
        let new = old.upgrade_encryption("Upgraded", &owner, pass())?;
        let proof = new.replacement.as_deref();
        let mut stored = read_stored(&path)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            // A previous signed-v1 release saved the notice but no cleanup state.
            let mut earlier = read_stored(&path)?;
            earlier.credentials = Protected::System;
            earlier.system_retirement = None;
            mooseoft_platform::replace_state(&path, &PROFILE_V1.encode(&earlier)?)?;
            Profile::load(home.path(), &owner.fingerprint())?.import(&old_card, None)?;
            assert!(matches!(read_stored(&path)?.system_retirement,
                Some(SystemRetirement::Pending(ref evidence)) if evidence == &hex::encode(old.card.evidence())));
        }
        stored.system_retirement =
            Some(SystemRetirement::Pending(hex::encode(old.card.evidence())));
        mooseoft_platform::replace_state(&path, &PROFILE_V1.encode(&stored)?)?;
        assert!(
            stored
                .finish_cleanup(&path, &new.card, proof, |_| anyhow::bail!("store locked"))
                .is_err()
        );
        assert!(matches!(
            Profile::load(home.path(), &owner.fingerprint())?.system_retirement,
            Some(SystemRetirement::Pending(_))
        ));

        let mut retry = read_stored(&path)?;
        retry.system_retirement = Some(SystemRetirement::Pending(hex::encode(new.card.evidence())));
        assert!(
            retry
                .finish_cleanup(&path, &new.card, proof, |_| panic!(
                    "attempted to delete active credential"
                ))
                .is_err()
        );

        let mut retry = read_stored(&path)?;
        retry.finish_cleanup(&path, &new.card, proof, |id| {
            assert_eq!(id, store_id(&old.card));
            let committed = Profile::load(home.path(), &owner.fingerprint())?;
            assert_eq!(committed.card.head(), new.card.head());
            assert!(matches!(
                committed.system_retirement,
                Some(SystemRetirement::Pending(_))
            ));
            Ok(())
        })?;
        let reopened = Profile::load(home.path(), &owner.fingerprint())?;
        assert!(matches!(
            reopened.system_retirement,
            Some(SystemRetirement::Complete)
        ));
        reopened.unlock(pass())?;
        Ok(())
    }
}
