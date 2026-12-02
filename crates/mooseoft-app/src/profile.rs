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
#[serde(deny_unknown_fields)]
struct Stored {
    evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacement: Option<String>,
    credentials: Protected,
    sealed_reading_key: Vec<u8>,
}

pub struct Profile {
    pub card: Card,
    pub(crate) replacement: Option<Vec<u8>>,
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
        let id = owner.fingerprint();
        let path = profile_path(home, &id);
        ensure!(
            !path.try_exists()?,
            "this identity already exists in this home"
        );
        let (device, card) = Device::enroll(owner, name)?;
        let replacement = lost_device
            .map(|head| owner.authorize_replacement(head, &card))
            .transpose()?;
        let bytes = Zeroizing::new(serde_json::to_vec(device.credentials())?);
        // Each enrollment has a fresh random generation, including words-only restores.
        let sealed_reading_key = device.seal_reading_key()?;
        let protected = Protected::seal(&store_id(&card), &bytes, vault)?;
        let stored = Stored {
            evidence: hex::encode(card.evidence()),
            replacement: replacement.as_ref().map(hex::encode),
            credentials: protected,
            sealed_reading_key,
        };
        publish(&path, |f| Ok(f.write_all(&PROFILE_V1.encode(&stored)?)?))?;
        Ok(Self {
            card,
            replacement,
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
        let data = bounded_read(File::open(profile_path(home, id))?, 128 * 1024)?;
        let stored: Stored = PROFILE_V1.decode(&data)?;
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
