use crate::{SigningKey, x25519};
use anyhow::{Result, ensure};
use bech32::{Bech32, Hrp};
use bip39::{Language, Mnemonic};
use hkdf::Hkdf;
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub struct Recovery {
    pub(crate) root: SigningKey,
    pub reading: x25519::Identity,
}

pub fn new_phrase() -> Result<Mnemonic> {
    let mut entropy = Zeroizing::new([0; 32]);
    OsRng.try_fill_bytes(entropy.as_mut())?;
    Ok(Mnemonic::from_entropy(entropy.as_ref())?)
}

pub fn parse_phrase(text: &str) -> Result<Mnemonic> {
    let words = Mnemonic::parse_in(Language::English, text)
        .map_err(|_| anyhow::anyhow!("invalid English recovery words or checksum"))?;
    ensure!(words.word_count() == 24, "recovery v1 requires 24 words");
    Ok(words)
}

pub fn fingerprint(root: &[u8; 32]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"Mooseoft Encrypter identity fingerprint v1\0");
    hash.update(root);
    hex::encode(hash.finalize())
}

impl Recovery {
    pub fn derive(words: &Mnemonic) -> Result<Self> {
        ensure!(words.word_count() == 24, "recovery v1 requires 24 words");
        let seed = Zeroizing::new(words.to_seed_normalized(""));
        let hkdf = Hkdf::<Sha256>::new(Some(b"Mooseoft Encrypter identity v1"), seed.as_ref());
        let mut key = Zeroizing::new([0; 32]);
        hkdf.expand(b"root-signing-ed25519", key.as_mut())
            .expect("32-byte output");
        let root = SigningKey::from_bytes(&key);
        hkdf.expand(b"recovery-age-x25519", key.as_mut())
            .expect("32-byte output");
        let encoded = Zeroizing::new(bech32::encode::<Bech32>(
            Hrp::parse("age-secret-key-")?,
            key.as_ref(),
        )?);
        let reading = encoded.parse().map_err(anyhow::Error::msg)?;
        Ok(Self { root, reading })
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(self.root.verifying_key().as_bytes())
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
        recovery_public_hex: String,
        fingerprint: String,
        recovery_recipient: String,
    }

    #[test]
    fn permanent_recovery_vector() {
        let v: Vector =
            serde_json::from_str(include_str!("../../../testdata/identity/recovery-v1.json"))
                .unwrap();
        let owner = Recovery::derive(&parse_phrase(&v.mnemonic).unwrap()).unwrap();
        assert_eq!(
            hex::encode(owner.root.verifying_key().as_bytes()),
            v.root_public_hex
        );
        assert_eq!(owner.fingerprint(), v.fingerprint);
        assert_eq!(owner.reading.to_public().to_string(), v.recovery_recipient);
        assert_eq!(
            hex::encode(crate::recipient_bytes(&v.recovery_recipient).unwrap()),
            v.recovery_public_hex
        );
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
