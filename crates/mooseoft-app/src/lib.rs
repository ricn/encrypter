//! Offline workflows shared by the CLI and desktop app.
#[cfg(not(target_family = "wasm"))]
pub mod about;
#[cfg(not(target_family = "wasm"))]
mod contacts;
#[cfg(not(target_family = "wasm"))]
mod files;
#[cfg(feature = "guest-candidate")]
pub mod guest;
#[cfg(not(target_family = "wasm"))]
mod space;
#[cfg(not(target_family = "wasm"))]
pub use space::FileOperation;
#[cfg(not(target_family = "wasm"))]
mod local_format;
#[cfg(not(target_family = "wasm"))]
mod profile;
#[cfg(not(target_family = "wasm"))]
pub mod provision;
#[cfg(all(feature = "test-support", not(target_family = "wasm")))]
pub mod test_support;
#[cfg(not(target_family = "wasm"))]
pub use contacts::*;
#[cfg(not(target_family = "wasm"))]
pub use files::*;
#[cfg(not(target_family = "wasm"))]
pub use local_format::UnsupportedLocalFormat;
pub use mooseoft_identity::{
    CURRENT_PAPER_VERSION, Card, CompanyPolicy, Device, Recovery, check_name, new_phrase,
    parse_fingerprint, parse_phrase,
};
#[cfg(not(any(target_os = "linux", target_os = "macos", target_family = "wasm")))]
pub use mooseoft_platform::default_home;
#[cfg(not(target_family = "wasm"))]
pub use mooseoft_platform::{bounded_read, publish};
#[cfg(not(target_family = "wasm"))]
pub use profile::*;
pub use secrecy::SecretString;

use anyhow::Result;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(target_family = "wasm"))]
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

#[cfg(all(test, not(target_family = "wasm")))]
mod managed_tests;
