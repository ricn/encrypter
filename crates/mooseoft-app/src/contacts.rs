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
        self.0
            .get_key_value(who)
            .or_else(|| self.0.iter().find(|(_, c)| c.alias == who))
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
            Ok(file) => Ok(serde_json::from_slice(&bounded_read(file, BOOK_LIMIT)?)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Contacts::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn edit_contacts<T>(&self, edit: impl FnOnce(&mut Contacts) -> Result<T>) -> Result<T> {
        let _lock = lock_home(&self.home)?;
        let mut book = self.contacts()?;
        let result = edit(&mut book)?;
        let bytes = serde_json::to_vec(&book)?;
        ensure!(bytes.len() <= BOOK_LIMIT, "contact book size limit reached");
        replace_state(&self.contacts_path(), &bytes)?;
        Ok(result)
    }

    pub fn import(&self, bytes: &[u8], alias: Option<&str>) -> Result<Card> {
        let (card, expiry) = inspect(bytes)?;
        ensure!(
            now()? >= expiry - VALIDITY,
            "contact card issued in the future"
        );
        if card.fingerprint() == self.card.fingerprint() {
            self.observe_sender(&card)?;
            ensure!(
                self.contacts()?.by_root(card.fingerprint()).is_some(),
                "this is your own current identity"
            );
        }
        let id = card.fingerprint();
        let remembered = self.edit_contacts(|book| {
            let name = alias.unwrap_or(&card.state().name);
            if !book.0.contains_key(id) {
                check_name(name)?;
                ensure!(
                    book.resolve(name).is_err()
                        && mooseoft_identity::check_hex::<32>(name).is_err(),
                    "contact name already used or ambiguous; supply --as"
                );
            }
            let contact = book.0.entry(id.into()).or_insert_with(|| Contact {
                alias: name.into(),
                branches: BTreeMap::new(),
                selected: Some(card.head().into()),
                pinned: false,
                conflicted: false,
            });
            if let Some(old) = contact.branches.get(card.head()) {
                if old.inspect()?.1 >= expiry {
                    return Ok(true);
                }
            } else if !contact.branches.is_empty() {
                contact.conflicted = true;
                if contact.branches.len() >= 32 {
                    return Ok(false);
                }
            }
            contact
                .branches
                .insert(card.head().into(), Branch::Introduction(hex::encode(bytes)));
            Ok(true)
        })?;
        ensure!(
            remembered,
            "contact branch limit reached; encryption is paused"
        );
        Ok(card)
    }

    /// A signed package can reveal a second root-authorized branch, even if it
    /// carries no freshness assertion suitable for encrypting a new file.
    pub(crate) fn observe_sender(&self, sender: &Card) -> Result<()> {
        let known = self.contacts()?;
        if sender.head() == self.card.head()
            || known
                .by_root(sender.fingerprint())
                .is_some_and(|c| c.branches.contains_key(sender.head()))
        {
            return Ok(());
        }
        if sender.fingerprint() != self.card.fingerprint()
            && known.by_root(sender.fingerprint()).is_none()
        {
            return Ok(());
        }
        self.edit_contacts(|book| {
            if sender.fingerprint() == self.card.fingerprint() {
                book.0
                    .entry(sender.fingerprint().into())
                    .or_insert_with(|| Contact {
                        alias: self.card.fingerprint().into(),
                        selected: Some(self.card.head().into()),
                        pinned: true,
                        conflicted: false,
                        branches: BTreeMap::from([(
                            self.card.head().into(),
                            Branch::Evidence(hex::encode(self.card.evidence())),
                        )]),
                    });
            }
            let c = book
                .0
                .get_mut(sender.fingerprint())
                .context("missing contact")?;
            if !c.branches.contains_key(sender.head()) {
                c.conflicted = true;
                if c.branches.len() >= 32 {
                    return Ok(());
                }
                c.branches.insert(
                    sender.head().into(),
                    Branch::Evidence(hex::encode(sender.evidence())),
                );
            }
            Ok(())
        })
    }

    pub fn verify_contact(
        &self,
        who: &str,
        fingerprint: &str,
        checkpoint: Option<(&str, &str)>,
    ) -> Result<()> {
        self.edit_contacts(|book| {
            let (id, _) = book.resolve(who)?;
            ensure!(id == fingerprint, "independent fingerprint does not match");
            let contact = book.0.get_mut(fingerprint).context("contact missing")?;
            if let Some((generation, head)) = checkpoint {
                let bytes = contact.branches.get(head).context("unknown membership head")?;
                let (card, _) = bytes.inspect()?;
                ensure!(card.fingerprint() == fingerprint && card.head() == head && card.state().generation == generation,
                    "checkpoint does not match this branch");
                contact.selected = Some(head.into());
                contact.conflicted = false;
            } else if contact.conflicted {
                bail!("compare the owner's generation and head, then supply both to resolve the conflict");
            }
            contact.pinned = true;
            Ok(())
        })
    }
}
