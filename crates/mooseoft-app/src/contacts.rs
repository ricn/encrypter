use crate::*;
use anyhow::{Context, Result, bail, ensure};
use mooseoft_identity::{check_name, signed};
use mooseoft_platform::{lock_home, replace_state};
use serde::{Deserialize, Serialize};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};
use std::{collections::BTreeMap, fs::File, io::ErrorKind, path::PathBuf};

const VALIDITY: u64 = 30 * 86400;
const CONTACT_KIND: &str = "mooseoft.contact.v1";
const BOOK_LIMIT: usize = 4 * 1024 * 1024;
// A full book must still admit the owner's first conflict. Reserve space for its
// hex-encoded local checkpoint (at most 128 KiB) and trust flags on existing entries.
const BOOK_STATE_LIMIT: usize = BOOK_LIMIT + 256 * 1024;
const BRANCH_LIMIT: usize = 32;

struct ImportedCard<'a> {
    bytes: &'a [u8],
    expires: u64,
    alias: Option<&'a str>,
}

#[derive(Serialize_tuple, Deserialize_tuple)]
struct Introduction {
    kind: String,
    issued: u64,
    expires: u64,
    evidence: String,
}

fn inspect(bytes: &[u8]) -> Result<(Card, u64)> {
    let record = signed::Signed::parse(bytes)?;
    let intro: Introduction = record.payload()?;
    let card = Card::verify(&hex::decode(intro.evidence)?)?;
    record.verify(&card.signer()?)?;
    ensure!(
        intro.kind == CONTACT_KIND && intro.expires.checked_sub(intro.issued) == Some(VALIDITY),
        "invalid contact validity period"
    );
    Ok((card, intro.expires))
}

#[derive(Clone, Serialize, Deserialize)]
enum Branch {
    Introduction(String),
    Evidence(String),
}

impl Branch {
    fn inspect(&self) -> Result<(Card, u64)> {
        match self {
            Self::Introduction(bytes) => inspect(&hex::decode(bytes)?),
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
}

impl Contact {
    fn new(alias: &str, selected: &str, pinned: bool) -> Self {
        Self {
            alias: alias.into(),
            branches: BTreeMap::new(),
            selected: Some(selected.into()),
            pinned,
            conflicted: false,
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
        ensure!(
            !self.conflicted,
            "contact has conflicting membership; verify the precise branch"
        );
        ensure!(
            self.pinned,
            "verify this contact's fingerprint before encryption"
        );
        let (card, expires) = self.snapshot()?;
        ensure!(
            Self::is_fresh(expires, now()?),
            "contact needs updating; import a fresh contact card"
        );
        Ok(card)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Contacts(BTreeMap<String, Contact>);

impl Contacts {
    pub fn entries(&self) -> impl Iterator<Item = (&String, &Contact)> {
        self.0.iter()
    }
    pub fn by_root(&self, id: &str) -> Option<&Contact> {
        self.0.get(id)
    }
    pub fn resolve(&self, who: &str) -> Result<(&String, &Contact)> {
        if let Ok(id) = parse_fingerprint(who) {
            return self
                .0
                .get_key_value(&id)
                .context("contact fingerprint not found");
        }
        self.0
            .iter()
            .find(|(_, c)| c.alias == who)
            .context("contact not found")
    }
}

impl Profile {
    pub(crate) fn signing_contacts(&self) -> Result<Contacts> {
        let book = self.contacts()?;
        if let Some(own) = book.by_root(self.card.fingerprint()) {
            ensure!(
                !own.conflicted() && own.selected_head() == Some(self.card.head()),
                "resolve your identity's membership conflict before signing"
            );
        }
        Ok(book)
    }

    pub fn introduction(&self, device: &Device) -> Result<Vec<u8>> {
        device.validate(&self.card)?;
        self.signing_contacts()?;
        let issued = now()?;
        signed::sign(
            &Introduction {
                kind: CONTACT_KIND.into(),
                issued,
                expires: issued + VALIDITY,
                evidence: hex::encode(self.card.evidence()),
            },
            &device.signer(),
        )
    }
    fn contacts_path(&self) -> PathBuf {
        self.home
            .join(format!("{}.contacts", self.card.fingerprint()))
    }

    pub fn contacts(&self) -> Result<Contacts> {
        match File::open(self.contacts_path()) {
            Ok(file) => Ok(serde_json::from_slice(&bounded_read(
                file,
                BOOK_STATE_LIMIT,
            )?)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Contacts::default()),
            Err(e) => Err(e.into()),
        }
    }

    // Called under the home lock for trust-only changes, including fallback
    // when a new branch exceeds the evidence quota.
    fn save_contact_state(&self, book: &Contacts) -> Result<()> {
        let bytes = serde_json::to_vec(book)?;
        ensure!(
            bytes.len() <= BOOK_STATE_LIMIT,
            "contact state size limit reached"
        );
        replace_state(&self.contacts_path(), &bytes)
    }

    pub fn import(&self, bytes: &[u8], alias: Option<&str>) -> Result<Card> {
        let (card, expires) = inspect(bytes)?;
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
            }),
            BOOK_LIMIT,
        )?;
        ensure!(
            retained,
            "contact storage limit reached; encryption is paused"
        );
        Ok(card)
    }

    /// A signed package can reveal a second root-authorized branch, even if it
    /// carries no freshness assertion suitable for encrypting a new file.
    pub(crate) fn observe_sender_locked(&self, sender: &Card, guard: &File) -> Result<()> {
        if sender.head() == self.card.head() {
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

    /// Returns false when the conflict was saved but the new evidence did not fit.
    fn record_branch(
        &self,
        card: &Card,
        import: Option<ImportedCard<'_>>,
        evidence_limit: usize,
    ) -> Result<bool> {
        let guard = lock_home(&self.home)?;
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
        if book.by_root(id).is_none() {
            let contact = if id == self.card.fingerprint() {
                ensure!(
                    head != self.card.head(),
                    "this is your own current identity"
                );
                let mut own = Contact::new(id, self.card.head(), true);
                own.branches.insert(
                    self.card.head().into(),
                    Branch::Evidence(hex::encode(self.card.evidence())),
                );
                own
            } else if let Some(intro) = &import {
                let name = intro.alias.unwrap_or(&card.state().name);
                check_name(name)?;
                ensure!(
                    parse_fingerprint(name).is_err() && book.resolve(name).is_err(),
                    "contact name already used or ambiguous; supply --as"
                );
                Contact::new(name, head, false)
            } else {
                return Ok(true);
            };
            book.0.insert(id.into(), contact);
        }
        let contact = book.0.get_mut(id).context("missing contact")?;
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
                    return Ok(true);
                }
                Branch::Introduction(hex::encode(intro.bytes))
            }
            None if previous.is_some() => return Ok(true),
            None => Branch::Evidence(hex::encode(card.evidence())),
        };
        let refreshing = previous.is_some();
        contact.branches.insert(head.into(), branch);
        let path = self.contacts_path();
        let bytes = serde_json::to_vec(&book)?;
        // A same-size refresh still works after a trust-only edit used the reserve.
        if bytes.len() <= evidence_limit
            || (refreshing && bytes.len() as u64 <= std::fs::metadata(&path)?.len())
        {
            replace_state(&path, &bytes)?;
            return Ok(true);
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

    pub fn verify_contact(
        &self,
        who: &str,
        fingerprint: &str,
        checkpoint: Option<(&str, &str)>,
    ) -> Result<()> {
        let _lock = lock_home(&self.home)?;
        let mut book = self.contacts()?;
        let fingerprint = parse_fingerprint(fingerprint)?;
        let (id, _) = book.resolve(who)?;
        ensure!(*id == fingerprint, "independent fingerprint does not match");
        let contact = book.0.get_mut(&fingerprint).context("contact missing")?;
        if let Some((generation, head)) = checkpoint {
            let bytes = contact
                .branches
                .get(head)
                .context("unknown membership head")?;
            let (card, _) = bytes.inspect()?;
            ensure!(
                card.fingerprint() == fingerprint
                    && card.head() == head
                    && card.state().generation == generation,
                "checkpoint does not match this branch"
            );
            contact.selected = Some(head.into());
            contact.conflicted = false;
        } else if contact.conflicted {
            bail!(
                "compare the owner's generation and head, then supply both to resolve the conflict"
            );
        }
        contact.pinned = true;
        self.save_contact_state(&book)
    }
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
        local.verify_contact(&grouped, &grouped, None)?;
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
        alice.verify_contact("Bob", id, None)?;
        let book_size = std::fs::metadata(alice.contacts_path())?.len() as usize;
        let (replacement, fork) = Device::enroll(&bob_root, "Bob")?;
        let issued = now()?;
        let intro = signed::sign(
            &Introduction {
                kind: CONTACT_KIND.into(),
                issued,
                expires: issued + VALIDITY,
                evidence: hex::encode(fork.evidence()),
            },
            &replacement.signer(),
        )?;

        // Set the admission limit to the exact size of this real, pinned book.
        // Exercise the same locked transaction used by import and by file verification.
        for incoming in [
            Some(ImportedCard {
                bytes: &intro,
                alias: None,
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
            assert!(reopened.verify_contact("Bob", id, None).is_err());
            reopened.verify_contact(
                "Bob",
                id,
                Some((&bob.card.state().generation, bob.card.head())),
            )?;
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
        assert!(reopened.introduction(&alice_device).is_err());
        reopened.verify_contact(
            alice.card.fingerprint(),
            alice.card.fingerprint(),
            Some((&alice.card.state().generation, alice.card.head())),
        )?;
        assert!(reopened.introduction(&alice_device).is_ok());
        Ok(())
    }
}
