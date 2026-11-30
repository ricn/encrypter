//! The offline profile uses fixed CBOR arrays and untagged, attached COSE_Sign1.
use anyhow::{Context, Result, ensure};
use coset::{CborSerializable, CoseSign1, CoseSign1Builder, HeaderBuilder, iana};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Serialize, de::DeserializeOwned};

pub const MAX_RECORD: usize = 64 * 1024;

pub fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes)?;
    ensure!(bytes.len() <= MAX_RECORD, "record too large");
    Ok(bytes)
}

pub fn decode<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Result<T> {
    ensure!(bytes.len() <= MAX_RECORD, "record too large");
    let value = ciborium::from_reader(bytes)?;
    ensure!(encode(&value)? == bytes, "unexpected or noncanonical CBOR");
    Ok(value)
}

pub fn sign(payload: &impl Serialize, key: &SigningKey) -> Result<Vec<u8>> {
    let protected = HeaderBuilder::new()
        .algorithm(iana::Algorithm::Ed25519)
        .build();
    let record = CoseSign1Builder::new()
        .protected(protected)
        .payload(encode(payload)?)
        .create_signature(&[], |data| key.sign(data).to_bytes().to_vec())
        .build()
        .to_vec()?;
    ensure!(record.len() <= MAX_RECORD, "signed record too large");
    Ok(record)
}

pub struct Signed(CoseSign1);

impl Signed {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MAX_RECORD, "signed record too large");
        // The v1 envelope has no variable headers. Check its shape before COSE
        // can interpret any input as a nested header or countersignature.
        let fields = bytes
            .strip_prefix(&[0x84, 0x43, 0xa1, 0x01, 0x32, 0xa0])
            .context("unsupported COSE headers")?;
        let (payload, signature) = fields
            .split_last_chunk::<66>()
            .context("truncated COSE record")?;
        ensure!(
            signature.starts_with(&[0x58, 64]),
            "invalid COSE signature field"
        );
        // Only these three definite byte-string lengths fit within MAX_RECORD.
        let canonical = match payload {
            [tag @ 0x40..=0x57, data @ ..] => data.len() == usize::from(tag - 0x40),
            [0x58, n, data @ ..] => *n >= 24 && data.len() == usize::from(*n),
            [0x59, hi, lo, data @ ..] => {
                let n = u16::from_be_bytes([*hi, *lo]);
                n >= 256 && data.len() == usize::from(n)
            }
            _ => false,
        };
        ensure!(canonical, "invalid COSE payload field");
        Ok(Self(CoseSign1::from_slice(bytes)?))
    }

    pub fn payload<T: DeserializeOwned + Serialize>(&self) -> Result<T> {
        decode(self.0.payload.as_deref().expect("attached payload"))
    }

    pub fn verify(&self, key: &VerifyingKey) -> Result<()> {
        self.0.verify_signature(&[], |sig, data| {
            key.verify_strict(data, &Signature::from_slice(sig)?)
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_alternate_algorithms_noncanonical_encoding_and_trailing_data() -> Result<()> {
        let signed = sign(&("test.v1", 1), &SigningKey::from_bytes(&[7; 32]))?;
        assert_eq!(signed[..6], [0x84, 0x43, 0xa1, 1, 0x32, 0xa0]);
        let mut changed = signed.clone();
        changed[4] = 0x27; // Generic EdDSA is outside this profile.
        assert!(Signed::parse(&changed).is_err());
        let mut changed = signed.clone();
        changed.push(0);
        assert!(Signed::parse(&changed).is_err());
        assert!(decode::<u8>(&[0x18, 1]).is_err());
        assert!(decode::<u8>(&[1, 1]).is_err());
        Ok(())
    }

    #[test]
    fn fixed_envelope_accepts_canonical_lengths_and_rejects_other_field_shapes() -> Result<()> {
        let key = SigningKey::from_bytes(&[11; 32]);
        for length in [0, 22, 23, 253, 254, MAX_RECORD - 78] {
            let payload = "x".repeat(length);
            let bytes = sign(&payload, &key)?;
            let record = Signed::parse(&bytes)?;
            record.verify(&key.verifying_key())?;
            assert_eq!(record.payload::<String>()?, payload);
        }
        let valid = sign(&0u8, &key)?;
        for (offset, byte, expected) in [
            (5, 0xa1, "unsupported COSE headers"),
            (6, 0x81, "invalid COSE payload field"),
            (6, 0x42, "invalid COSE payload field"),
            (8, 0x98, "invalid COSE signature field"),
            (9, 63, "invalid COSE signature field"),
        ] {
            let mut changed = valid.clone();
            changed[offset] = byte;
            assert_eq!(Signed::parse(&changed).err().unwrap().to_string(), expected);
        }
        let mut longer = valid;
        longer.splice(6..7, [0x58, 1]);
        assert!(Signed::parse(&longer).is_err());
        Ok(())
    }
}
