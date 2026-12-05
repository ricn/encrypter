//! Offline workflows shared by the CLI and desktop app.
pub mod about;
mod contacts;
mod files;
mod profile;
pub use age::{Identity as AgeIdentity, secrecy::SecretString};
pub use contacts::*;
pub use files::*;
pub use mooseoft_identity::{
    Card, Device, LegacyMembership, Recovery, check_name, hybrid, new_phrase, parse_fingerprint,
    parse_phrase, x25519,
};
pub use mooseoft_platform::{bounded_read, default_home, publish};
pub use profile::*;

use anyhow::Result;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
