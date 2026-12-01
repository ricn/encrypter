use crate::{Recovery, SigningKey, check_hex, check_name, digest, fingerprint, hybrid, signed};
use age::secrecy::ExposeSecret;
use anyhow::{Result, ensure};
use ed25519_dalek::VerifyingKey;
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};
use std::collections::HashSet;
use zeroize::{Zeroize, ZeroizeOnDrop};

const MEMBERSHIP: &str = "mooseoft.membership.v1";

#[derive(Clone, Serialize_tuple, Deserialize_tuple)]
pub struct Membership {
    kind: String,
    pub name: String,
    root: String,
    pub generation: String,
    pub recovery: String,
    pub reading: String,
    pub signing: String,
    management: String,
    wrapping: String,
    endpoint: String,
}

#[derive(Clone)]
pub struct Card {
    state: Membership,
    evidence: Vec<u8>,
    fingerprint: String,
    head: String,
}

#[derive(Debug, thiserror::Error)]
#[error("{name} uses the older X25519 identity format, which predates post-quantum protection")]
pub struct LegacyMembership {
    pub name: String,
    pub fingerprint: String,
}

impl Card {
    pub fn verify(evidence: &[u8]) -> Result<Self> {
        let record = signed::Signed::parse(evidence)?;
        let state: Membership = record.payload()?;
        ensure!(state.kind == MEMBERSHIP, "unsupported membership record");
        let root = check_hex(&state.root)?;
        record.verify(&VerifyingKey::from_bytes(&root)?)?;
        check_name(&state.name)?;
        check_hex::<16>(&state.generation)?;
        let mut keys = HashSet::from([root]);
        for key in [&state.signing, &state.management, &state.endpoint] {
            let raw = check_hex(key)?;
            ensure!(
                keys.insert(raw) && !VerifyingKey::from_bytes(&raw)?.is_weak(),
                "invalid device key"
            );
        }
        let mut recipients = HashSet::new();
        let addresses = [&state.reading, &state.recovery, &state.wrapping];
        for addr in addresses {
            if let Err(error) = addr.parse::<hybrid::Recipient>() {
                // Recognize a signed, all-classic record only for diagnostics.
                if addresses
                    .iter()
                    .all(|a| crate::recipient_bytes(a).is_ok_and(|key| keys.insert(key)))
                {
                    return Err(LegacyMembership {
                        name: state.name,
                        fingerprint: fingerprint(&root),
                    }
                    .into());
                }
                return Err(anyhow::Error::msg(error));
            }
            ensure!(recipients.insert(addr), "repeated membership key");
        }
        Ok(Self {
            state,
            evidence: evidence.to_vec(),
            fingerprint: fingerprint(&root),
            head: digest(evidence),
        })
    }

    pub fn state(&self) -> &Membership {
        &self.state
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn head(&self) -> &str {
        &self.head
    }
    pub fn evidence(&self) -> &[u8] {
        &self.evidence
    }
    pub fn signer(&self) -> Result<VerifyingKey> {
        Ok(VerifyingKey::from_bytes(&check_hex(&self.state.signing)?)?)
    }
}

// Only operational credentials have a serialization path. Recovery has none.
#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    signing: [u8; 32],
    management: [u8; 32],
    wrapping: String,
    endpoint: [u8; 32],
}

pub struct Device {
    credentials: Credentials,
    reading: hybrid::Identity,
}

impl Credentials {
    fn wrapping(&self) -> Result<hybrid::Identity> {
        self.wrapping.parse().map_err(anyhow::Error::msg)
    }

    pub fn open(self, sealed_reading_key: &[u8], card: &Card) -> Result<Device> {
        ensure!(
            sealed_reading_key.len() <= 4096,
            "oversized reading-key record"
        );
        let bytes = zeroize::Zeroizing::new(age::decrypt(&self.wrapping()?, sealed_reading_key)?);
        let reading = std::str::from_utf8(&bytes)?
            .parse()
            .map_err(anyhow::Error::msg)?;
        let device = Device {
            credentials: self,
            reading,
        };
        device.validate(card)?;
        Ok(device)
    }
}

impl Device {
    pub fn enroll(owner: &Recovery, name: &str) -> Result<(Self, Card)> {
        check_name(name)?;
        let mut generation = [0u8; 16];
        OsRng.try_fill_bytes(&mut generation)?;
        let credentials = Credentials {
            signing: SigningKey::generate(&mut OsRng).to_bytes(),
            management: SigningKey::generate(&mut OsRng).to_bytes(),
            wrapping: hybrid::Identity::generate()?
                .to_secret_string()
                .expose_secret()
                .to_owned(),
            endpoint: SigningKey::generate(&mut OsRng).to_bytes(),
        };
        let device = Self {
            credentials,
            reading: hybrid::Identity::generate()?,
        };
        let state = Membership {
            kind: MEMBERSHIP.into(),
            name: name.into(),
            root: public(&owner.root),
            generation: hex::encode(generation),
            recovery: owner.reading.to_public().to_string(),
            reading: device.reading().to_public().to_string(),
            signing: public(&device.signer()),
            management: public(&SigningKey::from_bytes(&device.credentials.management)),
            wrapping: device.credentials.wrapping()?.to_public().to_string(),
            endpoint: public(&SigningKey::from_bytes(&device.credentials.endpoint)),
        };
        let card = Card::verify(&signed::sign(&state, &owner.root)?)?;
        Ok((device, card))
    }

    pub fn signer(&self) -> SigningKey {
        SigningKey::from_bytes(&self.credentials.signing)
    }

    pub fn reading(&self) -> hybrid::Identity {
        self.reading.clone()
    }

    pub fn credentials(&self) -> &Credentials {
        &self.credentials
    }

    pub fn seal_reading_key(&self) -> Result<Vec<u8>> {
        Ok(age::encrypt(
            &self.credentials.wrapping()?.to_public(),
            self.reading.to_secret_string().expose_secret().as_bytes(),
        )?)
    }

    pub fn validate(&self, card: &Card) -> Result<()> {
        ensure!(
            public(&self.signer()) == card.state.signing
                && self.reading.to_public().to_string() == card.state.reading
                && public(&SigningKey::from_bytes(&self.credentials.management))
                    == card.state.management
                && public(&SigningKey::from_bytes(&self.credentials.endpoint))
                    == card.state.endpoint
                && self.credentials.wrapping()?.to_public().to_string() == card.state.wrapping,
            "device credentials do not match membership"
        );
        Ok(())
    }
}

fn public(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().as_bytes())
}
