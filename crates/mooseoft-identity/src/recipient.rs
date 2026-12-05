//! Anonymous signed-file key wrapping. Wire parameters belong to envelope v1.
use anyhow::{Result, ensure};
use hpke::{
    Deserializable, Kem, OpModeR, OpModeS, Serializable, aead::AesGcm256, kdf::HkdfSha384,
    kem::MlKem1024P384 as Hybrid,
};
use zeroize::Zeroizing;

const INFO: &[u8] = b"Mooseoft signed envelope v1 file key";
pub const ENCAP_BYTES: usize = 1665;
pub const WRAP_BYTES: usize = ENCAP_BYTES + 32 + 16;

#[derive(Clone, PartialEq, Eq)]
pub struct Recipient(<Hybrid as Kem>::PublicKey);

impl Recipient {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let key = <Hybrid as Kem>::PublicKey::from_bytes(bytes)?;
        ensure!(
            &key.to_bytes()[..] == bytes,
            "noncanonical signed-file recipient"
        );
        Ok(Self(key))
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.0.to_bytes().to_vec()
    }

    pub fn wrap(&self, key: &[u8; 32]) -> Result<Vec<u8>> {
        let (enc, body) = hpke::single_shot_seal::<AesGcm256, HkdfSha384, Hybrid>(
            &OpModeS::Base,
            &self.0,
            INFO,
            key,
            &[],
        )?;
        let mut slot = enc.to_bytes().to_vec();
        slot.extend_from_slice(&body);
        Ok(slot)
    }
}

#[derive(Clone)]
pub struct Identity(<Hybrid as Kem>::PrivateKey);

impl Identity {
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self(<Hybrid as Kem>::PrivateKey::from_bytes(seed).expect("fixed-size hybrid seed"))
    }

    pub fn to_public(&self) -> Recipient {
        Recipient(Hybrid::sk_to_pk(&self.0))
    }

    pub fn unwrap(&self, slot: &[u8]) -> Option<Zeroizing<[u8; 32]>> {
        if slot.len() != WRAP_BYTES {
            return None;
        }
        let (enc, body) = slot.split_at(ENCAP_BYTES);
        let enc = <Hybrid as Kem>::EncappedKey::from_bytes(enc).ok()?;
        let plain = Zeroizing::new(
            hpke::single_shot_open::<AesGcm256, HkdfSha384, Hybrid>(
                &OpModeR::Base,
                &self.0,
                &enc,
                INFO,
                body,
                &[],
            )
            .ok()?,
        );
        Some(Zeroizing::new(plain.as_slice().try_into().ok()?))
    }
}
