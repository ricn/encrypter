//! Offline workflows shared by the CLI and desktop app.
pub mod about;
mod contacts;
mod files;
mod space;
pub use space::FileOperation;
mod local_format;
mod profile;
pub mod provision;
#[cfg(feature = "test-support")]
pub mod test_support;
pub use contacts::*;
pub use files::*;
pub use local_format::UnsupportedLocalFormat;
pub use mooseoft_identity::{
    CURRENT_PAPER_VERSION, Card, CompanyPolicy, Device, Recovery, check_name, new_phrase,
    parse_fingerprint, parse_phrase,
};
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub use mooseoft_platform::default_home;
pub use mooseoft_platform::{bounded_read, publish};
pub use profile::*;
pub use secrecy::SecretString;

use anyhow::Result;
use std::time::{SystemTime, UNIX_EPOCH};

/// Read a contact card or company policy within the signed format's wire limit.
pub fn read_signed_record(input: impl std::io::Read) -> Result<Vec<u8>> {
    bounded_read(input, mooseoft_identity::signed::MAX_RECORD)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {static CLOCK:std::cell::Cell<Option<u64>>=const{std::cell::Cell::new(None)};}

pub fn now() -> Result<u64> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(value) = CLOCK.get() {
        return Ok(value);
    }
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[cfg(test)]
mod managed_tests;
