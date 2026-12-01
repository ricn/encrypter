//! Native age mlkem768x25519 recipient adapter (C2SP/age). The HPKE library
//! implements X-Wing and the complete HPKE Base suite. age owns the file format.
use age::{
    DecryptError, EncryptError,
    secrecy::{ExposeSecret, SecretString},
};
use age_core::format::{FILE_KEY_BYTES, FileKey, Stanza};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use bech32::{Bech32, Checksum, Hrp, primitives::decode::CheckedHrpstring};
use hpke::{
    Deserializable, Kem, OpModeR, OpModeS, Serializable, aead::ChaCha20Poly1305, kdf::HkdfSha256,
    kem::XWingRejectNonContrib as XWing,
};
use rand::{RngCore, rngs::OsRng};
use std::{collections::HashSet, fmt, io, str::FromStr};
use zeroize::Zeroizing;

const TAG: &str = "mlkem768x25519";
const INFO: &[u8] = b"age-encryption.org/mlkem768x25519";
const PUBLIC_HRP: Hrp = Hrp::parse_unchecked("age1pq");
const SECRET_HRP: Hrp = Hrp::parse_unchecked("age-secret-key-pq-");
const PUBLIC_BYTES: usize = 1216;
const ENCAPSULATION_BYTES: usize = 1120;
pub const MAX_RECIPIENTS: usize = 64;

// The age specification uses Bech32 without the BIP-173 length restriction.
enum AgeBech32 {}
impl Checksum for AgeBech32 {
    type MidstateRepr = u32;
    const CODE_LENGTH: usize = usize::MAX;
    const CHECKSUM_LENGTH: usize = Bech32::CHECKSUM_LENGTH;
    const GENERATOR_SH: [u32; 5] = Bech32::GENERATOR_SH;
    const TARGET_RESIDUE: u32 = Bech32::TARGET_RESIDUE;
}

#[derive(Clone, PartialEq, Eq)]
pub struct Recipient(<XWing as Kem>::PublicKey);

impl FromStr for Recipient {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        const ERROR: &str = "expected a canonical age1pq1 hybrid recipient";
        if s.len()
            != PUBLIC_HRP.as_str().len()
                + 1
                + (PUBLIC_BYTES * 8).div_ceil(5)
                + Bech32::CHECKSUM_LENGTH
        {
            return Err(ERROR);
        }
        let decoded = CheckedHrpstring::new::<AgeBech32>(s).map_err(|_| ERROR)?;
        if decoded.hrp() != PUBLIC_HRP {
            return Err(ERROR);
        }
        let bytes: Vec<_> = decoded.byte_iter().collect();
        let key = <XWing as Kem>::PublicKey::from_bytes(&bytes).map_err(|_| ERROR)?;
        crate::validate_coordinate(bytes.last_chunk::<32>().ok_or(ERROR)?)
            .map_err(|_| "invalid X25519 component in hybrid recipient")?;
        let key = Self(key);
        if key.to_string() != s {
            return Err(ERROR);
        }
        Ok(key)
    }
}

impl fmt::Display for Recipient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        bech32::encode_lower_to_fmt::<AgeBech32, _>(f, PUBLIC_HRP, &self.0.to_bytes())
            .map_err(|_| fmt::Error)
    }
}

#[derive(Clone)]
pub struct Identity(<XWing as Kem>::PrivateKey);

impl Identity {
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self(<XWing as Kem>::PrivateKey::from_bytes(seed).expect("32-byte X-Wing seed"))
    }

    pub fn generate() -> anyhow::Result<Self> {
        let mut seed = Zeroizing::new([0; 32]);
        OsRng.try_fill_bytes(seed.as_mut())?;
        Ok(Self::from_seed(&seed))
    }

    pub fn to_public(&self) -> Recipient {
        Recipient(XWing::sk_to_pk(&self.0))
    }

    pub fn to_secret_string(&self) -> SecretString {
        let mut seed = Zeroizing::new([0; 32]);
        self.0.write_exact(seed.as_mut());
        bech32::encode_upper::<Bech32>(SECRET_HRP, seed.as_ref())
            .expect("fixed-length identity")
            .into()
    }
}

impl FromStr for Identity {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        const ERROR: &str = "expected a native age hybrid identity";
        let decoded = CheckedHrpstring::new::<Bech32>(s).map_err(|_| ERROR)?;
        if decoded.hrp() != SECRET_HRP {
            return Err(ERROR);
        }
        let bytes = Zeroizing::new(decoded.byte_iter().collect::<Vec<_>>());
        let identity = Self::from_seed(bytes.as_slice().try_into().map_err(|_| ERROR)?);
        if identity.to_secret_string().expose_secret() != s {
            return Err(ERROR);
        }
        Ok(identity)
    }
}

impl age::Recipient for Recipient {
    fn wrap_file_key(
        &self,
        file_key: &FileKey,
    ) -> Result<(Vec<Stanza>, HashSet<String>), EncryptError> {
        let (enc, body) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, XWing>(
            &OpModeS::Base,
            &self.0,
            INFO,
            file_key.expose_secret(),
            &[],
        )
        .map_err(io::Error::other)?;
        Ok((
            vec![Stanza {
                tag: TAG.into(),
                args: vec![STANDARD_NO_PAD.encode(enc.to_bytes())],
                body,
            }],
            HashSet::from(["postquantum".into()]),
        ))
    }
}

impl age::Identity for Identity {
    fn unwrap_stanza(&self, stanza: &Stanza) -> Option<Result<FileKey, DecryptError>> {
        if stanza.tag != TAG {
            return None;
        }
        let [arg] = stanza.args.as_slice() else {
            return Some(Err(DecryptError::InvalidHeader));
        };
        if arg.len() != (ENCAPSULATION_BYTES * 8).div_ceil(6)
            || stanza.body.len() != FILE_KEY_BYTES + 16
        {
            return Some(Err(DecryptError::InvalidHeader));
        }
        let Some(enc) = STANDARD_NO_PAD
            .decode(arg)
            .ok()
            .and_then(|b| <XWing as Kem>::EncappedKey::from_bytes(&b).ok())
        else {
            return Some(Err(DecryptError::InvalidHeader));
        };
        // Anonymous stanzas: authentication failure is expected for another recipient.
        let plaintext = Zeroizing::new(
            hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, XWing>(
                &OpModeR::Base,
                &self.0,
                &enc,
                INFO,
                &stanza.body,
                &[],
            )
            .ok()?,
        );
        Some(Ok(FileKey::init_with_mut(|key| {
            key.copy_from_slice(&plaintext)
        })))
    }

    fn unwrap_stanzas(&self, stanzas: &[Stanza]) -> Option<Result<FileKey, DecryptError>> {
        let hybrid = stanzas.iter().filter(|s| s.tag == TAG).count();
        if hybrid == 0 {
            return None;
        }
        // Check the whole header before trying any key. age may insert one grease stanza.
        if hybrid > MAX_RECIPIENTS
            || stanzas.len() - hybrid > 1
            || stanzas
                .iter()
                .any(|s| s.tag != TAG && !s.tag.ends_with("-grease"))
        {
            return Some(Err(DecryptError::InvalidHeader));
        }
        stanzas.iter().find_map(|s| self.unwrap_stanza(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use age::{Identity as _, Recipient as _};
    use age_core::format::grease_the_joint;

    #[test]
    fn hybrid_key_encodings_and_components_are_validated() {
        let identity = Identity::from_seed(&[91; 32]);
        let public = identity.to_public();
        let address = public.to_string();
        assert_eq!(address.parse::<Recipient>().unwrap().to_string(), address);
        assert!(address.to_uppercase().parse::<Recipient>().is_err());
        let mut bytes = public.0.to_bytes();
        let classic = bytes.last_chunk_mut::<32>().unwrap();
        classic.fill(0);
        let invalid = bech32::encode_lower::<AgeBech32>(PUBLIC_HRP, &bytes).unwrap();
        assert!(invalid.parse::<Recipient>().is_err());
        let mut bytes = public.0.to_bytes();
        bytes[..3].fill(0xff); // ML-KEM public coefficients must be below q.
        let invalid = bech32::encode_lower::<AgeBech32>(PUBLIC_HRP, &bytes).unwrap();
        assert!(invalid.parse::<Recipient>().is_err());
        let encoded = identity.to_secret_string();
        assert_eq!(
            encoded
                .expose_secret()
                .parse::<Identity>()
                .unwrap()
                .to_public()
                .to_string(),
            address
        );
        assert!(
            encoded
                .expose_secret()
                .to_lowercase()
                .parse::<Identity>()
                .is_err()
        );
    }

    #[test]
    fn mixed_headers_fail_even_when_the_first_stanza_opens() {
        let identity = Identity::from_seed(&[28; 32]);
        let file_key = FileKey::init_with_mut(|key| key.fill(17));
        let (mut stanzas, _) = identity.to_public().wrap_file_key(&file_key).unwrap();
        stanzas.push(grease_the_joint());
        assert_eq!(
            identity
                .unwrap_stanzas(&stanzas)
                .unwrap()
                .unwrap()
                .expose_secret(),
            file_key.expose_secret()
        );
        for tag in ["X25519", "scrypt", "unknown"] {
            stanzas[1].tag = tag.to_owned();
            assert!(matches!(
                identity.unwrap_stanzas(&stanzas),
                Some(Err(DecryptError::InvalidHeader))
            ));
        }
        stanzas.truncate(1);
        stanzas[0].body.pop();
        assert!(matches!(
            identity.unwrap_stanzas(&stanzas),
            Some(Err(DecryptError::InvalidHeader))
        ));
    }
}
