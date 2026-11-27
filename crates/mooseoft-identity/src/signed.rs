//! The offline profile uses fixed CBOR arrays and untagged, attached COSE_Sign1.
use anyhow::{Result, ensure};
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
        let record = CoseSign1::from_slice(bytes)?;
        ensure!(
            record.protected.original_data.as_deref() == Some(&[0xa1, 1, 0x32])
                && record.unprotected.is_empty()
                && record.signature.len() == 64
                && record.payload.is_some()
                && record.clone().to_vec()? == bytes,
            "unsupported COSE profile"
        );
        Ok(Self(record))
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
}
