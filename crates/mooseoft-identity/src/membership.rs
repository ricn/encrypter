use crate::{Recovery, check_hex, check_name, digest, fingerprint, recipient, signed, signing_key};
use anyhow::{Result, ensure};
use aws_lc_rs::signature::{KeyPair, PqdsaKeyPair};
use rand::{TryRng, rngs::SysRng};
use serde::{Deserialize, Serialize};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};
use std::collections::HashSet;
use zeroize::{Zeroize, ZeroizeOnDrop};

const MEMBERSHIP: &str = "mooseoft.membership.mlkem1024.v2";

#[derive(Clone, Serialize_tuple, Deserialize_tuple)]
pub struct Membership {
    pub name: String,
    #[serde(with = "serde_bytes")]
    root: Vec<u8>,
    pub generation: String,
    #[serde(with = "serde_bytes")]
    signing: Vec<u8>,
    #[serde(with = "serde_bytes")]
    management: Vec<u8>,
    #[serde(with = "serde_bytes")]
    endpoint: Vec<u8>,
}

#[derive(Clone)]
pub struct Card {
    state: Membership,
    signed_keys: [recipient::Recipient; 2],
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
        Self::verify_record(evidence, signed::Signed::parse(evidence)?)
    }

    #[cfg(feature = "guest-candidate")]
    pub fn verify_guest_membership(evidence: &[u8]) -> Result<Self> {
        let record = signed::Signed::parse(evidence)?;
        record.check_guest_shape(true)?;
        Self::verify_record(evidence, record)
    }

    fn verify_record(evidence: &[u8], record: signed::Signed) -> Result<Self> {
        let (_, state, daily, paper): (
            String,
            Membership,
            serde_bytes::ByteBuf,
            serde_bytes::ByteBuf,
        ) = record.payload_for(&[MEMBERSHIP])?;
        record.verify(&state.root)?;
        check_name(&state.name)?;
        check_hex::<16>(&state.generation)?;
        let mut keys = HashSet::from([&state.root]);
        for key in [&state.signing, &state.management, &state.endpoint] {
            signed::public_key(key)?;
            ensure!(keys.insert(key), "repeated device key");
        }
        ensure!(daily != paper, "repeated signed-file recipient");
        let signed_keys = [
            recipient::Recipient::from_bytes(&daily)?,
            recipient::Recipient::from_bytes(&paper)?,
        ];
        let fingerprint = fingerprint(&state.root);
        Ok(Self {
            signed_keys,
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

    /// Daily and paper keys authenticated by the root, in that order.
    pub fn signed_keys(&self) -> &[recipient::Recipient; 2] {
        &self.signed_keys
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
    endpoint: [u8; 32],
    signed_reading: [u8; 32],
}

pub struct Device {
    credentials: Credentials,
}

impl Credentials {
    pub fn open(self, card: &Card) -> Result<Device> {
        let device = Device { credentials: self };
        device.validate(card)?;
        Ok(device)
    }
}

impl Device {
    pub fn enroll(owner: &Recovery, name: &str) -> Result<(Self, Card)> {
        check_name(name)?;
        let mut generation = [0u8; 16];
        SysRng.try_fill_bytes(&mut generation)?;
        let random_seed = || -> Result<[u8; 32]> {
            let mut seed = [0; 32];
            SysRng.try_fill_bytes(&mut seed)?;
            Ok(seed)
        };
        let credentials = Credentials {
            signed_reading: random_seed()?,
            signing: random_seed()?,
            management: random_seed()?,
            endpoint: random_seed()?,
        };
        let device = Self { credentials };
        let state = Membership {
            name: name.into(),
            root: public(&owner.root),
            generation: hex::encode(generation),
            signing: public(&device.signer()?),
            management: public(&signing_key(&device.credentials.management)?),
            endpoint: public(&signing_key(&device.credentials.endpoint)?),
        };
        let membership = (
            MEMBERSHIP,
            state,
            serde_bytes::ByteBuf::from(device.signed_reading().to_public().bytes()),
            serde_bytes::ByteBuf::from(owner.signed_reading.to_public().bytes()),
        );
        let card = Card::verify(&signed::sign(&membership, &owner.root)?)?;
        Ok((device, card))
    }

    pub fn signer(&self) -> Result<PqdsaKeyPair> {
        signing_key(&self.credentials.signing)
    }

    pub fn signed_reading(&self) -> recipient::Identity {
        recipient::Identity::from_seed(&self.credentials.signed_reading)
    }

    pub fn credentials(&self) -> &Credentials {
        &self.credentials
    }

    pub fn validate(&self, card: &Card) -> Result<()> {
        ensure!(
            self.signed_reading().to_public() == card.signed_keys[0],
            "signed-file credentials do not match membership"
        );
        ensure!(
            public(&self.signer()?) == card.state.signing
                && public(&signing_key(&self.credentials.management)?) == card.state.management
                && public(&signing_key(&self.credentials.endpoint)?) == card.state.endpoint,
            "device credentials do not match membership"
        );
        Ok(())
    }
}

fn public(key: &PqdsaKeyPair) -> Vec<u8> {
    key.public_key().as_ref().to_vec()
}
