//! Recovery profile and root-authorized, single-device membership records.
pub mod hybrid;
mod membership;
mod policy;
pub use policy::CompanyPolicy;
pub mod recipient;
mod recovery;
pub mod signed;

pub use age::x25519;
use aws_lc_rs::signature::{ML_DSA_87_SIGNING, PqdsaKeyPair};

fn signing_key(seed: &[u8; 32]) -> Result<PqdsaKeyPair> {
    Ok(PqdsaKeyPair::from_seed(&ML_DSA_87_SIGNING, seed)?)
}
pub use membership::*;
pub use recovery::*;

use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn check_hex<const N: usize>(value: &str) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    hex::decode_to_slice(value, &mut bytes)?;
    ensure!(
        hex::encode(bytes) == value,
        "noncanonical hexadecimal identifier"
    );
    Ok(bytes)
}

/// Parse a human-entered root fingerprint. Wire identifiers remain strictly canonical.
pub fn parse_fingerprint(input: &str) -> Result<String> {
    let id = input
        .split_ascii_whitespace()
        .collect::<String>()
        .to_ascii_lowercase();
    check_hex::<32>(&id)
        .map_err(|_| anyhow::anyhow!("expected a full 64-digit hexadecimal fingerprint"))?;
    Ok(id)
}

pub fn check_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.trim() == name
            && name.len() <= 128
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " -_.'".contains(c)),
        "invalid identity or contact name"
    );
    Ok(())
}

fn validate_coordinate(point: &[u8; 32]) -> Result<()> {
    // age includes the exact recipient bytes in its key derivation. Require a
    // unique little-endian field encoding (u < 2^255 - 19) for each coordinate.
    const FIELD_MODULUS: [u8; 32] = {
        let mut p = [0xff; 32];
        p[0] = 0xed;
        p[31] = 0x7f;
        p
    };
    ensure!(
        point.iter().rev().cmp(FIELD_MODULUS.iter().rev()).is_lt(),
        "noncanonical X25519 public coordinate"
    );
    // A fixed, public scalar suffices to reject non-contributory points.
    ensure!(
        x25519_dalek::x25519([42; 32], *point) != [0; 32],
        "invalid low-order X25519 public key"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_coordinates_must_be_canonical_and_contributory() -> Result<()> {
        let mut base = [0; 32];
        base[0] = 9;
        validate_coordinate(&base)?;
        let mut high_bit = base;
        high_bit[31] = 0x80;
        let mut modulus = [0xff; 32];
        modulus[0] = 0xed;
        modulus[31] = 0x7f;
        let mut above = modulus;
        above[0] += 9;
        for point in [high_bit, modulus, above] {
            assert_eq!(
                validate_coordinate(&point).unwrap_err().to_string(),
                "noncanonical X25519 public coordinate"
            );
        }
        assert!(validate_coordinate(&[0; 32]).is_err());
        Ok(())
    }
}
