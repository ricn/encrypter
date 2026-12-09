//! Offline authorization of a company recovery identity by a pinned signing root.
use crate::{Card, Recovery, check_hex, check_name, digest, fingerprint, signed};
use anyhow::{Result, ensure};
use aws_lc_rs::signature::KeyPair;
use serde_tuple::{Deserialize_tuple, Serialize_tuple};

const KIND: &str = "mooseoft.company-recovery.v1";

#[derive(Serialize_tuple, Deserialize_tuple)]
struct Record {
    kind: String,
    #[serde(with = "serde_bytes")]
    issuer_key: Vec<u8>,
    revision: u64,
    recipient: String,
    recovery_digest: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanyPolicy {
    pub issuer: String,
    pub revision: u64,
    pub recipient: String,
    pub name: String,
    recovery_digest: String,
}

impl Recovery {
    pub fn sign_company_policy(&self, recipient: &Card, revision: u64) -> Result<Vec<u8>> {
        ensure!(revision > 0, "policy revision must be positive");
        signed::sign(
            &Record {
                kind: KIND.into(),
                issuer_key: self.root.public_key().as_ref().into(),
                revision,
                recipient: recipient.fingerprint().into(),
                recovery_digest: digest(&recipient.signed_keys()[1].bytes()),
                name: recipient.state().name.clone(),
            },
            &self.root,
        )
    }
}

impl CompanyPolicy {
    /// Verify the signed record and match its signer to an independently trusted fingerprint.
    pub fn verify_authority(bytes: &[u8], authority: &str) -> Result<Self> {
        let policy = Self::verify(bytes)?;
        ensure!(
            policy.issuer == crate::parse_fingerprint(authority)?,
            "policy signer differs from the independently supplied authority fingerprint"
        );
        Ok(policy)
    }

    pub fn verify(bytes: &[u8]) -> Result<Self> {
        let signed = signed::Signed::parse(bytes)?;
        let record: Record = signed.payload_for(&[KIND])?;
        signed.verify(&record.issuer_key)?;
        ensure!(record.revision > 0, "invalid company policy revision");
        check_hex::<32>(&record.recipient)?;
        check_hex::<32>(&record.recovery_digest)?;
        check_name(&record.name)?;
        Ok(Self {
            issuer: fingerprint(&record.issuer_key),
            revision: record.revision,
            recipient: record.recipient,
            recovery_digest: record.recovery_digest,
            name: record.name,
        })
    }

    pub fn check_recipient(&self, card: &Card) -> Result<()> {
        ensure!(
            card.fingerprint() == self.recipient
                && digest(&card.signed_keys()[1].bytes()) == self.recovery_digest,
            "company recovery credentials differ from the signed policy"
        );
        Ok(())
    }
}
