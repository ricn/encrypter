//! Recovery profile and root-authorized, single-device membership records.
#[cfg(feature = "guest-candidate")]
pub mod guest;
mod membership;
mod policy;
pub mod renewal;
pub use policy::CompanyPolicy;
pub mod recipient;
mod recovery;
pub mod signed;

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
