//! Check exact signed roles before exposing metadata or observing sender evidence.
use mooseoft_file::guest::{self, Credential, Evidence, KeyKind, Verified};
pub use mooseoft_identity::guest::GuestKey;
use mooseoft_identity::{Card, Device, Recovery};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Refused {
    #[error("could not open guest attachment")]
    Opening,
    #[error("invalid guest attachment")]
    Integrity,
    #[error("guest reader not authorized")]
    Role,
    #[error("request a guest copy of this signed archive")]
    SignedArchive,
    #[error("unsupported guest attachment")]
    Unsupported,
    #[error("guest attachment exceeds the size limit")]
    Size,
}

impl From<guest::Refused> for Refused {
    fn from(value: guest::Refused) -> Self {
        match value {
            guest::Refused::Audience => Self::Role,
            guest::Refused::Integrity => Self::Integrity,
            guest::Refused::Opening => Self::Opening,
            guest::Refused::SignedArchive => Self::SignedArchive,
            guest::Refused::Unsupported => Self::Unsupported,
            guest::Refused::Size => Self::Size,
        }
    }
}

pub struct Review(Verified);

pub fn review(wire: &[u8], key: &GuestKey) -> Result<Review, Refused> {
    let checked = guest::verify(wire, Credential::Guest(key))?;
    match checked.evidence() {
        Evidence::Guest(binding) if binding.matches(checked.signed_binding()) => {
            Ok(Review(checked))
        }
        _ => Err(Refused::Role),
    }
}

impl Review {
    pub fn name(&self) -> &str {
        self.0.name()
    }
    pub fn length(&self) -> usize {
        self.0.length()
    }
    pub fn signing_name(&self) -> &str {
        &self.0.sender().state().name
    }
    /// Explicit approval consumes this exact result once. Drop to decline.
    pub fn approve(self) -> Zeroizing<Vec<u8>> {
        self.0.into_private_stage()
    }
}

// Role-only checks for interoperability. Native export also requires trust assessment.
pub fn verify_daily(wire: &[u8], device: &Device, card: &Card) -> Result<(), Refused> {
    device.validate(card).map_err(|_| Refused::Role)?;
    let checked = guest::verify(
        wire,
        Credential::Native(&device.signed_reading(), KeyKind::Daily),
    )?;
    verify_native(&checked, card.fingerprint(), Some(card)).map(drop)
}

pub fn verify_paper(wire: &[u8], paper: &Recovery, local: Option<&Card>) -> Result<(), Refused> {
    let checked = guest::verify(
        wire,
        Credential::Native(&paper.signed_reading, KeyKind::Paper),
    )?;
    verify_native(&checked, &paper.fingerprint(), local).map(drop)
}

pub(crate) fn verify_native(
    checked: &Verified,
    root: &str,
    local: Option<&Card>,
) -> Result<bool, Refused> {
    let Evidence::Native {
        kind,
        slot,
        key_digest,
    } = checked.evidence()
    else {
        return Err(Refused::Role);
    };
    let role = checked.native(slot / 2).ok_or(Refused::Role)?;
    if role.root != root || local.is_some_and(|card| card.fingerprint() != root) {
        return Err(Refused::Role);
    }
    let authorized = match (kind, slot % 2) {
        (KeyKind::Daily, 0) => {
            role.daily == *key_digest && local.is_some_and(|card| role.matches(card))
        }
        (KeyKind::Paper, 1) => {
            role.paper == *key_digest
                && local.is_none_or(|card| role.head != card.head() || role.matches(card))
        }
        _ => false,
    };
    authorized
        .then_some(role.roles & 1 != 0)
        .ok_or(Refused::Role)
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn guest_review_cannot_authorize_the_retained_sender() -> anyhow::Result<()> {
    let index: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../testdata/packages/guest-v1/vectors.json"
    ))?;
    let salt = hex::decode(index["salt"].as_str().expect("public fixture salt"))?;
    let key = GuestKey::public_fixture(&salt, "guest/retained-sender");
    let wire = include_bytes!("../../../testdata/packages/guest-v1/retained-sender.mguest");
    let Review(checked) = review(wire, &key)?;
    let sender = checked.sender();
    assert_eq!(
        verify_native(&checked, sender.fingerprint(), Some(sender)),
        Err(Refused::Role)
    );
    Ok(())
}
