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
        let path = profile_path(home, &owner.fingerprint());
        ensure!(
            !path.try_exists()?,
            "this identity already exists in this home"
        );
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
        let entries = match fs::read_dir(home) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut profiles = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "profile") {
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("invalid profile filename")?;
                profiles.push(Self::load(home, id)?);
            }
        }
        profiles.sort_by(|a, b| a.card.fingerprint().cmp(b.card.fingerprint()));
        Ok(profiles)
    }

    pub fn load(home: &Path, id: &str) -> Result<Self> {
        check_hex::<32>(id)?;
        let data = bounded_read(File::open(profile_path(home, id))?, 128 * 1024)?;
        let stored: Stored = serde_json::from_slice(&data)?;
        ensure!(stored.version == 1, "unsupported local profile");
        let card = Card::verify(&hex::decode(stored.evidence)?)?;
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
