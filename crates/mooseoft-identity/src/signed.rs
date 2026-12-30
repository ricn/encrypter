//! The offline profile uses fixed CBOR arrays and untagged, attached COSE_Sign1.
use anyhow::{Context, Result, ensure};
use aws_lc_rs::signature::{ML_DSA_87, ML_DSA_87_SIGNING, ParsedPublicKey, PqdsaKeyPair};
use ciborium_ll::{Decoder, Header};
use coset::{CborSerializable, CoseSign1, CoseSign1Builder, HeaderBuilder, iana};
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

pub(crate) fn public_key(raw: &[u8]) -> Result<ParsedPublicKey> {
    ensure!(raw.len() == 2592, "invalid ML-DSA-87 public key length");
    Ok(ParsedPublicKey::new(&ML_DSA_87, raw)?)
}

pub fn sign(payload: &impl Serialize, key: &PqdsaKeyPair) -> Result<Vec<u8>> {
    let protected = HeaderBuilder::new()
        .algorithm(iana::Algorithm::ML_DSA_87)
        .build();
    let record = CoseSign1Builder::new()
        .protected(protected)
        .payload(encode(payload)?)
        .try_create_signature(&[], |data| -> Result<_> {
            let mut signature = vec![0; ML_DSA_87_SIGNING.signature_len()];
            ensure!(
                key.sign(data, &mut signature)? == signature.len(),
                "wrong signing algorithm"
            );
            Ok(signature)
        })?
        .build()
        .to_vec()?;
    ensure!(record.len() <= MAX_RECORD, "signed record too large");
    Ok(record)
}

pub struct Signed(CoseSign1);

impl Signed {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let record = parse_mldsa87(bytes)?;
        Ok(Self(record))
    }

    /// The signed type/version precedes all version-specific fields. Read only the
    /// two CBOR headers and the identifier before choosing a payload schema.
    pub fn record_type(&self) -> Result<&str> {
        let payload = self.0.payload.as_deref().expect("attached payload");
        let mut reader = Decoder::from(payload);
        ensure!(
            matches!(reader.pull(), Ok(Header::Array(Some(n))) if n > 0),
            "invalid signed record array"
        );
        let Ok(Header::Text(Some(len))) = reader.pull() else {
            anyhow::bail!("missing signed record type")
        };
        ensure!((1..=64).contains(&len), "invalid signed record type length");
        let start = reader.offset();
        let kind = std::str::from_utf8(
            payload
                .get(start..start + len)
                .context("truncated signed record type")?,
        )?;
        ensure!(
            kind.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'),
            "invalid signed record type"
        );
        Ok(kind)
    }

    /// Bound candidate arrays and strings before Serde visits them. The typed
    /// decoder and canonical round trip still enforce exact types and lengths.
    #[cfg(feature = "guest-candidate")]
    pub fn check_guest_shape(&self, membership: bool) -> Result<()> {
        fn item(input: &mut &[u8], widths: &[usize], max_bytes: usize) -> Result<()> {
            let mut reader = Decoder::from(*input);
            let header = reader.pull().map_err(|_| anyhow::anyhow!("invalid CBOR"))?;
            *input = &input[reader.offset()..];
            match header {
                Header::Array(Some(n)) if widths.first().is_some_and(|&limit| n <= limit) => {
                    for _ in 0..n {
                        item(input, &widths[1..], max_bytes)?;
                    }
                }
                Header::Text(Some(n @ 1..=255)) | Header::Bytes(Some(n)) if n <= max_bytes => {
                    *input = input.get(n..).context("truncated CBOR string")?;
                }
                Header::Positive(_) => {}
                _ => anyhow::bail!("unsupported guest record shape"),
            }
            Ok(())
        }
        let mut bytes = self.0.payload.as_deref().expect("attached payload");
        if membership {
            item(&mut bytes, &[4, 6], 2592)?;
        } else {
            item(&mut bytes, &[10, 3, 5], 255)?;
        }
        ensure!(bytes.is_empty(), "trailing guest record data");
        Ok(())
    }

    pub fn payload_for<T: DeserializeOwned + Serialize>(&self, supported: &[&str]) -> Result<T> {
        let kind = self.record_type()?;
        ensure!(
            supported.contains(&kind),
            "Unsupported Mooseoft signed record type or version: {kind}."
        );
        decode(self.0.payload.as_deref().expect("attached payload"))
    }

    pub fn verify(&self, raw_public_key: &[u8]) -> Result<()> {
        let key = public_key(raw_public_key)?;
        Ok(self
            .0
            .verify_signature(&[], |sig, data| key.verify_sig(data, sig))?)
    }
}

// Screen the flat, bounded wire representation before invoking the general COSE parser.
fn parse_mldsa87(bytes: &[u8]) -> Result<CoseSign1> {
    ensure!(bytes.len() <= MAX_RECORD, "record too large");
    let fields = bytes
        .strip_prefix(&[0x84, 0x44, 0xa1, 0x01, 0x38, 0x31, 0xa0])
        .context("Unsupported Mooseoft signature format or COSE headers.")?;
    const SIGNATURE_HEADER: &[u8] = &[0x59, 0x12, 0x13];
    const SIGNATURE_LEN: usize = 4627;
    let payload_len = fields
        .len()
        .checked_sub(SIGNATURE_HEADER.len() + SIGNATURE_LEN)
        .context("truncated COSE record")?;
    let (payload, signature) = fields.split_at(payload_len);
    ensure!(
        signature.starts_with(SIGNATURE_HEADER),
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
    Ok(CoseSign1::from_slice(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signing_key;
    use aws_lc_rs::signature::KeyPair;

    #[test]
    fn rejects_alternate_algorithms_noncanonical_encoding_and_trailing_data() -> Result<()> {
        let signed = sign(&("test.v1", 1), &signing_key(&[7; 32])?)?;
        assert_eq!(signed[..7], [0x84, 0x44, 0xa1, 1, 0x38, 0x31, 0xa0]);
        let wrong_key = signing_key(&[8; 32])?;
        assert!(
            Signed::parse(&signed)?
                .verify(wrong_key.public_key().as_ref())
                .is_err()
        );
        let mut changed = signed.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        let signer = signing_key(&[7; 32])?;
        assert!(
            Signed::parse(&changed)?
                .verify(signer.public_key().as_ref())
                .is_err()
        );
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
        let key = signing_key(&[11; 32])?;
        for length in [0, 22, 23, 253, 254, MAX_RECORD - 4643] {
            let payload = "x".repeat(length);
            let bytes = sign(&payload, &key)?;
            let record = Signed::parse(&bytes)?;
            record.verify(key.public_key().as_ref())?;
            assert_eq!(
                decode::<String>(record.0.payload.as_deref().unwrap())?,
                payload
            );
        }
        let valid = sign(&0u8, &key)?;
        for (offset, byte, expected) in [
            (
                6,
                0xa1,
                "Unsupported Mooseoft signature format or COSE headers.",
            ),
            (7, 0x81, "invalid COSE payload field"),
            (7, 0x42, "invalid COSE payload field"),
            (9, 0x98, "invalid COSE signature field"),
            (10, 63, "invalid COSE signature field"),
        ] {
            let mut changed = valid.clone();
            changed[offset] = byte;
            assert_eq!(Signed::parse(&changed).err().unwrap().to_string(), expected);
        }
        let mut longer = valid;
        longer.splice(7..8, [0x58, 1]);
        assert!(Signed::parse(&longer).is_err());
        Ok(())
    }
}
