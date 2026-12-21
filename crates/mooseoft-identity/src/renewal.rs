//! A pinned IT device approves one specific, independently checked public card.
//! The policy authority and custodian have no implicit power to issue renewals.
use crate::{Card, CompanyPolicy, Device, check_name, digest, signed};
use anyhow::{Result, ensure};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};

const KIND: &str = "mooseoft.company-renewal.v1";
pub const CONFIRMATION_LIFETIME: u64 = 30 * 86400;

#[derive(Serialize_tuple, Deserialize_tuple)]
pub struct Renewal {
    kind: String,
    #[serde(with = "serde_bytes")]
    evidence: Vec<u8>,
    pub organization: String,
    pub authority: String,
    policy_digest: String,
    pub recipient: String,
    pub device: String,
    card_digest: String,
    pub sequence: u64,
    pub confirmed: u64,
    pub expires: u64,
}

pub struct RenewalRequest<'a> {
    pub organization: &'a str,
    pub policy: &'a [u8],
    pub contact: &'a [u8],
    pub device: &'a str,
    pub sequence: u64,
    pub confirmed: u64,
}

impl Renewal {
    pub fn issue(signer: &Card, key: &Device, request: RenewalRequest<'_>) -> Result<Vec<u8>> {
        key.validate(signer)?;
        let policy = CompanyPolicy::verify(request.policy)?;
        let approval = Self {
            kind: KIND.into(),
            evidence: signer.evidence().to_vec(),
            organization: request.organization.into(),
            authority: policy.issuer,
            policy_digest: digest(request.policy),
            recipient: policy.recipient,
            device: crate::parse_fingerprint(request.device)?,
            card_digest: digest(request.contact),
            sequence: request.sequence,
            confirmed: request.confirmed,
            expires: request
                .confirmed
                .checked_add(CONFIRMATION_LIFETIME)
                .ok_or_else(|| anyhow::anyhow!("invalid confirmation time"))?,
        };
        approval.validate(signer)?;
        signed::sign(&approval, &key.signer()?)
    }

    fn validate(&self, signer: &Card) -> Result<()> {
        check_name(&self.organization)?;
        ensure!(
            self.sequence > 0
                && self
                    .expires
                    .checked_sub(self.confirmed)
                    .is_some_and(|s| (1..=CONFIRMATION_LIFETIME).contains(&s)),
            "invalid renewal sequence or deadline"
        );
        ensure!(
            signer.fingerprint() != self.recipient && signer.fingerprint() != self.authority,
            "use an independent IT renewal identity"
        );
        Ok(())
    }

    pub fn verify(bytes: &[u8], signer_head: &str, policy: &[u8], contact: &[u8]) -> Result<Self> {
        let signed = signed::Signed::parse(bytes)?;
        let approval: Self = signed.payload_for(&[KIND])?;
        let signer = Card::verify(&approval.evidence)?;
        ensure!(signer.head() == signer_head, "untrusted IT renewal device");
        signed.verify(signer.signing_public_key())?;
        approval.validate(&signer)?;
        ensure!(
            approval.policy_digest == digest(policy) && approval.card_digest == digest(contact),
            "renewal does not cover this policy and contact"
        );
        Ok(approval)
    }
}
