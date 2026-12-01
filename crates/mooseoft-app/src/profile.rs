use crate::*;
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
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    evidence: String,
    credentials: Protected,
    sealed_reading_key: Vec<u8>,
}

pub struct Profile {
    pub card: Card,
    protected: Protected,
    sealed_reading_key: Vec<u8>,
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
    pub fn legacy(&self) -> Option<&LegacyMembership> {
        self.error.downcast_ref()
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
        let _lock = lock_home(home)?;
        let id = owner.fingerprint();
        let path = profile_path(home, &id);
        if path.try_exists()? {
            if Self::load(home, &id).is_err_and(|error| error.is::<LegacyMembership>()) {
                anyhow::bail!(
                    "The earlier version of this identity is in this folder. Choose a new, empty profile folder and restore your 24 words there to keep both versions."
                );
            }
            anyhow::bail!("this identity already exists in this home");
        }
        let (device, card) = Device::enroll(owner, name)?;
        let bytes = Zeroizing::new(serde_json::to_vec(device.credentials())?);
        // Each enrollment has a fresh random generation, including words-only restores.
        let sealed_reading_key = device.seal_reading_key()?;
        let protected = Protected::seal(&store_id(&card), &bytes, vault)?;
        let stored = Stored {
            version: 1,
            evidence: hex::encode(card.evidence()),
            credentials: protected,
            sealed_reading_key,
        };
        publish(&path, |f| Ok(f.write_all(&serde_json::to_vec(&stored)?)?))?;
        Ok(Self {
            card,
            protected: stored.credentials,
            sealed_reading_key: stored.sealed_reading_key,
            home: home.into(),
        })
    }

    pub fn list(home: &Path) -> Result<Vec<Self>> {
        let inventory = Self::discover(home)?;
        if let Some(issue) = inventory
            .unavailable
            .into_iter()
            .find(|issue| inventory.available.is_empty() || issue.legacy().is_none())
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
        let data = bounded_read(File::open(profile_path(home, id))?, 128 * 1024)?;
        let stored: Stored = serde_json::from_slice(&data)?;
        ensure!(stored.version == 1, "unsupported local profile");
        let card = match Card::verify(&hex::decode(stored.evidence)?) {
            Err(error)
                if error
                    .downcast_ref::<LegacyMembership>()
                    .is_some_and(|old| old.fingerprint != id) =>
            {
                anyhow::bail!("profile fingerprint mismatch")
            }
            result => result?,
        };
        ensure!(card.fingerprint() == id, "profile fingerprint mismatch");
        Ok(Self {
            card,
            protected: stored.credentials,
            sealed_reading_key: stored.sealed_reading_key,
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
        let bytes = self.protected.open(&store_id(&self.card), passphrase)?;
        let credentials: Credentials = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid device credentials"))?;
        credentials.open(&self.sealed_reading_key, &self.card)
    }
}

fn profile_path(home: &Path, id: &str) -> PathBuf {
    home.join(format!("{id}.profile"))
}

fn store_id(card: &Card) -> String {
    format!("{}/{}", card.fingerprint(), card.state().generation)
}
