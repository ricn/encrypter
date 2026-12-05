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
enum SystemRetirement {
    Pending(String), // Root-signed public membership of the previous native-store generation.
    Complete,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentPolicy {
    authority: String,
    revision: u64,
    signed: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    company_policy: Option<EnrollmentPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    self_retirement: Option<Retirement>,
    credentials: Protected,
    sealed_reading_key: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    system_retirement: Option<SystemRetirement>,
}

impl Stored {
    fn encode(&self) -> Result<Vec<u8>> {
        if self.company_policy.is_some() {
            MANAGED_PROFILE_V2.encode(self)
        } else {
            PROFILE_V1.encode(self)
        }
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

    fn finish_cleanup(
        &mut self,
        path: &Path,
        current: &Card,
        replacement: Option<&[u8]>,
        remove: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        let Some(SystemRetirement::Pending(evidence)) = &self.system_retirement else {
            return Ok(());
        };
        let old = Card::verify(&hex::decode(evidence)?)?;
        let retired =
            current.replaced_device(replacement.context("Missing device retirement notice")?)?;
        ensure!(
            old.fingerprint() == current.fingerprint()
                && old.head() == retired
                && old.state().generation != current.state().generation,
            "Invalid system credential retirement"
        );
        mooseoft_platform::sync_parent(path)?;
        #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
        native_tests::interrupt_at("before removal");
        remove(&store_id(&old))?;
        #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
        native_tests::interrupt_at("after removal");
        self.system_retirement = Some(SystemRetirement::Complete);
        mooseoft_platform::replace_state(path, &self.encode()?)
    }
}

pub struct Profile {
    pub card: Card,
    company_policy: Option<CompanyPolicy>,
    pub(crate) replacement: Option<Vec<u8>>,
    protected: Protected,
    sealed_reading_key: Vec<u8>,
    system_retirement: Option<SystemRetirement>,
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
        matches!(
            self.error.downcast_ref(),
            Some(UnsupportedLocalFormat::PrototypeProfile)
        )
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod enrollment;

fn lock_profile_home(home: &Path) -> Result<File> {
    let guard = lock_home(home)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    enrollment::reconcile(home).context("could not finish the pending native enrollment")?;
    Ok(guard)
}

impl Profile {
    pub fn company_policy(&self) -> Option<&CompanyPolicy> {
        self.company_policy.as_ref()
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
            Some(who) => {
                let (root, contact) = book.resolve(who)?;
                let card = contact.for_encryption()?;
                ensure!(root == card.fingerprint(), "contact fingerprint mismatch");
                card
            }
            None => self.card.clone(),
        };
        authority.sign_company_policy(&card, revision)
    }

    pub fn install_company_policy(&mut self, bytes: &[u8], trusted_issuer: &str) -> Result<()> {
        let policy = CompanyPolicy::verify(bytes)?;
        ensure!(
            policy.issuer == parse_fingerprint(trusted_issuer)?,
            "policy signer differs from the independently supplied authority fingerprint"
        );
        let _lock = lock_profile_home(&self.home)?;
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
        let card = if self.card.fingerprint() == policy.recipient {
            self.card.clone()
        } else {
            book.by_root(&policy.recipient)
                .context("import and verify the company recovery contact card first")?
                .for_encryption()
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

    pub fn create_replacement(
        home: &Path,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
        lost_device: Option<&str>,
    ) -> Result<Self> {
        let _lock = lock_profile_home(home)?;
        ensure!(
            !profile_path(home, &owner.fingerprint()).try_exists()?,
            "This identity already exists in this folder. For a lost device, recover in a new profile folder using --home."
        );
        let (device, card) = Device::enroll(owner, name)?;
        let replacement = lost_device
            .map(|head| owner.authorize_replacement(head, &card))
            .transpose()?;
        Self::install(home, device, card, replacement, vault, None, None)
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
        Self::install(
            &self.home,
            device,
            card,
            None,
            vault,
            None,
            prior.company_policy,
        )
    }

    pub fn upgrade_encryption(
        &self,
        name: &str,
        owner: &Recovery,
        vault: Option<SecretString>,
    ) -> Result<Self> {
        let _lock = lock_profile_home(&self.home)?;
        let old = Self::load_locked(&self.home, &owner.fingerprint())?;
        ensure!(
            old.card.head() == self.card.head(),
            "The device changed. Reopen its profile to upgrade."
        );
        ensure!(
            old.card.needs_encryption_upgrade(),
            "This device already uses current signed encryption."
        );
        old.signing_contacts()?;
        let prior = old
            .open_device(vault.clone())
            .context("Unlock the existing device to upgrade its signed encryption.")?;
        let (device, card) = Device::enroll_with_age_key(owner, name, prior.reading())?;
        let replacement = owner.authorize_replacement(old.card.head(), &card)?;
        Self::install(
            &self.home,
            device,
            card,
            Some(replacement),
            vault,
            Some(&old),
            read_stored(&old.path())?.company_policy,
        )
    }

    fn install(
        home: &Path,
        device: Device,
        card: Card,
        replacement: Option<Vec<u8>>,
        vault: Option<SecretString>,
        previous: Option<&Profile>,
        company_policy: Option<EnrollmentPolicy>,
    ) -> Result<Self> {
        let path = profile_path(home, card.fingerprint());
        let bytes = Zeroizing::new(serde_json::to_vec(device.credentials())?);
        // Each enrollment has a fresh random generation, including words-only restores.
        let sealed_reading_key = device.seal_reading_key()?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let external = vault.is_none();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if external {
            enrollment::begin(home, &card)?;
        }
        let publish_profile = || -> Result<Stored> {
            let protected = Protected::seal(&store_id(&card), &bytes, vault)?;
            #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
            native_tests::interrupt_at("after native seal");
            let mut stored = Stored {
                evidence: hex::encode(card.evidence()),
                replacement: replacement.as_ref().map(hex::encode),
                company_policy,
                self_retirement: None,
                credentials: protected,
                sealed_reading_key,
                system_retirement: replacement.as_ref().map(|_| match previous {
                    Some(old) if old.protected.is_system_entry() => {
                        SystemRetirement::Pending(hex::encode(old.card.evidence()))
                    }
                    _ => SystemRetirement::Complete,
                }),
            };
            let bytes = stored.encode()?;
            if previous.is_some() {
                mooseoft_platform::replace_state(&path, &bytes)?;
                stored.finish_cleanup(&path, &card, replacement.as_deref(), Protected::remove_system_entry)
                .context("The upgrade is saved. Unlock the system secret store and reopen the device to finish retiring its previous credentials.")?;
            } else {
                mooseoft_platform::create_state(&path, &bytes)?;
            }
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
            protected: stored.credentials,
            sealed_reading_key: stored.sealed_reading_key,
            system_retirement: stored.system_retirement,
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
            protected: stored.credentials,
            sealed_reading_key: stored.sealed_reading_key,
            system_retirement: stored.system_retirement,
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

    pub fn find(home: &Path, id: &str) -> Result<Option<Self>> {
        match Self::load(home, id) {
            Ok(p) => Ok(Some(p)),
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
            {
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
        if matches!(self.system_retirement, Some(SystemRetirement::Pending(_)))
            || self.may_have_old_system_entry()
        {
            let _lock = lock_profile_home(&self.home)?;
            let path = self.path();
            let mut stored = read_stored(&path)?;
            ensure!(
                stored.evidence == hex::encode(self.card.evidence()),
                "The active device changed. Reopen its profile."
            );
            stored.finish_cleanup(&path, &self.card, self.replacement.as_deref(), Protected::remove_system_entry)
                .context("Unlock the system secret store to finish retiring the previous device credentials.")?;
        }
        self.open_device(passphrase)
    }

    fn may_have_old_system_entry(&self) -> bool {
        cfg!(any(target_os = "macos", target_os = "linux"))
            && self.system_retirement.is_none()
            && self.replacement.is_some()
    }

    // Earlier signed-v1 upgrades saved the retired head, but omitted its store generation.
    // A verified old membership supplies that missing identifier. An in-place upgrade is
    // distinguishable from a clean replacement by its retained daily age address.
    pub(crate) fn remember_previous_system_entry(&self, old: &Card, _lock: &File) -> Result<()> {
        if !self.may_have_old_system_entry()
            || self.card.state().reading != old.state().reading
            || !self.is_own_predecessor(old)?
        {
            return Ok(());
        }
        let path = self.path();
        let mut stored = read_stored(&path)?;
        if stored.system_retirement.is_none()
            && stored.evidence == hex::encode(self.card.evidence())
        {
            // Older builds also allowed switching from a system entry to a portable vault.
            // Queue deletion there only with positive evidence from the original computer.
            if self.is_vault() && !Protected::system_entry_exists(&store_id(old)).unwrap_or(false) {
                return Ok(());
            }
            stored.system_retirement = Some(SystemRetirement::Pending(hex::encode(old.evidence())));
            mooseoft_platform::replace_state(&path, &stored.encode()?)?;
        }
        Ok(())
    }

    fn open_device(&self, passphrase: Option<SecretString>) -> Result<Device> {
        let bytes = self.protected.open(&store_id(&self.card), passphrase)?;
        let credentials: Credentials = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid device credentials"))?;
        credentials.open(&self.sealed_reading_key, &self.card)
    }
}

pub(crate) fn is_missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

fn read_stored(path: &Path) -> Result<Stored> {
    let bytes = bounded_read(open_state(path)?, 192 * 1024)?;
    let version = PROFILE_V1.read_version(&bytes)?;
    let format = if version == 2 {
        MANAGED_PROFILE_V2
    } else {
        PROFILE_V1
    };
    let stored: Stored = format.decode_version(&bytes, version)?;
    ensure!(
        stored.company_policy.is_some() == (version == 2),
        "company policy missing or inconsistent with the profile version"
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_system_cleanup_retries_only_the_signed_predecessor() -> Result<()> {
        let home = tempfile::tempdir()?;
        let vector: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../testdata/identity/recovery-v1.json"
        ))?;
        let owner = Recovery::from_paper(vector["mnemonic"].as_str().unwrap())?;
        let path = profile_path(home.path(), &owner.fingerprint());
        std::fs::write(
            &path,
            include_bytes!("../../../testdata/identity/legacy-v1.profile"),
        )?;
        let old = Profile::load(home.path(), &owner.fingerprint())?;
        let pass = || Some(SecretString::from("public fixture"));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let old_card = old.introduction(&old.unlock(pass())?)?;
        let new = old.upgrade_encryption("Upgraded", &owner, pass())?;
        let proof = new.replacement.as_deref();
        let mut stored = read_stored(&path)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            // A previous signed-v1 release saved the notice but no cleanup state.
            let mut earlier = read_stored(&path)?;
            earlier.credentials = Protected::System;
            earlier.system_retirement = None;
            mooseoft_platform::replace_state(&path, &earlier.encode()?)?;
            Profile::load(home.path(), &owner.fingerprint())?.import(&old_card, None)?;
            assert!(matches!(read_stored(&path)?.system_retirement,
                Some(SystemRetirement::Pending(ref evidence)) if evidence == &hex::encode(old.card.evidence())));
        }
        stored.system_retirement =
            Some(SystemRetirement::Pending(hex::encode(old.card.evidence())));
        mooseoft_platform::replace_state(&path, &stored.encode()?)?;
        assert!(
            stored
                .finish_cleanup(&path, &new.card, proof, |_| anyhow::bail!("store locked"))
                .is_err()
        );
        assert!(matches!(
            Profile::load(home.path(), &owner.fingerprint())?.system_retirement,
            Some(SystemRetirement::Pending(_))
        ));

        let mut retry = read_stored(&path)?;
        retry.system_retirement = Some(SystemRetirement::Pending(hex::encode(new.card.evidence())));
        assert!(
            retry
                .finish_cleanup(&path, &new.card, proof, |_| panic!(
                    "attempted to delete active credential"
                ))
                .is_err()
        );

        let mut retry = read_stored(&path)?;
        retry.finish_cleanup(&path, &new.card, proof, |id| {
            assert_eq!(id, store_id(&old.card));
            let committed = Profile::load(home.path(), &owner.fingerprint())?;
            assert_eq!(committed.card.head(), new.card.head());
            assert!(matches!(
                committed.system_retirement,
                Some(SystemRetirement::Pending(_))
            ));
            Ok(())
        })?;
        let reopened = Profile::load(home.path(), &owner.fingerprint())?;
        assert!(matches!(
            reopened.system_retirement,
            Some(SystemRetirement::Complete)
        ));
        reopened.unlock(pass())?;
        Ok(())
    }
}
