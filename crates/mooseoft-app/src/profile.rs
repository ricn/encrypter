use crate::{
    local_format::{MANAGED_PROFILE_V2, PROFILE_V1},
    *,
};
use anyhow::{Context, Result, ensure};
use mooseoft_identity::{Credentials, check_hex};
use mooseoft_platform::{Protected, lock_home, open_home, open_state};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentPolicy {
    authority: String,
    revision: u64,
    signed: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored<C = Protected> {
    evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    company_policy: Option<EnrollmentPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    self_retirement: Option<Retirement>,
    credentials: C,
}

impl Stored {
    fn encode(&self) -> Result<Vec<u8>> {
        if self.company_policy.is_some() {
            MANAGED_PROFILE_V2.encode(self)
        } else {
            PROFILE_V1.encode(self)
        }
    }
}

impl<C> Stored<C> {
    fn check_policy_version(&self, version: u64) -> Result<()> {
        ensure!(
            self.company_policy.is_some() == (version == 2),
            "company policy missing or inconsistent with the profile version"
        );
        Ok(())
    }

    fn policy(&self) -> Result<Option<CompanyPolicy>> {
        self.company_policy
            .as_ref()
            .map(|enrolled| {
                let policy = CompanyPolicy::verify(&hex::decode(&enrolled.signed)?)?;
                ensure!(
                    policy.issuer == enrolled.authority && policy.revision == enrolled.revision,
                    "stored policy differs from the enrolled authority or revision"
                );
                Ok(policy)
            })
            .transpose()
    }
}

/// Local policy status for display. Publication always resolves the recipient again.
pub enum CompanyRecoveryDevice {
    ThisProfile,
    VerifiedContact { code: String, renew_before: String },
    NeedsConfirmation,
    Unavailable(anyhow::Error),
}

pub struct Profile {
    pub card: Card,
    company_policy: Option<CompanyPolicy>,
    pub(crate) machine: provision::Machine,
    pub(crate) replacement: Option<Vec<u8>>,
    protected: Protected,
    pub(crate) home: PathBuf,
}

#[derive(Default)]
pub struct ProfileInventory {
    pub available: Vec<Profile>,
    pub unavailable: Vec<UnavailableProfile>,
}

pub type FileRevision = Result<(u64, std::time::SystemTime), std::io::ErrorKind>;

impl ProfileInventory {
    /// Compare the files in the selected store without loading credentials or verifying cards.
    pub fn folder_state(home: &Path) -> Result<std::collections::BTreeMap<PathBuf, FileRevision>> {
        let dir = open_home(home, false)?;
        let mut files = std::collections::BTreeMap::new();
        for entry in dir.entries()? {
            let entry = entry?;
            let path = home.join(entry.file_name());
            if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("profile" | "contacts")
            ) {
                let revision = entry
                    .metadata()
                    .and_then(|m| Ok((m.len(), m.modified()?.into_std())))
                    .map_err(|e| e.kind());
                files.insert(path, revision);
            }
        }
        Ok(files)
    }
}

pub struct UnavailableProfile {
    pub path: PathBuf,
    pub error: anyhow::Error,
}

impl UnavailableProfile {
    pub fn is_prototype(&self) -> bool {
        is_prototype(&self.error)
    }
}

fn is_prototype(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref(),
        Some(UnsupportedLocalFormat::PrototypeProfile)
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod enrollment;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn default_home() -> Result<PathBuf> {
    mooseoft_platform::default_home(enrollment::reconcile_legacy)
}

fn lock_profile_home(home: &Path) -> Result<File> {
    let guard = lock_home(home)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    enrollment::reconcile(home).context("could not finish the pending native enrollment")?;
    Ok(guard)
}

impl Profile {
    pub fn company_policy(&self) -> Option<&CompanyPolicy> {
        self.machine
            .approval()
            .map(|a| &a.policy)
            .or(self.local_policy())
    }

    pub(crate) fn local_policy(&self) -> Option<&CompanyPolicy> {
        self.company_policy.as_ref()
    }

    pub fn company_recovery_device(&self) -> Result<CompanyRecoveryDevice> {
        let policy = self
            .company_policy()
            .context("no company recovery policy installed")?;
        if let Some(active) = self.machine.approval() {
            if let Err(e) = self.authorize_machine() {
                return Ok(CompanyRecoveryDevice::Unavailable(e));
            }
            return Ok(CompanyRecoveryDevice::VerifiedContact {
                code: active.card.head().to_owned(),
                renew_before: crate::contacts::format_deadline(active.deadline())?,
            });
        }
        let book = self.contacts()?;
        let card = match self.resolve_company_recipient(policy, &book) {
            Ok(card) => card,
            Err(error) if error.is::<DeviceConfirmationRequired>() => {
                return Ok(CompanyRecoveryDevice::NeedsConfirmation);
            }
            Err(error) => return Ok(CompanyRecoveryDevice::Unavailable(error)),
        };
        if policy.recipient == self.card.fingerprint() {
            return Ok(CompanyRecoveryDevice::ThisProfile);
        }
        let contact = book
            .by_root(&policy.recipient)
            .context("missing recovery contact")?;
        Ok(CompanyRecoveryDevice::VerifiedContact {
            code: card.head().to_owned(),
            renew_before: contact.renew_before()?,
        })
    }

    pub(crate) fn self_retirement(&self) -> Result<Option<Retirement>> {
        Ok(read_stored(&self.path())?.self_retirement)
    }

    /// Caller holds the home lock. Persist the restrictive result before the contact book.
    pub(crate) fn record_self_retirement(&self, retirement: Retirement) -> Result<()> {
        let path = self.path();
        let mut stored = read_stored(&path)?;
        ensure!(
            stored.evidence == hex::encode(self.card.evidence()),
            "device changed; reopen the profile"
        );
        if stored.self_retirement != Some(retirement)
            && stored.self_retirement != Some(Retirement::ExposedIdentity)
        {
            stored.self_retirement = Some(retirement);
            mooseoft_platform::replace_state(&path, &stored.encode()?)?;
        }
        Ok(())
    }

    pub(crate) fn check_current_policy(&self) -> Result<()> {
        let current = read_stored(&self.path())?;
        ensure!(
            current.evidence == hex::encode(self.card.evidence()),
            "device changed; reopen the profile"
        );
        ensure!(
            current.policy()? == self.company_policy,
            "company recovery policy changed; reopen the profile and review the current recipient"
        );
        Ok(())
    }

    pub fn issue_company_policy(
        &self,
        authority: &Recovery,
        recipient: Option<&str>,
        revision: u64,
    ) -> Result<Vec<u8>> {
        ensure!(
            authority.fingerprint() == self.card.fingerprint(),
            "the policy authority words must match the selected identity"
        );
        let _lock = lock_profile_home(&self.home)?;
        let book = self.signing_contacts()?;
        let card = match recipient {
            Some(who) => book.recipient_card(who)?,
            None => self.card.clone(),
        };
        authority.sign_company_policy(&card, revision)
    }

    /// Reject a per-profile installation before asking the user to review it.
    pub fn check_policy_install(&self) -> Result<()> {
        ensure!(
            !self.is_managed(),
            "Managed by your organization. Only IT can change company recovery"
        );
        Ok(())
    }

    pub fn install_company_policy(&mut self, bytes: &[u8], trusted_issuer: &str) -> Result<()> {
        let policy = CompanyPolicy::verify_authority(bytes, trusted_issuer)?;
        let _lock = lock_profile_home(&self.home)?;
        let _machine = self.authorize_machine()?;
        self.check_policy_install()?;
        let path = self.path();
        let mut stored = read_stored(&path)?;
        ensure!(
            stored.evidence == hex::encode(self.card.evidence()),
            "device changed; reopen the profile"
        );
        if let Some(old) = stored.policy()? {
            ensure!(
                old.issuer == policy.issuer,
                "this profile is enrolled with another company authority"
            );
            ensure!(
                old == policy || policy.revision > old.revision,
                "older or conflicting company policy revision"
            );
        }
        self.resolve_company_recipient(&policy, &self.signing_contacts()?)?;
        stored.company_policy = Some(EnrollmentPolicy {
            authority: policy.issuer.clone(),
            revision: policy.revision,
            signed: hex::encode(bytes),
        });
        mooseoft_platform::replace_state(&path, &stored.encode()?)?;
        self.company_policy = Some(policy);
        Ok(())
    }

    pub(crate) fn resolve_company_recipient(
        &self,
        policy: &CompanyPolicy,
        book: &Contacts,
    ) -> Result<Card> {
        if let Some(active) = self.machine.approval() {
            ensure!(policy == &active.policy, "managed recovery policy mismatch");
            return Ok(active.card.clone());
        }
        let card = if self.card.fingerprint() == policy.recipient {
            self.card.clone()
        } else {
            book.by_root(&policy.recipient)
                .context("import and verify the company recovery contact card first")?
                .for_encryption_with_selector(&policy.recipient)
                .context("company recovery contact needs attention")?
        };
        policy.check_recipient(&card)?;
        Ok(card)
    }

    pub fn path(&self) -> PathBuf {
        profile_path(&self.home, self.card.fingerprint())
    }

    pub fn create(
        home: &Path,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
    ) -> Result<Self> {
        Self::create_replacement(home, name, owner, vault, None)
    }

    /// Preflight for interactive recovery. Enrollment repeats this check under the home lock.
    pub fn ensure_new(home: &Path, id: &str) -> Result<()> {
        check_hex::<32>(id)?;
        ensure!(
            !profile_path(home, id).try_exists()?,
            "This identity already exists in this folder. Recover in a new profile folder using --home."
        );
        Ok(())
    }

    pub fn create_replacement(
        home: &Path,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
        lost_device: Option<&str>,
    ) -> Result<Self> {
        let _lock = lock_profile_home(home)?;
        Self::ensure_new(home, &owner.fingerprint())?;
        let (device, card) = Device::enroll(owner, name)?;
        let replacement = lost_device
            .map(|head| owner.authorize_replacement(head, &card))
            .transpose()?;
        Self::install(home, device, card, replacement, vault, None)
    }

    /// Company roles whose exposed keys require new policy material before enrollment.
    pub fn replacement_setup_guidance(&self) -> Option<&'static str> {
        let policy = self.company_policy()?;
        let id = self.card.fingerprint();
        if policy.issuer == id {
            Some(
                "Set up a new company policy authority, issue a policy for a recovery recipient whose keys are still private, and enroll a fresh profile in this folder. Confirm the new authority's fingerprint independently when protecting old archives.",
            )
        } else if policy.recipient == id {
            Some(
                "Have the company authority issue a higher policy revision for a new recovery recipient, then enroll a fresh profile in this folder.",
            )
        } else {
            None
        }
    }

    pub fn create_after_exposure(
        &self,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
    ) -> Result<Self> {
        let _lock = lock_profile_home(&self.home)?;
        ensure!(
            self.contacts()?
                .by_root(self.card.fingerprint())
                .is_some_and(Contact::retired),
            "retire the exposed identity before replacing it"
        );
        ensure!(
            !profile_path(&self.home, &owner.fingerprint()).try_exists()?,
            "choose fresh recovery words"
        );
        let prior = read_stored(&self.path())?;
        ensure!(
            prior.policy()? == self.company_policy,
            "company policy changed; reopen the profile before replacing it"
        );
        if let Some(steps) = self.replacement_setup_guidance() {
            anyhow::bail!("{steps}");
        }
        let (device, card) = Device::enroll(owner, name)?;
        Self::install(&self.home, device, card, None, vault, prior.company_policy)
    }

    fn install(
        home: &Path,
        device: Device,
        card: Card,
        replacement: Option<Vec<u8>>,
        vault: Option<SecretString>,
        company_policy: Option<EnrollmentPolicy>,
    ) -> Result<Self> {
        let path = profile_path(home, card.fingerprint());
        let bytes = Zeroizing::new(serde_json::to_vec(device.credentials())?);
        // Each enrollment has a fresh random generation, including words-only restores.
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let external = vault.is_none();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if external {
            enrollment::begin(home, &card)?;
        }
        let publish_profile = || -> Result<Stored> {
            let protected = Protected::seal(&store_id(&card), &bytes, vault)?;
            #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
            if external {
                native_tests::after_native_seal(&card);
            }
            #[cfg(all(test, windows))]
            if matches!(protected, Protected::Dpapi(_)) {
                dpapi_tests::after_seal();
            }
            let stored = Stored {
                evidence: hex::encode(card.evidence()),
                replacement: replacement.as_ref().map(hex::encode),
                company_policy,
                self_retirement: None,
                credentials: protected,
            };
            mooseoft_platform::create_state(&path, &stored.encode()?)?;
            Ok(stored)
        };
        let result = publish_profile();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if external {
            enrollment::reconcile(home).with_context(|| match &result {
                Ok(_) => "profile saved; reopen the profile to finish native enrollment".to_owned(),
                Err(error) => format!(
                    "enrollment failed ({error:#}); reopen this home to finish credential cleanup"
                ),
            })?;
        }
        let stored = result?;
        Ok(Self {
            card,
            replacement,
            company_policy: stored.policy()?,
            machine: provision::Machine::snapshot(),
            protected: stored.credentials,
            home: home.into(),
        })
    }

    pub fn list(home: &Path) -> Result<Vec<Self>> {
        let inventory = Self::discover(home)?;
        if let Some(issue) = inventory
            .unavailable
            .into_iter()
            .find(|issue| inventory.available.is_empty() || !issue.is_prototype())
        {
            return Err(issue.error.context(issue.path.display().to_string()));
        }
        Ok(inventory.available)
    }

    pub fn discover(home: &Path) -> Result<ProfileInventory> {
        let mut inventory = ProfileInventory::default();
        let dir = match open_home(home, false) {
            Err(e) if is_missing(&e) => return Ok(inventory),
            result => result?,
        };
        // An empty profile folder needs no lock or enrollment cleanup.
        if dir.entries()?.next().transpose()?.is_none() {
            return Ok(inventory);
        }
        let _lock = lock_profile_home(home)?;
        for entry in dir.entries()? {
            let path = home.join(entry?.file_name());
            if path.extension().is_some_and(|e| e == "profile") {
                let result = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("invalid profile filename")
                    .and_then(|id| Self::load_locked(home, id));
                match result {
                    Ok(profile) => inventory.available.push(profile),
                    Err(error) => inventory
                        .unavailable
                        .push(UnavailableProfile { path, error }),
                }
            }
        }
        inventory
            .available
            .sort_by(|a, b| a.card.fingerprint().cmp(b.card.fingerprint()));
        inventory.unavailable.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(inventory)
    }

    pub fn load(home: &Path, id: &str) -> Result<Self> {
        check_hex::<32>(id)?;
        if open_home(home, false)?
            .entries()?
            .next()
            .transpose()?
            .is_none()
        {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
        }
        let _lock = lock_profile_home(home)?;
        Self::load_locked(home, id)
    }

    pub(crate) fn load_locked(home: &Path, id: &str) -> Result<Self> {
        check_hex::<32>(id)?;
        let stored = read_stored(&profile_path(home, id))?;
        let evidence = hex::decode(&stored.evidence)?;
        let card = Card::verify(&evidence)?;
        let replacement = stored.replacement.as_ref().map(hex::decode).transpose()?;
        if let Some(proof) = &replacement {
            card.replaced_device(proof)?;
        }
        ensure!(card.fingerprint() == id, "profile fingerprint mismatch");
        let profile = Self {
            card,
            replacement,
            company_policy: stored.policy()?,
            machine: provision::Machine::snapshot(),
            protected: stored.credentials,
            home: home.into(),
        };
        // Carry forward retirements recorded by clients that stored them only in the book.
        if stored.self_retirement.is_none() {
            profile.migrate_self_retirement()?;
        }
        Ok(profile)
    }

    pub(crate) fn find_locked(home: &Path, id: &str) -> Result<Option<Self>> {
        match Self::load_locked(home, id) {
            Err(e) if is_missing(&e) => Ok(None),
            result => result.map(Some),
        }
    }

    /// Paper-only recovery can proceed without a usable local identity.
    /// Errors in current trust records still block recovery.
    pub fn find_for_recovery(home: &Path, id: &str) -> Result<Option<Self>> {
        match Self::load(home, id) {
            Ok(p) => Ok(Some(p)),
            Err(e) if is_missing(&e) || e.is::<UnsupportedCredentials>() || is_prototype(&e) => {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    pub fn select(home: &Path, id: Option<&str>) -> Result<Self> {
        if let Some(id) = id {
            return Self::load(home, id);
        }
        let mut profiles = Self::list(home)?;
        ensure!(!profiles.is_empty(), "create or recover an identity first");
        ensure!(
            profiles.len() == 1,
            "select an active identity with --identity FINGERPRINT"
        );
        Ok(profiles.pop().expect("one profile"))
    }

    pub fn is_vault(&self) -> bool {
        self.protected.is_vault()
    }

    pub fn unlock(&self, passphrase: Option<SecretString>) -> Result<Device> {
        let bytes = self.protected.open(&store_id(&self.card), passphrase)?;
        let credentials: Credentials = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid device credentials"))?;
        credentials.open(&self.card)
    }
}

pub(crate) fn is_missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

#[derive(Debug, thiserror::Error)]
#[error("Unsupported device credentials. Use a new profile folder to start over.")]
struct UnsupportedCredentials;

fn read_stored(path: &Path) -> Result<Stored> {
    let bytes = bounded_read(open_state(path)?, 192 * 1024)?;
    let version = PROFILE_V1.read_version(&bytes)?;
    let format = if version == 2 {
        MANAGED_PROFILE_V2
    } else {
        PROFILE_V1
    };
    let stored: Stored = match format.decode_version(&bytes, version) {
        Ok(stored) => stored,
        Err(_) if format.is_retired_profile(&bytes, version) => {
            return Err(UnsupportedLocalFormat::PrototypeProfile.into());
        }
        Err(_) => {
            // Only a foreign store may use the paper-only fallback. Decode the rest
            // of the profile normally so a credential error cannot hide policy damage.
            let raw = format.decode_version::<Stored<serde_json::Value>>(&bytes, version)?;
            raw.check_policy_version(version)?;
            raw.policy()?;
            let tag = match &raw.credentials {
                serde_json::Value::String(tag) => Some(tag),
                serde_json::Value::Object(fields) if fields.len() == 1 => fields.keys().next(),
                _ => None,
            };
            if tag.is_some_and(|t| !t.is_empty() && !Protected::recognizes_store(t)) {
                return Err(UnsupportedCredentials.into());
            }
            anyhow::bail!("invalid device credential record");
        }
    };
    stored.check_policy_version(version)?;
    Ok(stored)
}

fn profile_path(home: &Path, id: &str) -> PathBuf {
    home.join(format!("{id}.profile"))
}

fn store_id(card: &Card) -> String {
    format!("{}/{}", card.fingerprint(), card.state().generation)
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod native_tests;

#[cfg(all(test, windows))]
mod dpapi_tests;
