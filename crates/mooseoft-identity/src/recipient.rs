//! Anonymous signed-file key wrapping. Wire parameters belong to envelope v1.
use anyhow::{Context, Result, ensure};
use hpke::{
    Deserializable, Kem, OpModeR, OpModeS, Serializable, aead::AesGcm256, kdf::HkdfSha384,
    kem::MlKem1024P384 as Hybrid,
};
use rand::{
    SeedableRng, TryRng,
    rngs::{ChaCha12Rng, SysError, SysRng},
};
use std::mem::MaybeUninit;
use zeroize::Zeroizing;

const INFO: &[u8] = b"Mooseoft signed envelope v1 file key";
pub const ENCAP_BYTES: usize = 1665;
pub const WRAP_BYTES: usize = ENCAP_BYTES + 32 + 16;

// The pinned ChaCha12Rng holds its state and buffered output inline.
// MaybeUninit lets Zeroizing wipe both on exit without requiring a valid
// all-zero RNG. It skips the inner destructor, so keep this type inline-only.
type WrappingRngStorage = Zeroizing<MaybeUninit<ChaCha12Rng>>;

#[derive(Clone, PartialEq, Eq)]
pub struct Recipient(<Hybrid as Kem>::PublicKey);

#[cfg(feature = "test-support")]
thread_local! {
    static FAIL_SLOT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The GPUI test executor runs its background jobs on the test thread.
#[cfg(feature = "test-support")]
pub fn fail_wrap_at(slot: usize) {
    FAIL_SLOT.set(Some(slot));
}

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
        self.wrap_with_info(key, INFO)
    }

    pub(crate) fn wrap_with_info(&self, key: &[u8; 32], info: &[u8]) -> Result<Vec<u8>> {
        self.wrap_with_seed_source(key, info, |seed| {
            #[cfg(feature = "test-support")]
            if let Some(slot) = FAIL_SLOT.take() {
                if slot == 0 {
                    return Err(SysError::UNSUPPORTED);
                }
                FAIL_SLOT.set(Some(slot - 1));
            }
            SysRng.try_fill_bytes(seed)
        })
    }

    fn wrap_with_seed_source(
        &self,
        key: &[u8; 32],
        info: &[u8],
        fill_seed: impl FnOnce(&mut [u8; 32]) -> Result<(), SysError>,
    ) -> Result<Vec<u8>> {
        // HPKE requires an infallible CryptoRng. Seed a fresh one per slot
        // before starting either part of the hybrid encapsulation.
        let mut seed = Zeroizing::new([0; 32]);
        fill_seed(&mut seed).context("could not obtain secure randomness for encryption")?;
        let mut rng = WrappingRngStorage::new(MaybeUninit::uninit());
        let (enc, body) = hpke::single_shot_seal_with_rng::<AesGcm256, HkdfSha384, Hybrid>(
            &OpModeS::Base,
            &self.0,
            info,
            key,
            &[],
            rng.write(ChaCha12Rng::from_seed(*seed)),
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
        self.unwrap_with_info(slot, INFO)
    }

    pub(crate) fn unwrap_with_info(&self, slot: &[u8], info: &[u8]) -> Option<Zeroizing<[u8; 32]>> {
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
                info,
                body,
                &[],
            )
            .ok()?,
        );
        Some(Zeroizing::new(plain.as_slice().try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_rng_storage_requires_zeroize_on_drop() {
        fn require_zeroizing<T: zeroize::ZeroizeOnDrop>() {}
        require_zeroizing::<WrappingRngStorage>();
    }

    #[test]
    fn wrapping_the_same_file_key_twice_uses_fresh_encapsulations() -> Result<()> {
        let identity = Identity::from_seed(&[7; 32]);
        let recipient = identity.to_public();
        let key = [3; 32];
        let first = recipient.wrap(&key)?;
        let second = recipient.wrap(&key)?;
        assert!(first[..ENCAP_BYTES] != second[..ENCAP_BYTES]);
        for slot in [first, second] {
            assert!(identity.unwrap(&slot).is_some_and(|plain| *plain == key));
        }
        Ok(())
    }

    #[test]
    fn unavailable_randomness_stops_key_wrapping() {
        let recipient = Identity::from_seed(&[7; 32]).to_public();
        for filled in [0, 16] {
            let result = recipient.wrap_with_seed_source(&[3; 32], INFO, |seed| {
                seed[..filled].fill(42);
                Err(SysError::UNSUPPORTED)
            });
            assert!(result.is_err_and(|error| error.is::<SysError>()));
        }
    }
}
