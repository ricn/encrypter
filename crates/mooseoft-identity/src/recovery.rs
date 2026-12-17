use crate::{recipient, signing_key};
use anyhow::{Result, ensure};
use aws_lc_rs::signature::{KeyPair, PqdsaKeyPair};
use bip39::{Language, Mnemonic};
use hkdf::Hkdf;
use rand::{TryRng, rngs::SysRng};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const CURRENT_PAPER_VERSION: u8 = 1;

enum PaperFormat {
    V1,
}

impl PaperFormat {
    fn select(version: u8) -> Result<Self> {
        match version {
            1 => Ok(Self::V1),
            _ => anyhow::bail!("Unsupported Mooseoft paper recovery version {version}."),
        }
    }
}

pub struct Recovery {
    pub(crate) root: PqdsaKeyPair,
    pub signed_reading: recipient::Identity,
}

pub fn new_phrase() -> Result<Mnemonic> {
    let mut entropy = Zeroizing::new([0; 32]);
    SysRng.try_fill_bytes(entropy.as_mut())?;
    Ok(Mnemonic::from_entropy(entropy.as_ref())?)
}

pub fn parse_phrase(text: &str) -> Result<Mnemonic> {
    let words = Mnemonic::parse_in(Language::English, text).map_err(|error| match error {
        bip39::Error::UnknownWord(i) => {
            anyhow::anyhow!("check the spelling of recovery word {}", i + 1)
        }
        bip39::Error::BadWordCount(n) => {
            anyhow::anyhow!("recovery requires 24 words; received {n}")
        }
        _ => anyhow::anyhow!("invalid recovery checksum; check the words and their order"),
    })?;
    ensure!(words.word_count() == 24, "recovery requires 24 words");
    Ok(words)
}

pub(crate) fn fingerprint(root: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"Mooseoft Encrypter identity fingerprint v1\0");
    hash.update(root);
    hex::encode(hash.finalize())
}

impl Recovery {
    /// Paper can be entered as "v1: word …" or as the original unlabelled words.
    pub fn from_paper(text: &str) -> Result<Self> {
        let (version, words) = match text.trim().split_once(':') {
            Some((label, words)) => {
                let version = label
                    .strip_prefix('v')
                    .and_then(|n| n.parse::<u8>().ok())
                    .ok_or_else(|| anyhow::anyhow!("unknown Mooseoft paper version label"))?;
                ensure!(
                    label == format!("v{version}"),
                    "unknown Mooseoft paper version label"
                );
                (version, words.trim())
            }
            None => (1, text.trim()),
        };
        match PaperFormat::select(version)? {
            PaperFormat::V1 => Self::derive_v1(&parse_phrase(words)?),
        }
    }

    /// Unlabelled words use the original paper format even if the default for new backups changes.
    pub fn derive(words: &Mnemonic) -> Result<Self> {
        Self::derive_version(words, 1)
    }

    pub fn derive_version(words: &Mnemonic, version: u8) -> Result<Self> {
        match PaperFormat::select(version)? {
            PaperFormat::V1 => Self::derive_v1(words),
        }
    }

    fn derive_v1(words: &Mnemonic) -> Result<Self> {
        ensure!(words.word_count() == 24, "recovery requires 24 words");
        let seed = Zeroizing::new(words.to_seed_normalized(""));
        let hkdf = Hkdf::<Sha256>::new(Some(b"Mooseoft Encrypter identity v1"), seed.as_ref());
        let mut key = Zeroizing::new([0; 32]);
        hkdf.expand(b"root-signing-ml-dsa-87", key.as_mut())
            .expect("32-byte output");
        let root = signing_key(&key)?;
        hkdf.expand(b"recovery-mlkem1024-p384", key.as_mut())
            .expect("32-byte output");
        let signed_reading = recipient::Identity::from_seed(&key);
        Ok(Self {
            root,
            signed_reading,
        })
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(self.root.public_key().as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Vector {
        mnemonic: String,
        root_public_hex: String,
        signed_recovery_recipient_sha256: String,
        fingerprint: String,
    }

    #[test]
    fn permanent_recovery_vector() {
        let v: Vector =
            serde_json::from_str(include_str!("../../../testdata/identity/recovery-v1.json"))
                .unwrap();
        let owner = Recovery::derive(&parse_phrase(&v.mnemonic).unwrap()).unwrap();
        assert_eq!(
            hex::encode(owner.root.public_key().as_ref()),
            v.root_public_hex
        );
        assert_eq!(owner.fingerprint(), v.fingerprint);
        assert_eq!(
            crate::digest(&owner.signed_reading.to_public().bytes()),
            v.signed_recovery_recipient_sha256
        );
        assert!(Recovery::derive_version(&parse_phrase(&v.mnemonic).unwrap(), 99).is_err());
        assert!(
            Recovery::from_paper("v99: different future encoding")
                .err()
                .unwrap()
                .to_string()
                .contains("version 99")
        );
        assert!(Recovery::from_paper(&format!("v01: {}", v.mnemonic)).is_err());
        assert!(parse_phrase(&v.mnemonic.replace("art", "abandon")).is_err());
        assert!(parse_phrase("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about").is_err());
        assert_ne!(
            Recovery::derive(&new_phrase().unwrap())
                .unwrap()
                .fingerprint(),
            v.fingerprint
        );
    }
}
