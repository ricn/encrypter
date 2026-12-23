use crate::{local_format::CONTACT_BOOK_V1, *};
use anyhow::{Context, Result, ensure};
use mooseoft_identity::{check_name, signed};
use mooseoft_platform::{lock_home, replace_state};
use serde::{Deserialize, Serialize};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    path::PathBuf,
};

const VALIDITY: u64 = mooseoft_identity::renewal::CONFIRMATION_LIFETIME;
const CONTACT_KIND: &str = "mooseoft.contact.v1";
const REPLACEMENT_CARD: &str = "mooseoft.contact.replacement.v1";
const BOOK_LIMIT: usize = 4 * 1024 * 1024;
// A full book must still admit the owner's first conflict. Reserve space for its
// hex-encoded local checkpoint (at most 128 KiB) and trust flags on existing entries.
const BOOK_STATE_LIMIT: usize = BOOK_LIMIT + 256 * 1024;
const BRANCH_LIMIT: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Retirement {
    LostDevice,
    ExposedIdentity,
}

struct ImportedCard<'a> {
    bytes: &'a [u8],
    expires: u64,
    alias: Option<&'a str>,
    retired_head: Option<&'a str>,
}

#[derive(Serialize_tuple, Deserialize_tuple)]
struct Introduction {
    kind: String,
    issued: u64,
    expires: u64,
    #[serde(with = "serde_bytes")]
    evidence: Vec<u8>,
}

#[derive(Serialize_tuple, Deserialize_tuple)]
struct ReplacementCard {
    kind: String,
    issued: u64,
    expires: u64,
    #[serde(with = "serde_bytes")]
    evidence: Vec<u8>,
    #[serde(with = "serde_bytes")]
    proof: Vec<u8>,
}

pub(crate) fn inspect(bytes: &[u8]) -> Result<(Card, u64, Option<String>)> {
    let record = signed::Signed::parse(bytes)?;
    let (intro, proof) = if record.record_type()? == REPLACEMENT_CARD {
        let r: ReplacementCard = record.payload_for(&[REPLACEMENT_CARD])?;
        (
            Introduction {
                kind: r.kind,
                issued: r.issued,
                expires: r.expires,
                evidence: r.evidence,
            },
            Some(r.proof),
        )
    } else {
        (record.payload_for::<Introduction>(&[CONTACT_KIND])?, None)
    };
    let card = Card::verify(&intro.evidence)?;
    record.verify(card.signing_public_key())?;
    ensure!(
        intro.expires.checked_sub(intro.issued) == Some(VALIDITY),
        "invalid contact validity period"
    );
    let retired_head = proof.map(|p| card.replaced_device(&p)).transpose()?;
    Ok((card, intro.expires, retired_head))
}

#[derive(Clone, Serialize, Deserialize)]
enum Branch {
    Introduction(String),
    Evidence(String),
}

impl Branch {
    fn inspect(&self) -> Result<(Card, u64)> {
        match self {
            Self::Introduction(bytes) => {
                inspect(&hex::decode(bytes)?).map(|(card, expires, _)| (card, expires))
            }
            Self::Evidence(bytes) => Ok((Card::verify(&hex::decode(bytes)?)?, 0)),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Contact {
    pub alias: String,
    branches: BTreeMap<String, Branch>,
    selected: Option<String>,
    pinned: bool,
    conflicted: bool,
    #[serde(default)]
    confirmed_at: Option<u64>,
    #[serde(default)]
    retired: bool,
    #[serde(default)]
    retired_heads: BTreeSet<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("{alias}: {reason}")]
pub struct DeviceConfirmationRequired {
    pub alias: String,
    pub verification_target: String,
    reason: &'static str,
}

#[derive(Debug, thiserror::Error)]
#[error(
    "Signing paused because of a device conflict on your own identity. The device list may be incomplete. Stop if any device is unfamiliar or you cannot explain the conflict."
)]
pub struct OwnDeviceConflict {
    /// The profile that must sign, which can differ from the archive reader.
    pub fingerprint: String,
}

/// Why an address-book entry cannot be selected for a new encrypted file.
#[derive(Debug)]
pub enum ContactIssue {
    Retired,
    Conflict,
    Unverified,
    ConfirmationExpired,
    UpdateCard(anyhow::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renewal {
    Card,
    Confirmation,
    Both,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ContactReadiness {
    Ready { first: Renewal, before: String },
    Renew(Renewal),
    Unverified,
    Conflict,
    LostDevice,
    Retired,
}

/// Display guidance only. Encryption rechecks the signed card and local trust under the home lock.
pub struct ContactStatus {
    pub readiness: ContactReadiness,
    /// Reassess even if the contact book has not changed on disk.
    pub next_change: Option<u64>,
}

impl ContactIssue {
    fn into_error(self, alias: &str, selector: &str) -> anyhow::Error {
        let reason = match self {
            Self::Retired => {
                return anyhow::anyhow!(
                    "this identity was retired after exposure; verify a fresh identity"
                );
            }
            Self::Conflict => "contact has conflicting membership; verify the precise branch",
            Self::Unverified => "confirm the device code with this contact before encryption",
            Self::ConfirmationExpired => "confirm the current device code with the owner again",
            Self::UpdateCard(error) => return error,
        };
        DeviceConfirmationRequired {
            alias: alias.into(),
            verification_target: parse_fingerprint(selector)
                .unwrap_or_else(|_| selector.to_owned()),
            reason,
        }
        .into()
    }
}

impl Contact {
    fn new(alias: &str, selected: &str, pinned: bool) -> Self {
        Self {
            alias: alias.into(),
            branches: BTreeMap::new(),
            selected: Some(selected.into()),
            pinned,
            conflicted: false,
            confirmed_at: None,
            retired: false,
            retired_heads: BTreeSet::new(),
        }
    }

    pub(crate) fn is_fresh(expires: u64, at: u64) -> bool {
        expires
            .checked_sub(VALIDITY)
            .is_some_and(|issued| (issued..expires).contains(&at))
    }
    pub fn branches(&self) -> Result<Vec<Card>> {
        self.branches.values().map(|v| Ok(v.inspect()?.0)).collect()
    }
    pub fn selected_head(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    pub fn pinned(&self) -> bool {
        self.pinned
    }
    pub fn conflicted(&self) -> bool {
        self.conflicted
    }
    pub fn retired(&self) -> bool {
        self.retired
    }
    pub fn last_confirmation(&self) -> Option<u64> {
        self.confirmed_at
    }
    pub fn device_confirmed(&self, at: u64) -> bool {
        self.confirmed_at
            .is_some_and(|start| at.checked_sub(start).is_some_and(|age| age < VALIDITY))
    }
    pub fn device_retired(&self, head: &str) -> bool {
        self.retired_heads.contains(head)
    }
    fn confirmation_expires(&self) -> Option<u64> {
        self.confirmed_at.map(|at| at.saturating_add(VALIDITY))
    }

    fn renewal_deadline(&self, card: u64) -> Result<(Renewal, u64)> {
        let confirmation = self
            .confirmation_expires()
            .context("confirm the recovery device first")?;
        let first = match card.cmp(&confirmation) {
            std::cmp::Ordering::Less => Renewal::Card,
            std::cmp::Ordering::Greater => Renewal::Confirmation,
            std::cmp::Ordering::Equal => Renewal::Both,
        };
        Ok((first, card.min(confirmation)))
    }

    pub fn renew_before(&self) -> Result<String> {
        let (_, card) = self.snapshot()?;
        let (_, deadline) = self.renewal_deadline(card)?;
        format_deadline(deadline)
    }

    pub fn sending_status_at(&self, at: u64) -> Result<ContactStatus> {
        use ContactReadiness::*;
        let (readiness, next_change) = match self.sending_issue_at(at) {
            Some(ContactIssue::Retired) => (Retired, None),
            Some(_)
                if self
                    .selected_head()
                    .is_some_and(|head| self.device_retired(head)) =>
            {
                (LostDevice, None)
            }
            Some(ContactIssue::Conflict) => (Conflict, None),
            Some(ContactIssue::UpdateCard(_)) => {
                (Renew(Renewal::Card), self.confirmation_expires())
            }
            // The sending check stops at confirmation. A card refresh may also be due.
            Some(issue @ (ContactIssue::Unverified | ContactIssue::ConfirmationExpired)) => {
                let (_, card) = self.snapshot()?;
                if !Self::is_fresh(card, at) {
                    (Renew(Renewal::Both), None)
                } else if matches!(issue, ContactIssue::Unverified) {
                    (Unverified, Some(card))
                } else {
                    (Renew(Renewal::Confirmation), Some(card))
                }
            }
            None => {
                let (_, card) = self.snapshot()?;
                let (first, deadline) = self.renewal_deadline(card)?;
                let utc = deadline_utc(deadline)?;
                let before = format!(
                    "{} {:02}:{:02}:{:02} UTC",
                    utc.date(),
                    utc.hour(),
                    utc.minute(),
                    utc.second()
                );
                (Ready { first, before }, Some(deadline))
            }
        };
        Ok(ContactStatus {
            readiness,
            next_change,
        })
    }

    pub fn snapshot(&self) -> Result<(Card, u64)> {
        let head = self
            .selected
            .as_ref()
            .context("contact needs branch verification")?;
        let bytes = self
            .branches
            .get(head)
            .context("missing selected contact branch")?;
        let (card, expiry) = bytes.inspect()?;
        ensure!(card.head() == head, "invalid contact checkpoint");
        Ok((card, expiry))
    }
    pub fn for_encryption(&self) -> Result<Card> {
        self.for_encryption_with_selector(&self.alias)
    }

    pub(crate) fn for_encryption_with_selector(&self, selector: &str) -> Result<Card> {
        self.encryption_card_at(now()?)
            .map_err(|issue| issue.into_error(&self.alias, selector))
    }

    pub fn sending_issue_at(&self, at: u64) -> Option<ContactIssue> {
        self.encryption_card_at(at).err()
    }

    fn encryption_card_at(&self, at: u64) -> Result<Card, ContactIssue> {
        if self.retired {
            return Err(ContactIssue::Retired);
        }
        if self.conflicted {
            return Err(ContactIssue::Conflict);
        }
        if !self.pinned {
            return Err(ContactIssue::Unverified);
        }
        if !self.device_confirmed(at) {
            return Err(ContactIssue::ConfirmationExpired);
        }
        let (card, expires) = self.snapshot().map_err(ContactIssue::UpdateCard)?;
        if self.device_retired(card.head()) {
            return Err(ContactIssue::UpdateCard(anyhow::anyhow!(
                "this device was reported lost"
            )));
        }
        if !Self::is_fresh(expires, at) {
            return Err(ContactIssue::UpdateCard(anyhow::anyhow!(
                "contact needs updating; import a fresh contact card"
            )));
        }
        Ok(card)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Contacts(BTreeMap<String, Contact>);

// A pre-hardening reader must reject a book containing expiry and retirement decisions.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmedBook<T> {
    #[serde(rename = "device-confirmations.v1")]
    entries: T,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredBook {
    Current(ConfirmedBook<Contacts>),
    Earlier(Contacts),
}

impl Contacts {
    pub fn entries(&self) -> impl Iterator<Item = (&String, &Contact)> {
        self.0.iter()
    }
    pub fn by_root(&self, id: &str) -> Option<&Contact> {
        self.0.get(id)
    }
    fn active_aliases<'a>(&'a self, name: &str) -> impl Iterator<Item = (&'a String, &'a Contact)> {
        self.0
            .iter()
            .filter(move |(_, c)| c.alias == name && !c.retired)
    }

    pub fn resolve(&self, who: &str) -> Result<(&String, &Contact)> {
        if let Ok(id) = parse_fingerprint(who) {
            return self
                .0
                .get_key_value(&id)
                .context("contact fingerprint not found");
        }
        let mut matches = self.active_aliases(who);
        let contact = matches.next().context("contact not found")?;
        ensure!(
            matches.next().is_none(),
            "multiple contacts have this name; use the full fingerprint"
        );
        Ok(contact)
    }

    pub(crate) fn recipient_card(&self, who: &str) -> Result<Card> {
        let (root, contact) = self.resolve(who)?;
        let card = contact.for_encryption_with_selector(who)?;
        ensure!(root == card.fingerprint(), "contact fingerprint mismatch");
        Ok(card)
    }
}

impl Profile {
    pub(crate) fn signing_contacts(&self) -> Result<Contacts> {
        let book = self.contacts()?;
        if let Some(own) = book.by_root(self.card.fingerprint()) {
            ensure!(
                !own.retired(),
                "This identity was permanently retired. Use a fresh identity to sign."
            );
            ensure!(
                !own.device_retired(self.card.head()),
                "This device was permanently retired. Use a current device to sign."
            );
            ensure!(
                !own.conflicted() && own.selected_head() == Some(self.card.head()),
                OwnDeviceConflict {
                    fingerprint: self.card.fingerprint().to_owned(),
                }
            );
        }
        Ok(book)
    }

    pub fn introduction(&self, device: &Device) -> Result<Vec<u8>> {
        device.validate(&self.card)?;
        self.signing_contacts()?;
        let issued = now()?;
        if let Some(proof) = &self.replacement {
            return signed::sign(
                &ReplacementCard {
                    kind: REPLACEMENT_CARD.into(),
                    issued,
                    expires: issued + VALIDITY,
                    evidence: self.card.evidence().to_vec(),
                    proof: proof.clone(),
                },
                &device.signer()?,
            );
        }
        signed::sign(
            &Introduction {
                kind: CONTACT_KIND.into(),
                issued,
                expires: issued + VALIDITY,
                evidence: self.card.evidence().to_vec(),
            },
            &device.signer()?,
        )
    }
    fn contacts_path(&self) -> PathBuf {
        self.home
            .join(format!("{}.contacts", self.card.fingerprint()))
    }

    pub fn contacts(&self) -> Result<Contacts> {
        let mut book = self.read_contact_book()?;
        if let Some(retirement) = self.self_retirement()? {
            let id = self.card.fingerprint().to_string();
            let own = match book.0.entry(id) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(self.new_own_contact()?)
                }
                std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
            };
            match retirement {
                Retirement::ExposedIdentity => own.retired = true,
                Retirement::LostDevice => {
                    own.retired_heads.insert(self.card.head().into());
                }
            }
            own.confirmed_at = None;
        }
        Ok(book)
    }

    pub(crate) fn migrate_self_retirement(&self) -> Result<()> {
        match self.read_contact_book() {
            Ok(book) => self.persist_own_retirement(&book),
            // Unknown versions remain selectable for inventory. Every signing path
            // still requires a readable contact book.
            Err(e) if e.is::<UnsupportedLocalFormat>() => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn persist_own_retirement(&self, book: &Contacts) -> Result<()> {
        if let Some(own) = book.by_root(self.card.fingerprint()) {
            if own.retired() {
                self.record_self_retirement(Retirement::ExposedIdentity)?;
            } else if own.device_retired(self.card.head()) {
                self.record_self_retirement(Retirement::LostDevice)?;
            }
        }
        Ok(())
    }

    fn read_contact_book(&self) -> Result<Contacts> {
        let mut book = match mooseoft_platform::open_state(&self.contacts_path()) {
            Ok(file) => match CONTACT_BOOK_V1.decode(&bounded_read(file, BOOK_STATE_LIMIT)?)? {
                StoredBook::Current(book) => book.entries,
                StoredBook::Earlier(mut book) => {
                    // Older pins proved the root alone. Only an explicit current-device
                    // check in this policy can start a confirmation interval.
                    for contact in book.0.values_mut() {
                        contact.confirmed_at = None;
                    }
                    book
                }
            },
            Err(e) if super::profile::is_missing(&e) => Contacts::default(),
            Err(e) => return Err(e),
        };
        if let Some(own) = book.0.get_mut(self.card.fingerprint()) {
            self.apply_own_retirement(own)?;
        }
        Ok(book)
    }

    fn new_own_contact(&self) -> Result<Contact> {
        let mut own = Contact::new(self.card.fingerprint(), self.card.head(), true);
        own.branches.insert(
            self.card.head().into(),
            Branch::Evidence(hex::encode(self.card.evidence())),
        );
        self.apply_own_retirement(&mut own)?;
        Ok(own)
    }

    fn apply_own_retirement(&self, own: &mut Contact) -> Result<()> {
        if let Some(proof) = &self.replacement {
            let prior = self.card.replaced_device(proof)?;
            // Only transfer an uncontested selection. Retirement itself is unconditional.
            if own.selected_head() == Some(&prior)
                && !own.conflicted()
                && !own.retired()
                && !own.device_retired(&prior)
                && !own.device_retired(self.card.head())
            {
                own.selected = Some(self.card.head().into());
                own.confirmed_at = None;
                own.branches.insert(
                    self.card.head().into(),
                    Branch::Evidence(hex::encode(self.card.evidence())),
                );
            }
            own.retired_heads.insert(prior);
        }
        Ok(())
    }

    // Called under the home lock for trust-only changes, including fallback
    // when a new branch exceeds the evidence quota.
    fn save_contact_state(&self, book: &Contacts) -> Result<()> {
        let bytes = CONTACT_BOOK_V1.encode(&ConfirmedBook { entries: book })?;
        ensure!(
            bytes.len() <= BOOK_STATE_LIMIT,
            "contact state size limit reached"
        );
        self.persist_own_retirement(book)?;
        replace_state(&self.contacts_path(), &bytes)
    }

    pub fn import(&self, bytes: &[u8], alias: Option<&str>) -> Result<Card> {
        self.import_checked(bytes, alias, None)
    }

    /// Reject a namesake's card before recording any membership or retirement notice.
    pub fn refresh_contact(&self, fingerprint: &str, bytes: &[u8]) -> Result<Card> {
        self.import_checked(bytes, None, Some(fingerprint))
    }

    fn import_checked(
        &self,
        bytes: &[u8],
        alias: Option<&str>,
        expected: Option<&str>,
    ) -> Result<Card> {
        let (card, expires, retired_head) = inspect(bytes)?;
        ensure!(
            expected.is_none_or(|id| id == card.fingerprint()),
            "This card belongs to a different identity. Ask the owner for the current card for this fingerprint."
        );
        ensure!(
            now()? >= expires - VALIDITY,
            "contact card issued in the future"
        );
        let retained = self.record_branch(
            &card,
            Some(ImportedCard {
                bytes,
                expires,
                alias,
                retired_head: retired_head.as_deref(),
            }),
            BOOK_LIMIT,
        )?;
        ensure!(
            retained,
            "contact storage limit reached; encryption is paused"
        );
        Ok(card)
    }

    pub(crate) fn is_own_predecessor(&self, sender: &Card) -> Result<bool> {
        if sender.fingerprint() != self.card.fingerprint() {
            return Ok(false);
        }
        Ok(self
            .replacement
            .as_ref()
            .map(|p| self.card.replaced_device(p))
            .transpose()?
            .as_deref()
            == Some(sender.head()))
    }

    /// A signed package can reveal a second root-authorized branch, even if it
    /// carries no freshness assertion suitable for encrypting a new file.
    pub(crate) fn observe_sender_locked(&self, sender: &Card, guard: &File) -> Result<()> {
        if sender.head() == self.card.head() || self.is_own_predecessor(sender)? {
            return Ok(());
        }
        match self.contacts()?.by_root(sender.fingerprint()) {
            Some(c) if c.branches.contains_key(sender.head()) => return Ok(()),
            None if sender.fingerprint() != self.card.fingerprint() => return Ok(()),
            _ => {}
        }
        self.record_branch_locked(sender, None, BOOK_LIMIT, guard)?;
        Ok(())
    }

    /// A managed contact is visible even when it has no personal address book entry.
    /// Editing a namesake remains possible by its full fingerprint.
    pub fn check_contact_edit(&self, who: &str) -> Result<()> {
        if let Some(active) = self.machine.approval() {
            match parse_fingerprint(who) {
                Ok(id) => self.require_personal_contact(&id)?,
                Err(_) if who == active.policy.name => {
                    anyhow::bail!(
                        "The managed recovery contact is read only. Contact IT. For a different contact with this name, use the full fingerprint"
                    )
                }
                Err(_) => {}
            }
        }
        Ok(())
    }

    fn require_personal_contact(&self, id: &str) -> Result<()> {
        ensure!(
            !self
                .machine
                .approval()
                .is_some_and(|active| active.card.fingerprint() == id),
            "the managed recovery contact is read only. Contact IT"
        );
        Ok(())
    }

    /// Returns false when the conflict was saved but the new evidence did not fit.
    fn record_branch(
        &self,
        card: &Card,
        import: Option<ImportedCard<'_>>,
        evidence_limit: usize,
    ) -> Result<bool> {
        let guard = lock_home(&self.home)?;
        self.require_personal_contact(card.fingerprint())?;
        self.record_branch_locked(card, import, evidence_limit, &guard)
    }

    fn record_branch_locked(
        &self,
        card: &Card,
        import: Option<ImportedCard<'_>>,
        evidence_limit: usize,
        _guard: &File,
    ) -> Result<bool> {
        let mut book = self.contacts()?;
        let id = card.fingerprint();
        let head = card.head();
        let new_contact = book.by_root(id).is_none();
        if new_contact {
            let contact = if id == self.card.fingerprint() {
                ensure!(
                    head != self.card.head(),
                    "this is your own current identity"
                );
                self.new_own_contact()?
            } else if let Some(intro) = &import {
                let name = intro.alias.unwrap_or(&card.state().name);
                check_name(name)?;
                ensure!(
                    parse_fingerprint(name).is_err() && book.active_aliases(name).next().is_none(),
                    "contact name already used or ambiguous; supply --as"
                );
                Contact::new(name, head, false)
            } else {
                return Ok(true);
            };
            book.0.insert(id.into(), contact);
        }
        let contact = book.0.get_mut(id).context("missing contact")?;
        // A replay of an old notice still retires its named predecessor, even if the
        // replacement itself has since been retired. It can never select a branch.
        let mut applied_notice = false;
        if let Some(old) = import.as_ref().and_then(|i| i.retired_head)
            && !contact.retired
            && !contact.device_retired(old)
        {
            // Reserve room for all already known branches even when unsolicited notices accumulate.
            if contact.branches.contains_key(old) || contact.retired_heads.len() < BRANCH_LIMIT {
                contact.retired_heads.insert(old.into());
                applied_notice = true;
                if contact.selected_head() == Some(old) {
                    contact.conflicted = true;
                    contact.confirmed_at = None;
                }
            } else {
                contact.conflicted = true;
                self.save_contact_state(&book)?;
                return Ok(false);
            }
        }
        if contact.retired || contact.device_retired(head) {
            if applied_notice || new_contact {
                self.save_contact_state(&book)?;
            }
            return Ok(true);
        }
        let previous = contact.branches.get(head);
        let conflict = previous.is_none() && !contact.branches.is_empty();
        if conflict {
            contact.conflicted = true;
            if contact.branches.len() >= BRANCH_LIMIT {
                self.save_contact_state(&book)?;
                return Ok(false);
            }
        }
        let branch = match import {
            Some(intro) => {
                if let Some(old) = previous
                    && old.inspect()?.1 >= intro.expires
                {
                    if applied_notice {
                        self.save_contact_state(&book)?;
                    }
                    return Ok(true);
                }
                Branch::Introduction(hex::encode(intro.bytes))
            }
            None if previous.is_some() => return Ok(true),
            None => Branch::Evidence(hex::encode(card.evidence())),
        };
        let refreshing = previous.is_some();
        let previous_branch = previous.filter(|_| applied_notice).cloned();
        contact.branches.insert(head.into(), branch);
        let path = self.contacts_path();
        let bytes = CONTACT_BOOK_V1.encode(&ConfirmedBook { entries: &book })?;
        // A same-size refresh still works after a trust-only edit used the reserve.
        if bytes.len() <= evidence_limit
            || (refreshing
                && bytes.len() as u64 <= mooseoft_platform::open_state(&path)?.metadata()?.len())
        {
            self.persist_own_retirement(&book)?;
            replace_state(&path, &bytes)?;
            return Ok(true);
        }

        if let Some(old) = previous_branch {
            // Commit the retirement while keeping the smaller previous introduction.
            book.0
                .get_mut(id)
                .context("missing contact")?
                .branches
                .insert(head.into(), old);
            self.save_contact_state(&book)?;
            return Ok(false);
        }
        ensure!(conflict, "contact book size limit reached");
        // Only the new branch is provisional. Keep the conflict and the previously
        // selected checkpoint in the same atomic commit, even on the first self fork.
        book.0
            .get_mut(id)
            .context("missing contact")?
            .branches
            .remove(head);
        self.save_contact_state(&book)?;
        Ok(false)
    }

    /// The full membership digest commits to the root, generation and all device keys.
    /// Obtain it independently. Importing another device-signed card never renews it.
    pub fn confirm_device(&self, who: &str, code: &str) -> Result<()> {
        self.confirm_checkpoint(who, code, None, None)
    }

    /// Retain the fully specified checkpoint used by earlier CLI releases.
    pub fn confirm_checkpoint(
        &self,
        who: &str,
        code: &str,
        expected_root: Option<&str>,
        expected_generation: Option<&str>,
    ) -> Result<()> {
        let _lock = lock_home(&self.home)?;
        let mut book = self.contacts()?;
        let head = parse_fingerprint(code)?;
        let (id, _) = book.resolve(who)?;
        let id = id.clone();
        self.require_personal_contact(&id)?;
        let contact = book.0.get_mut(&id).context("contact missing")?;
        ensure!(
            !contact.retired,
            "this identity was retired; verify a fresh identity"
        );
        ensure!(
            !contact.device_retired(&head),
            "this device was permanently retired"
        );
        let (card, _) = contact
            .branches
            .get(&head)
            .context("device code differs; import the owner's current card and compare again")?
            .inspect()?;
        ensure!(
            expected_root
                .map(parse_fingerprint)
                .transpose()?
                .is_none_or(|root| root == id)
                && expected_generation.is_none_or(|g| g == card.state().generation),
            "independent checkpoint differs"
        );
        ensure!(
            card.fingerprint() == id && card.head() == head,
            "invalid device checkpoint"
        );
        if let Some(old) = &contact.selected
            && contact.pinned
            && old != &head
        {
            contact.retired_heads.insert(old.clone());
        }
        contact.selected = Some(head);
        contact.conflicted = false;
        contact.pinned = true;
        contact.confirmed_at = Some(now()?);
        self.save_contact_state(&book)
    }

    /// Retire the selected device, or the whole root after exposure of the paper words.
    /// Keep the evidence for historical verification and reject later card replays.
    pub fn retire_exposed_identity(&self) -> Result<()> {
        self.retire_inner(self.card.fingerprint(), None, Retirement::ExposedIdentity)
    }

    pub fn retire_checked(&self, who: &str, expected_head: &str, scope: Retirement) -> Result<()> {
        self.retire_inner(who, Some(expected_head), scope)
    }

    fn retire_inner(
        &self,
        who: &str,
        expected_head: Option<&str>,
        scope: Retirement,
    ) -> Result<()> {
        let _lock = lock_home(&self.home)?;
        let mut book = self.contacts()?;
        let id = if who == self.card.fingerprint() {
            let id = self.card.fingerprint().to_owned();
            if let std::collections::btree_map::Entry::Vacant(entry) = book.0.entry(id.clone()) {
                entry.insert(self.new_own_contact()?);
            }
            id
        } else {
            book.resolve(who)?.0.clone()
        };
        self.require_personal_contact(&id)?;
        let contact = book.0.get_mut(&id).context("contact missing")?;
        ensure!(
            expected_head.is_none() || expected_head == contact.selected_head(),
            "contact changed; review its current device before retiring it"
        );
        if scope == Retirement::ExposedIdentity {
            contact.retired = true;
        } else {
            let head = contact.selected.as_ref().context("no selected device")?;
            contact.retired_heads.insert(head.clone());
            contact.conflicted = true;
        }
        contact.confirmed_at = None;
        self.save_contact_state(&book)
    }
}

fn deadline_utc(deadline: u64) -> Result<time::UtcDateTime> {
    time::UtcDateTime::from_unix_timestamp(deadline.try_into()?).context("invalid contact expiry")
}

pub(crate) fn format_deadline(deadline: u64) -> Result<String> {
    let utc = deadline_utc(deadline)?;
    Ok(format!(
        "{} {:02}:{:02} UTC",
        utc.date(),
        utc.hour(),
        utc.minute()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn create(home: &std::path::Path, name: &str, owner: &Recovery) -> Result<(Profile, Device)> {
        let pass = SecretString::from("test vault passphrase");
        let profile = Profile::create(home, name, owner, Some(pass.clone()))?;
        let device = profile.unlock(Some(pass))?;
        Ok((profile, device))
    }

    #[test]
    fn ambiguous_active_alias_requires_a_fingerprint() -> Result<()> {
        let mut book = Contacts::default();
        let first = "a".repeat(64);
        let second = "b".repeat(64);
        for id in [&first, &second] {
            book.0.insert(id.clone(), Contact::new("Office", id, true));
        }
        assert!(book.resolve("Office").is_err());
        assert_eq!(book.resolve(&second)?.0, &second);

        let home = tempdir()?;
        let (local, _) = create(home.path(), "Local", &Recovery::derive(&new_phrase()?)?)?;
        let (peer, device) = create(home.path(), "Peer", &Recovery::derive(&new_phrase()?)?)?;
        local.save_contact_state(&book)?;
        let introduction = peer.introduction(&device)?;
        assert!(local.import(&introduction, Some("Office")).is_err());
        local.import(&introduction, Some("New Office"))?;

        book.0.get_mut(&first).unwrap().retired = true;
        assert_eq!(book.resolve("Office")?.0, &second);
        Ok(())
    }

    #[test]
    fn renewal_guidance_tracks_both_signed_card_and_confirmation_boundaries() -> Result<()> {
        use ContactReadiness::{Ready, Renew};
        use Renewal::{Both, Card, Confirmation};
        let home = tempdir()?;
        let (sender, _) = create(home.path(), "Sender", &Recovery::derive(&new_phrase()?)?)?;
        let (peer, device) = create(home.path(), "Peer", &Recovery::derive(&new_phrase()?)?)?;
        let id = peer.card.fingerprint();
        sender.import(&peer.introduction(&device)?, None)?;
        sender.confirm_device(id, peer.card.head())?;
        let mut book = sender.contacts()?;
        let contact = book.0.get_mut(id).unwrap();
        let card = contact.snapshot()?.1;
        for (confirmation, first) in [(card + 10, Card), (card - 10, Confirmation), (card, Both)] {
            contact.confirmed_at = Some(confirmation - VALIDITY);
            let deadline = card.min(confirmation);
            let later = card.max(confirmation);
            let status = contact.sending_status_at(deadline - 1)?;
            assert_eq!(status.next_change, Some(deadline));
            assert_eq!(contact.renew_before()?, format_deadline(deadline)?);
            assert!(matches!(status.readiness, Ready { first: due, .. } if due == first));
            assert!(contact.sending_issue_at(deadline - 1).is_none());
            let due = contact.sending_status_at(deadline)?;
            assert_eq!(due.readiness, Renew(first));
            assert!(contact.sending_issue_at(deadline).is_some());
            assert_eq!(due.next_change, (later > deadline).then_some(later));
            let expired = contact.sending_status_at(later)?;
            assert_eq!(expired.readiness, Renew(Both));
            assert_eq!(expired.next_change, None);
        }
        Ok(())
    }

    #[test]
    fn targeted_refresh_rejects_another_identity_before_import() -> Result<()> {
        let home = tempdir()?;
        let (local, _) = create(home.path(), "Local", &Recovery::derive(&new_phrase()?)?)?;
        let (peer, device) = create(home.path(), "Peer", &Recovery::derive(&new_phrase()?)?)?;
        let (other, second) = create(home.path(), "Other", &Recovery::derive(&new_phrase()?)?)?;
        let id = peer.card.fingerprint();
        let card = peer.introduction(&device)?;
        local.import(&card, None)?;
        let before = std::fs::read(local.contacts_path())?;
        assert!(
            local
                .refresh_contact(id, &other.introduction(&second)?)
                .is_err()
        );
        assert!(std::fs::read(local.contacts_path())? == before);
        local.refresh_contact(id, &card)?;
        assert!(!local.contacts()?.by_root(id).unwrap().pinned());
        Ok(())
    }

    #[test]
    fn only_independent_confirmation_extends_the_device_deadline() -> Result<()> {
        let home = tempdir()?;
        let (alice, _) = create(home.path(), "Alice", &Recovery::derive(&new_phrase()?)?)?;
        let (bob, device) = create(home.path(), "Bob", &Recovery::derive(&new_phrase()?)?)?;
        let issued = now()? - 60;
        let intro = signed::sign(
            &Introduction {
                kind: CONTACT_KIND.into(),
                issued,
                expires: issued + VALIDITY,
                evidence: bob.card.evidence().to_vec(),
            },
            &device.signer()?,
        )?;
        alice.import(&intro, None)?;
        assert!(matches!(
            alice.contacts()?.resolve("Bob")?.1.sending_issue_at(issued),
            Some(ContactIssue::Unverified)
        ));
        alice.confirm_device("Bob", bob.card.head())?;
        assert!(
            alice
                .confirm_checkpoint("Bob", bob.card.head(), Some(alice.card.fingerprint()), None)
                .is_err()
        );
        assert!(
            alice
                .confirm_checkpoint(
                    "Bob",
                    bob.card.head(),
                    Some(bob.card.fingerprint()),
                    Some("other generation")
                )
                .is_err()
        );
        alice.confirm_checkpoint(
            "Bob",
            bob.card.head(),
            Some(bob.card.fingerprint()),
            Some(&bob.card.state().generation),
        )?;
        let mut book = alice.contacts()?;
        let peer = book.0.get_mut(bob.card.fingerprint()).unwrap();
        // The confirmation deadline is earlier than the signed card expiry.
        peer.confirmed_at = Some(3_661);
        assert_eq!(peer.renew_before()?, "1970-01-31 01:01 UTC");
        peer.confirmed_at = Some(issued);
        assert!(peer.sending_issue_at(issued + VALIDITY - 1).is_none());
        assert!(matches!(
            peer.sending_issue_at(issued + VALIDITY),
            Some(ContactIssue::ConfirmationExpired)
        ));
        // Confirming again extends the device check, but the original card still expires.
        peer.confirmed_at = Some(issued + 1);
        assert!(matches!(
            peer.sending_issue_at(issued + VALIDITY),
            Some(ContactIssue::UpdateCard(_))
        ));
        // A retained confirmation cannot reactivate a device listed as lost.
        peer.retired_heads.insert(bob.card.head().to_owned());
        assert_eq!(
            peer.for_encryption()
                .err()
                .context("lost device accepted")?
                .to_string(),
            "this device was reported lost"
        );
        peer.retired_heads.remove(bob.card.head());
        peer.confirmed_at = Some(issued - VALIDITY);
        assert!(peer.device_confirmed(issued - 1));
        assert!(!peer.device_confirmed(issued));
        assert!(!peer.device_confirmed(issued - VALIDITY - 1));
        alice.save_contact_state(&book)?;
        alice.import(&bob.introduction(&device)?, None)?;
        assert!(
            alice
                .contacts()?
                .resolve("Bob")?
                .1
                .for_encryption()
                .is_err()
        );
        assert!(alice.confirm_device("Bob", bob.card.fingerprint()).is_err());
        alice.confirm_device("Bob", bob.card.head())?;
        assert!(alice.contacts()?.resolve("Bob")?.1.for_encryption().is_ok());

        let path = alice.contacts_path();
        assert!(
            CONTACT_BOOK_V1
                .decode::<Contacts>(&std::fs::read(&path)?)
                .is_err()
        );
        // Pre-hardening books carry a pin but no independent device-confirmation time.
        let mut earlier = serde_json::to_value(alice.contacts()?)?;
        earlier[bob.card.fingerprint()]
            .as_object_mut()
            .unwrap()
            .remove("confirmed_at");
        std::fs::write(&path, CONTACT_BOOK_V1.encode(&earlier)?)?;
        assert!(
            alice
                .contacts()?
                .resolve("Bob")?
                .1
                .for_encryption()
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn fingerprint_selectors_never_fall_back_to_legacy_aliases() -> Result<()> {
        let home = tempdir()?;
        let (local, local_device) =
            create(home.path(), "Local", &Recovery::derive(&new_phrase()?)?)?;
        let (peer, device) = create(home.path(), "Peer", &Recovery::derive(&new_phrase()?)?)?;
        let card = peer.introduction(&device)?;
        let fingerprint = peer.card.fingerprint();
        let grouped = (0..fingerprint.len())
            .step_by(4)
            .map(|i| fingerprint[i..i + 4].to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join(" ");
        for alias in [&grouped[..], &fingerprint.to_ascii_uppercase(), fingerprint] {
            assert!(local.import(&card, Some(alias)).is_err());
        }
        let mut book = local.contacts()?;
        let mut legacy = Contact::new(&grouped, local.card.head(), true);
        legacy.branches.insert(
            local.card.head().into(),
            Branch::Evidence(hex::encode(local.card.evidence())),
        );
        book.0.insert(local.card.fingerprint().into(), legacy);
        local.save_contact_state(&book)?;
        assert!(local.contacts()?.resolve(&grouped).is_err());

        local.import(&card, Some("Peer One"))?;
        local.confirm_device(&grouped, peer.card.head())?;
        let book = local.contacts()?;
        assert_eq!(
            book.resolve(&grouped)?.1.for_encryption()?.fingerprint(),
            fingerprint
        );
        assert_eq!(book.resolve("Peer One")?.0, fingerprint);
        let mut ciphertext = Vec::new();
        local.encrypt(
            &local_device,
            &b"message"[..],
            Destination::Stream(&mut ciphertext),
            "test",
            &[grouped],
            false,
        )?;
        let mut plaintext = Vec::new();
        ReaderIdentity::daily(&peer, &device)?.decrypt(
            &ciphertext[..],
            Destination::Stream(&mut plaintext),
            |_| Ok(()),
        )?;
        assert_eq!(plaintext, b"message");
        Ok(())
    }

    #[test]
    fn full_book_persists_conflicts_and_preserves_existing_pins() -> Result<()> {
        let home = tempdir()?;
        let own_root = Recovery::derive(&new_phrase()?)?;
        let bob_root = Recovery::derive(&new_phrase()?)?;
        let (alice, alice_device) = create(home.path(), "Alice", &own_root)?;
        let (bob, bob_device) = create(home.path(), "Bob", &bob_root)?;
        let id = bob.card.fingerprint();
        alice.import(&bob.introduction(&bob_device)?, None)?;
        alice.confirm_device("Bob", bob.card.head())?;
        let book_size = std::fs::metadata(alice.contacts_path())?.len() as usize;
        let (replacement, fork) = Device::enroll(&bob_root, "Bob")?;
        let issued = now()?;
        let intro = signed::sign(
            &Introduction {
                kind: CONTACT_KIND.into(),
                issued,
                expires: issued + VALIDITY,
                evidence: fork.evidence().to_vec(),
            },
            &replacement.signer()?,
        )?;

        // Set the admission limit to the exact size of this real, pinned book.
        // Exercise the same locked transaction used by import and by file verification.
        for incoming in [
            Some(ImportedCard {
                bytes: &intro,
                alias: None,
                retired_head: None,
                expires: issued + VALIDITY,
            }),
            None,
        ] {
            assert!(!alice.record_branch(&fork, incoming, book_size)?);
            let reopened = Profile::load(home.path(), alice.card.fingerprint())?;
            let book = reopened.contacts()?;
            let contact = book.by_root(id).unwrap();
            assert!(contact.conflicted() && contact.for_encryption().is_err());
            assert_eq!(contact.selected_head(), Some(bob.card.head()));
            assert_eq!(contact.branches()?.len(), 1);
            assert!(reopened.confirm_device("Bob", id).is_err());
            reopened.confirm_device("Bob", bob.card.head())?;
            assert!(
                reopened
                    .contacts()?
                    .by_root(id)
                    .unwrap()
                    .for_encryption()
                    .is_ok()
            );
        }

        // The owner's first competing branch also needs room for its local checkpoint.
        let (_, own_fork) = Device::enroll(&own_root, "Replacement")?;
        assert!(!alice.record_branch(&own_fork, None, book_size)?);
        let reopened = Profile::load(home.path(), alice.card.fingerprint())?;
        let contacts = reopened.contacts()?;
        let own = contacts.by_root(alice.card.fingerprint()).unwrap();
        assert!(own.conflicted());
        let visible = own.branches()?;
        assert_eq!(visible.len(), 1);
        assert!(visible[0].head() == alice.card.head());
        let error = reopened.introduction(&alice_device).unwrap_err();
        let conflict = error.downcast_ref::<OwnDeviceConflict>().unwrap();
        assert_eq!(conflict.fingerprint, alice.card.fingerprint());
        assert!(error.to_string().contains("list may be incomplete"));
        assert!(error.to_string().contains("cannot explain the conflict"));
        reopened.confirm_device(alice.card.fingerprint(), alice.card.head())?;
        assert!(reopened.introduction(&alice_device).is_ok());
        Ok(())
    }
}
