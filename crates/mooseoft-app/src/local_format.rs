//! Stable JSON envelope for local files. Each family selects its own schema.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub(crate) struct LocalFormat {
    name: &'static str,
    version: u64,
}

pub(crate) const PROFILE_V1: LocalFormat = LocalFormat {
    name: "mooseoft.profile",
    version: 1,
};
pub(crate) const MANAGED_PROFILE_V2: LocalFormat = LocalFormat {
    name: "mooseoft.profile",
    version: 2,
};
pub(crate) const CONTACT_BOOK_V1: LocalFormat = LocalFormat {
    name: "mooseoft.contact-book",
    version: 1,
};

#[derive(Debug, thiserror::Error)]
pub enum UnsupportedLocalFormat {
    #[error("Unsupported {family} version {version}. Open it with a compatible Mooseoft release.")]
    Version { family: &'static str, version: u64 },
    #[error("This is an experimental profile. Open it with the build that created it.")]
    PrototypeProfile,
    #[error("Unrecognized {0} format. Open it with the build that created it.")]
    Unrecognized(&'static str),
}

// Read the discriminator without deserializing data using the current schema.
#[derive(Deserialize)]
struct Header<'a> {
    format: Option<&'a str>,
    version: Option<u64>,
}

// Recognize the retired storage layout for inventory only. Its fields never
// provide a display name, an active identity or any trust decision.
#[derive(Deserialize)]
struct PrototypeProfile {
    evidence: String,
    #[serde(rename = "credentials")]
    _credentials: serde::de::IgnoredAny,
    #[serde(rename = "sealed_reading_key")]
    _sealed_reading_key: serde::de::IgnoredAny,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a, T> {
    format: &'a str,
    version: u64,
    data: T,
}

impl LocalFormat {
    /// Identify retired profiles for inventory only. An unexpected field on
    /// current membership evidence must still be reported as a profile error.
    pub fn is_retired_profile(&self, bytes: &[u8], version: u64) -> bool {
        let Ok(profile) = self.decode_version::<PrototypeProfile>(bytes, version) else {
            return false;
        };
        let Ok(evidence) = hex::decode(profile.evidence) else {
            return false;
        };
        mooseoft_identity::signed::Signed::parse(&evidence).is_ok_and(|record| {
            matches!(
                record.record_type(),
                Ok("mooseoft.membership.v1" | "mooseoft.membership.mlkem1024.v1")
            )
        })
    }

    pub fn encode<T: Serialize>(&self, data: &T) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&Envelope {
            format: self.name,
            version: self.version,
            data,
        })?)
    }

    pub fn read_version(&self, bytes: &[u8]) -> Result<u64> {
        let header: Header = serde_json::from_slice(bytes)?;
        if self.name == PROFILE_V1.name
            && header.format.is_none()
            && header.version.is_some()
            && serde_json::from_slice::<PrototypeProfile>(bytes).is_ok()
        {
            return Err(UnsupportedLocalFormat::PrototypeProfile.into());
        }
        ensure!(
            header.format == Some(self.name),
            UnsupportedLocalFormat::Unrecognized(self.name)
        );
        header.version.context("missing Mooseoft format version")
    }

    pub fn decode<T: DeserializeOwned>(&self, bytes: &[u8]) -> Result<T> {
        self.decode_version(bytes, self.read_version(bytes)?)
    }

    pub fn decode_version<T: DeserializeOwned>(&self, bytes: &[u8], version: u64) -> Result<T> {
        ensure!(
            version == self.version,
            UnsupportedLocalFormat::Version {
                family: self.name,
                version
            }
        );
        Ok(serde_json::from_slice::<Envelope<T>>(bytes)?.data)
    }
}
