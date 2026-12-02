use crate::{Recovery, check_hex, check_name, digest, fingerprint, hybrid, signed, signing_key};
use age::secrecy::ExposeSecret;
use anyhow::{Result, ensure};
use aws_lc_rs::signature::{KeyPair, PqdsaKeyPair};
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
    #[serde(with = "serde_bytes")]
    root: Vec<u8>,
    pub generation: String,
    pub recovery: String,
    pub reading: String,
    #[serde(with = "serde_bytes")]
    signing: Vec<u8>,
    #[serde(with = "serde_bytes")]
    management: Vec<u8>,
    wrapping: String,
    #[serde(with = "serde_bytes")]
    endpoint: Vec<u8>,
}

#[derive(Clone)]
pub struct Card {
    state: Membership,
    evidence: Vec<u8>,
    fingerprint: String,
    head: String,
}

const REPLACEMENT: &str = "mooseoft.device-replacement.v1";

#[derive(Serialize_tuple, Deserialize_tuple)]
struct Replacement {
    kind: String,
    retired_head: String,
    replacement_head: String,
}

impl Recovery {
    pub fn authorize_replacement(&self, retired_head: &str, replacement: &Card) -> Result<Vec<u8>> {
        ensure!(
            self.fingerprint() == replacement.fingerprint(),
            "paper identity differs from replacement"
        );
        let retired_head = crate::parse_fingerprint(retired_head)?;
        ensure!(
            retired_head != replacement.head(),
            "choose the lost device code"
        );
        signed::sign(
            &Replacement {
                kind: REPLACEMENT.into(),
                retired_head,
                replacement_head: replacement.head().into(),
            },
            &self.root,
        )
    }
}

impl Card {
    pub fn verify(evidence: &[u8]) -> Result<Self> {
        let record = signed::Signed::parse(evidence)?;
        let state: Membership = record.payload_for(&[MEMBERSHIP])?;
        record.verify(&state.root)?;
        check_name(&state.name)?;
        check_hex::<16>(&state.generation)?;
        let mut keys = HashSet::from([&state.root]);
        for key in [&state.signing, &state.management, &state.endpoint] {
            signed::public_key(key)?;
            ensure!(keys.insert(key), "repeated device key");
        }
        let mut recipients = HashSet::new();
        for addr in [&state.reading, &state.recovery, &state.wrapping] {
            addr.parse::<hybrid::Recipient>()
                .map_err(anyhow::Error::msg)?;
            ensure!(recipients.insert(addr), "repeated membership key");
        }
        let fingerprint = fingerprint(&state.root);
        Ok(Self {
            state,
            evidence: evidence.to_vec(),
            fingerprint,
            head: digest(evidence),
        })
    }

    pub fn replaced_device(&self, proof: &[u8]) -> Result<String> {
        let signed = signed::Signed::parse(proof)?;
        signed.verify(&self.state.root)?;
        let replacement: Replacement = signed.payload_for(&[REPLACEMENT])?;
        check_hex::<32>(&replacement.retired_head)?;
        ensure!(
            replacement.replacement_head == self.head && replacement.retired_head != self.head,
            "replacement notice refers to a different device"
        );
        Ok(replacement.retired_head)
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
    pub fn signing_device_id(&self) -> String {
        digest(&self.state.signing)
    }
    pub fn signing_public_key(&self) -> &[u8] {
        &self.state.signing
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
        let random_seed = || -> Result<[u8; 32]> {
            let mut seed = [0; 32];
            OsRng.try_fill_bytes(&mut seed)?;
            Ok(seed)
        };
        let credentials = Credentials {
            signing: random_seed()?,
            management: random_seed()?,
            wrapping: hybrid::Identity::generate()?
                .to_secret_string()
                .expose_secret()
                .to_owned(),
            endpoint: random_seed()?,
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
            signing: public(&device.signer()?),
            management: public(&signing_key(&device.credentials.management)?),
            wrapping: device.credentials.wrapping()?.to_public().to_string(),
            endpoint: public(&signing_key(&device.credentials.endpoint)?),
        };
        let card = Card::verify(&signed::sign(&state, &owner.root)?)?;
        Ok((device, card))
    }

    pub fn signer(&self) -> Result<PqdsaKeyPair> {
        signing_key(&self.credentials.signing)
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
            public(&self.signer()?) == card.state.signing
                && self.reading.to_public().to_string() == card.state.reading
                && public(&signing_key(&self.credentials.management)?) == card.state.management
                && public(&signing_key(&self.credentials.endpoint)?) == card.state.endpoint
                && self.credentials.wrapping()?.to_public().to_string() == card.state.wrapping,
            "device credentials do not match membership"
        );
        Ok(())
    }
}

fn public(key: &PqdsaKeyPair) -> Vec<u8> {
    key.public_key().as_ref().to_vec()
}
