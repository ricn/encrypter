//! An administrator pins both issuers outside the employee home. The protected
//! installation survives missing updates and is consulted again at publication.
use crate::{
    Card, CompanyPolicy, Contact, Device, Profile, contacts, now, parse_fingerprint,
    read_signed_record,
};
use anyhow::{Context, Result, bail, ensure};
use mooseoft_identity::{
    check_hex,
    renewal::{Renewal, RenewalRequest},
};
use mooseoft_platform::machine::{MachineStore, open_kit_file};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

const REMOVED: &[u8] = b"mooseoft.unmanaged.v1";
const RETIREMENT_LIMIT: usize = 2048;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pins {
    pub organization: String,
    pub authority: String,
    pub signer: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Kit {
    policy: String,
    contact: String,
    renewal: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Installation {
    version: u8,
    pins: Pins,
    kit: Kit,
    retired: BTreeSet<String>,
    revoked: bool,
    last_update_failed: bool,
}

fn read(directory: &Path, name: &str) -> Result<Vec<u8>> {
    let file = open_kit_file(&directory.join(name)).with_context(|| format!("open {name}"))?;
    read_signed_record(file)
}

impl Profile {
    /// On IT's dedicated signing device only. Require an independent check of
    /// the device being approved, even if a previous approval is still valid.
    pub fn issue_renewal(
        &self,
        device: &Device,
        directory: &Path,
        pins: &Pins,
        code: &str,
        sequence: u64,
    ) -> Result<Vec<u8>> {
        let policy = read(directory, "company.policy")?;
        let contact = read(directory, "company.contact")?;
        let at = now()?;
        let (card, expires, _) = contacts::inspect(&contact)?;
        CompanyPolicy::verify_authority(&policy, &pins.authority)?.check_recipient(&card)?;
        ensure!(
            Contact::is_fresh(expires, at),
            "supply a current company contact"
        );
        ensure!(
            card.head() == parse_fingerprint(code)?,
            "recovery device code mismatch"
        );
        ensure!(
            self.card.head() == parse_fingerprint(&pins.signer)?,
            "select the pinned IT renewal signer"
        );
        self.signing_contacts()?;
        Renewal::issue(
            &self.card,
            device,
            RenewalRequest {
                organization: &pins.organization,
                policy: &policy,
                contact: &contact,
                device: code,
                sequence,
                confirmed: at,
            },
        )
    }
}

impl Kit {
    fn load(dir: &Path) -> Result<Self> {
        Ok(Self {
            policy: hex::encode(read(dir, "company.policy")?),
            contact: hex::encode(read(dir, "company.contact")?),
            renewal: hex::encode(read(dir, "company.renewal")?),
        })
    }
    fn verify(&self, pins: &Pins) -> Result<Approval> {
        let policy_bytes = hex::decode(&self.policy)?;
        let contact = hex::decode(&self.contact)?;
        let policy = CompanyPolicy::verify_authority(&policy_bytes, &pins.authority)?;
        let (card, card_expires, replaced) = contacts::inspect(&contact)?;
        policy.check_recipient(&card)?;
        let renewal = Renewal::verify(
            &hex::decode(&self.renewal)?,
            &pins.signer,
            &policy_bytes,
            &contact,
        )?;
        ensure!(
            renewal.organization == pins.organization
                && renewal.authority == policy.issuer
                && renewal.recipient == policy.recipient
                && renewal.device == card.head(),
            "wrong organization, authority or recovery device"
        );
        ensure!(
            Contact::is_fresh(card_expires, renewal.confirmed),
            "IT approval outside card validity"
        );
        Ok(Approval {
            policy,
            card,
            card_expires,
            replaced,
            signer: pins.signer.clone(),
            renewal,
            revoked: false,
            last_update_failed: false,
        })
    }
}

pub(crate) struct Approval {
    pub policy: CompanyPolicy,
    pub card: Card,
    pub card_expires: u64,
    replaced: Option<String>,
    signer: String,
    pub renewal: Renewal,
    revoked: bool,
    last_update_failed: bool,
}

impl Approval {
    pub(crate) fn deadline(&self) -> u64 {
        self.card_expires.min(self.renewal.expires)
    }
    fn ready(&self, at: u64) -> Result<()> {
        ensure!(
            !self.revoked,
            "Company recovery device revoked. Contact IT."
        );
        ensure!(
            at >= self.renewal.confirmed,
            "Company recovery approval is not yet valid. Check the clock or contact IT"
        );
        ensure!(
            at < self.deadline(),
            "Company recovery approval expired. Contact IT to renew it. You can still decrypt existing files"
        );
        Ok(())
    }
}

impl Installation {
    fn decode(raw: &[u8]) -> Result<Self> {
        let state: Self = serde_json::from_slice(raw)?;
        ensure!(
            state.version == 1 && state.retired.len() <= RETIREMENT_LIMIT,
            "unsupported or oversized managed state"
        );
        for head in &state.retired {
            check_hex::<32>(head)?;
        }
        Ok(state)
    }
    fn approval(&self) -> Result<Approval> {
        let mut current = self.kit.verify(&self.pins)?;
        ensure!(
            !self.retired.contains(current.card.head()),
            "retired recovery device"
        );
        current.revoked = self.revoked;
        current.last_update_failed = self.last_update_failed;
        Ok(current)
    }
    fn persist(&self, store: &MachineStore) -> Result<()> {
        store.replace(&serde_json::to_vec(self)?)
    }
    fn accept(&mut self, kit: Kit, approve_device: Option<&str>, at: u64) -> Result<()> {
        let old = self.approval()?;
        let next = kit.verify(&self.pins)?;
        next.ready(at)?;
        if let Some(head) = approve_device {
            ensure!(
                next.card.head() == parse_fingerprint(head)?,
                "independently approved device does not match"
            );
        }
        if kit == self.kit {
            return old.ready(at);
        }
        ensure!(
            next.renewal.sequence > old.renewal.sequence
                && next.renewal.confirmed >= old.renewal.confirmed,
            "stale or conflicting renewal"
        );
        ensure!(
            next.policy == old.policy || next.policy.revision > old.policy.revision,
            "older or conflicting company policy"
        );
        ensure!(
            !self.retired.contains(next.card.head()),
            "retired recovery device"
        );
        let changed = next.card.head() != old.card.head();
        ensure!(
            approve_device.is_some() || (!changed && next.policy == old.policy),
            "IT must independently approve a change of policy or recovery device"
        );
        let mut retired = self.retired.clone();
        retired.extend(next.replaced);
        if changed {
            retired.insert(old.card.head().to_owned());
        } else {
            ensure!(!self.revoked, "replace the revoked recovery device");
            ensure!(next.card_expires >= old.card_expires, "older contact card");
        }
        ensure!(retired.len() <= RETIREMENT_LIMIT, "retirement history full");
        self.retired = retired;
        self.revoked = false;
        self.kit = kit;
        Ok(())
    }
}

pub fn install(dir: &Path, mut pins: Pins, code: &str, revision: u64, sequence: u64) -> Result<()> {
    pins.authority = parse_fingerprint(&pins.authority)?;
    pins.signer = parse_fingerprint(&pins.signer)?;
    let mut installation = Installation {
        version: 1,
        pins,
        kit: Kit::load(dir)?,
        retired: BTreeSet::new(),
        revoked: false,
        last_update_failed: false,
    };
    let approval = installation.approval()?;
    // The custodian's root can retire a predecessor this computer never saw.
    installation.retired.extend(approval.replaced.clone());
    ensure!(
        approval.card.head() == parse_fingerprint(code)?
            && approval.policy.revision == revision
            && approval.renewal.sequence == sequence,
        "device, policy revision or initial sequence differs from IT deployment"
    );
    approval.ready(now()?)?;
    let store = MachineStore::administer(true)?;
    let existing = store.state()?;
    if let Some(raw) = existing.filter(|raw| raw != REMOVED) {
        ensure!(
            raw == serde_json::to_vec(&installation)?,
            "already managed. Use provision update"
        );
        return Ok(());
    }
    approval.ready(now()?)?;
    installation.persist(&store)
}

pub fn update(dir: &Path, approve_device: Option<&str>) -> Result<()> {
    // Read the bounded public inputs before taking the write lock.
    let candidate = Kit::load(dir);
    let store = MachineStore::administer(false)?;
    let mut state = Installation::decode(&store.state()?.context("missing installation")?)?;
    let result = candidate.and_then(|kit| state.accept(kit, approve_device, now()?));
    state.last_update_failed = result.is_err();
    state.persist(&store)?;
    result
}
pub fn revoke() -> Result<()> {
    let store = MachineStore::administer(false)?;
    let mut state = Installation::decode(&store.state()?.context("missing installation")?)?;
    state.revoked = true;
    state.persist(&store)
}
pub fn remove() -> Result<()> {
    MachineStore::administer(false)?.replace(REMOVED)
}

pub(crate) enum Machine {
    Unmanaged,
    Managed(Box<Approval>),
    Blocked(String),
}
impl Machine {
    fn load(store: Option<&MachineStore>) -> Result<Self> {
        let Some(store) = store else {
            return Ok(Self::Unmanaged);
        };
        let bytes = store.state()?.context("missing managed configuration")?;
        if bytes == REMOVED {
            return Ok(Self::Unmanaged);
        }
        Ok(Self::Managed(Box::new(
            Installation::decode(&bytes)?.approval()?,
        )))
    }
    pub(crate) fn snapshot() -> Self {
        MachineStore::read()
            .and_then(|store| Self::load(store.as_ref()))
            .unwrap_or_else(|e| {
                Self::Blocked(format!(
                    "Managed configuration unavailable. Contact IT. {e:#}"
                ))
            })
    }
    pub(crate) fn approval(&self) -> Option<&Approval> {
        match self {
            Self::Managed(a) => Some(a),
            _ => None,
        }
    }
    fn allowed(&self, local: Option<&CompanyPolicy>) -> Result<()> {
        match self {
            Self::Blocked(reason) => bail!("{reason}"),
            Self::Unmanaged => Ok(()),
            Self::Managed(active) => {
                if let Some(local) = local {
                    local
                        .check_recipient(&active.card)
                        .context("profile and managed recovery credentials conflict. Contact IT")?;
                    ensure!(
                        local == &active.policy
                            || (local.issuer == active.policy.issuer
                                && local.recipient == active.policy.recipient
                                && local.revision < active.policy.revision),
                        "profile and managed company policies conflict. Contact IT"
                    );
                }
                active.ready(now()?)
            }
        }
    }
    pub(crate) fn head(&self) -> Option<&str> {
        self.approval().map(|a| a.card.head())
    }
    pub(crate) fn managed(&self) -> bool {
        !matches!(self, Self::Unmanaged)
    }
}

// Always acquire the profile lock before this shared machine lock. IT updates
// acquire only the machine lock. No profile write or vault unlock is involved.
pub(crate) struct Publication {
    _guard: Option<MachineStore>,
    current: Machine,
}
impl Publication {
    pub(crate) fn check(&self) -> Result<()> {
        if self._guard.is_none() {
            ensure!(
                MachineStore::read()?.is_none(),
                "machine enrollment changed. Review company recovery again"
            );
        }
        self.current.allowed(None)
    }
}
impl Profile {
    /// Check before requesting credentials. Publication repeats this under the lock.
    pub fn check_managed_encryption(&self) -> Result<()> {
        self.authorize_machine().map(drop)
    }
    pub fn is_managed(&self) -> bool {
        self.machine.managed()
    }
    pub fn same_company_audience(&self, other: &Self) -> bool {
        self.company_policy() == other.company_policy()
            && self.machine.head() == other.machine.head()
            && self.is_managed() == other.is_managed()
    }
    pub(crate) fn authorize_machine(&self) -> Result<Publication> {
        let guard =
            MachineStore::read().context("cannot read the managed installation. Contact IT")?;
        let current =
            Machine::load(guard.as_ref()).context("damaged managed installation. Contact IT")?;
        current.allowed(self.local_policy())?;
        ensure!(
            self.machine.managed() == current.managed()
                && self.machine.head() == current.head()
                && self.machine.approval().map(|a| &a.policy)
                    == current.approval().map(|a| &a.policy),
            "managed company recovery changed. Reopen the profile to review the recipient"
        );
        Ok(Publication {
            _guard: guard,
            current,
        })
    }
}

#[derive(Default, Debug, Serialize, PartialEq, Eq)]
pub struct Status {
    pub managed: bool,
    pub ready: bool,
    pub organization: Option<String>,
    pub authority: Option<String>,
    pub renewal_signer: Option<String>,
    pub revision: Option<u64>,
    pub custodian: Option<String>,
    pub recipient: Option<String>,
    pub device: Option<String>,
    pub sequence: Option<u64>,
    pub card_expires: Option<u64>,
    pub confirmation_expires: Option<u64>,
    pub effective_expiry: Option<u64>,
    pub last_update_failed: bool,
    pub renew_soon: bool,
    pub blocked: Option<String>,
    pub profile: Option<String>,
}
impl Status {
    /// Use the earlier of the two signed deadlines for both clients.
    pub fn renewal_deadline(&self) -> Result<Option<String>> {
        self.effective_expiry
            .map(contacts::format_deadline)
            .transpose()
    }

    pub fn json(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }
    pub fn summary(&self) -> String {
        if !self.managed {
            return "Unmanaged installation".into();
        }
        let mut label = "Managed by your organization".to_owned();
        if let Some(org) = &self.organization {
            label.push_str(&format!(" · {org}"));
        }
        if let Some(custodian) = &self.custodian {
            label.push_str(&format!(" · Company recovery by {custodian}"));
        }
        if let Some(reason) = &self.blocked {
            label.push_str(&format!(". New encryption paused. {reason}"));
        }
        label
    }
    pub fn exit_code(&self) -> u8 {
        if self.blocked.is_some() {
            6
        } else if self.renew_soon || self.last_update_failed {
            7
        } else {
            0
        }
    }
}
impl Machine {
    fn status(&self, profile: Option<&Profile>) -> Status {
        let blocked = self
            .allowed(profile.and_then(Profile::local_policy))
            .err()
            .map(|e| e.to_string());
        let mut status = Status {
            managed: self.managed(),
            ready: blocked.is_none(),
            blocked,
            profile: profile.map(|p| p.card.fingerprint().to_owned()),
            ..Status::default()
        };
        if let Some(a) = self.approval() {
            status.organization = Some(a.renewal.organization.clone());
            status.authority = Some(a.policy.issuer.clone());
            status.renewal_signer = Some(a.signer.clone());
            status.revision = Some(a.policy.revision);
            status.custodian = Some(a.policy.name.clone());
            status.recipient = Some(a.policy.recipient.clone());
            status.device = Some(a.card.head().to_owned());
            status.sequence = Some(a.renewal.sequence);
            status.card_expires = Some(a.card_expires);
            status.confirmation_expires = Some(a.renewal.expires);
            status.effective_expiry = Some(a.deadline());
            status.last_update_failed = a.last_update_failed;
            status.renew_soon =
                status.ready && now().is_ok_and(|at| a.deadline().saturating_sub(at) <= 7 * 86400);
        }
        status
    }
}

pub fn status(profile: Option<&Profile>) -> Status {
    Machine::snapshot().status(profile)
}
