use crate::{
    space::{DiskWriter, Location},
    *,
};
use anyhow::{Context, Result, ensure};
pub use mooseoft_file::{Collection, CollectionIndex, EncryptionRecipient};
use mooseoft_file::{NoMatchingRecipient, encrypt_signed, open_signed};
use mooseoft_file::{PackageSource, VerifiedPackage, protect_payload, verify_into_staging};
use mooseoft_identity::recipient;
use mooseoft_platform::{lock_home, private_stage, publish_directory};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};
use thiserror::Error;

#[cfg(feature = "guest-candidate")]
mod guest_files;
#[cfg(feature = "guest-candidate")]
pub use guest_files::{GuestDelivery, GuestPlan, GuestSource};
#[cfg(feature = "guest-candidate")]
use mooseoft_file::guest::KeyKind;

enum CheckedPackage {
    Signed(VerifiedPackage),
    #[cfg(feature = "guest-candidate")]
    Guest(mooseoft_file::guest::Verified),
}

/// No additional byte cap by default. Available disk space is always enforced.
pub const DEFAULT_MAX_STAGING_BYTES: u64 = u64::MAX;
pub const WARN_CONFLICT: &str = "Identity state conflicted; verification required";
pub const WARN_UNVERIFIED: &str = "Valid signature from an unverified identity";
pub const WARN_RETIRED: &str = "The sender identity or device was retired";
pub const WARN_HISTORICAL: &str = "Valid signature; historical device status uncertain";

#[derive(Debug, Error)]
pub enum FileError {
    #[error("no matching key for this archive")]
    WrongKey,
    #[error(
        "This identity could not open the guest attachment. Use an included identity or its recovery words, or ask the sender for a new copy."
    )]
    WrongGuestKey,
    #[error("the active identity has no signed recipient or retained-sender role")]
    WrongAudience,
    #[error("Review this signed file before export. In the CLI, use decrypt --review.")]
    ReviewRequired,
    #[error("Sender details have changed. Review the updated report before saving this file.")]
    ReviewChanged,
}

pub enum Destination<'a> {
    File(&'a Path),
    Directory(&'a Path),
    Stream(&'a mut dyn Write),
}

impl Destination<'_> {
    fn write<T>(self, bytes: u64, writer: impl FnOnce(&mut dyn Write) -> Result<T>) -> Result<T> {
        match self {
            Self::Directory(_) => anyhow::bail!("choose a file destination"),
            Self::File(path) => publish(path, |out| {
                Location::Destination.check(out, bytes)?;
                writer(&mut DiskWriter::new(out, Location::Destination))
            }),
            Self::Stream(out) => {
                let result = writer(out)?;
                out.flush()?;
                Ok(result)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeSuite {
    MlKem1024P384Aes256,
    #[cfg(feature = "guest-candidate")]
    Guest,
}

impl EnvelopeSuite {
    pub fn label(self) -> &'static str {
        match self {
            #[cfg(feature = "guest-candidate")]
            Self::Guest => "Guest attachment · ML-KEM-1024 + P-384 / AES-256-GCM",
            Self::MlKem1024P384Aes256 => "ML-KEM-1024 + P-384 / AES-256-GCM",
        }
    }
}

#[derive(PartialEq, Eq)]
pub struct Report {
    pub envelope: EnvelopeSuite,
    pub name: String,
    pub length: u64,
    pub fingerprint: String,
    pub trusted_name: Option<String>,
    pub signing_device: String,
    pub head: String,
    pub retained_copy: bool,
    pub warnings: Vec<&'static str>,
}

impl Report {
    pub fn requires_review(&self) -> bool {
        !self.warnings.is_empty()
    }

    pub fn require_verified(&self) -> Result<()> {
        if self.requires_review() {
            return Err(FileError::ReviewRequired.into());
        }
        Ok(())
    }
}

impl Profile {
    fn allow_archive_copy(&self) -> Result<()> {
        ensure!(
            !self
                .contacts()?
                .by_root(self.card.fingerprint())
                .is_some_and(|c| c.retired() || c.device_retired(self.card.head())),
            "these credentials were retired; protect a new personal copy for a fresh identity"
        );
        Ok(())
    }

    fn encryption_audience(&self, to: &[String]) -> Result<Vec<Card>> {
        let book = self.signing_contacts()?;
        let mut audience = Vec::new();
        if to.is_empty() {
            audience.push(self.card.clone());
        }
        for name in to {
            let recipient = match (self.machine.approval(), parse_fingerprint(name)) {
                (Some(company), Ok(id)) if id == company.card.fingerprint() => company.card.clone(),
                (Some(company), Err(_)) if name == &company.policy.name => {
                    anyhow::bail!(
                        "This name matches the company recovery contact. Use the full fingerprint to select a recipient"
                    )
                }
                _ => book.recipient_card(name)?,
            };
            audience.push(recipient);
        }
        if let Some(policy) = self.company_policy() {
            let recovery = self.resolve_company_recipient(policy, &book)?;
            if !audience.iter().any(|c| c.head() == recovery.head()) {
                audience.push(recovery);
            }
        }
        Ok(audience)
    }

    /// Resolve a sharing draft against the current profile. Publication rechecks these decisions.
    pub fn preview_encryption(
        &self,
        name: &str,
        to: &[String],
        keep_copy: bool,
    ) -> Result<Vec<EncryptionRecipient>> {
        let _guard = lock_home(&self.home)?;
        self.check_current_policy()?;
        let _machine = self.authorize_machine()?;
        mooseoft_file::check_basename(name)?;
        let intended = self.encryption_audience(to)?;
        Ok(
            mooseoft_file::package_audience(&self.card, &intended, keep_copy)?
                .into_iter()
                .map(|(card, _)| card.into())
                .collect(),
        )
    }

    pub fn encrypt(
        &self,
        device: &Device,
        mut input: impl Read,
        out: Destination<'_>,
        name: &str,
        to: &[String],
        keep_copy: bool,
    ) -> Result<Vec<EncryptionRecipient>> {
        self.encrypt_payload(
            device,
            PackageSource::File(&mut input),
            out,
            name,
            to,
            keep_copy,
        )
    }

    pub fn encrypt_collection(
        &self,
        device: &Device,
        collection: &Collection,
        out: Destination<'_>,
        name: &str,
        to: &[String],
        keep_copy: bool,
    ) -> Result<Vec<EncryptionRecipient>> {
        let path = match &out {
            Destination::File(path) => Some(*path),
            _ => None,
        };
        FileOperation::Protect.check_space(collection.staging_bytes(), path)?;
        self.encrypt_payload(
            device,
            PackageSource::Collection(collection),
            out,
            name,
            to,
            keep_copy,
        )
    }

    fn encrypt_payload(
        &self,
        device: &Device,
        input: PackageSource<'_>,
        out: Destination<'_>,
        name: &str,
        to: &[String],
        keep_copy: bool,
    ) -> Result<Vec<EncryptionRecipient>> {
        ensure!(
            !matches!(out, Destination::Directory(_)),
            "choose an encrypted output file"
        );
        self.check_current_policy()?;
        self.authorize_machine()?;
        let audience = self.encryption_audience(to)?;
        if let Destination::File(path) = &out {
            ensure!(!path.try_exists()?, "destination already exists");
        }
        // The destination directory can be shared. Even its temporary files
        // must only receive ciphertext after the final trust check.
        #[cfg(not(feature = "test-support"))]
        let stage = &mut private_stage()?;
        #[cfg(feature = "test-support")]
        let observed = test_support::observe_stage(private_stage()?);
        #[cfg(feature = "test-support")]
        let stage = &mut *observed.borrow_mut();
        let recipients = protect_payload(
            input,
            DiskWriter::new(&mut *stage, Location::Temporary),
            name,
            &self.card,
            device,
            &audience,
            keep_copy,
        )?;
        stage.rewind()?;
        let guard = lock_home(&self.home)?;
        self.check_current_policy()?;
        let machine = self.authorize_machine()?;
        let current = self.encryption_audience(to)?;
        // The head hashes the complete root-signed record, including all keys.
        ensure!(
            current
                .iter()
                .map(Card::head)
                .eq(audience.iter().map(Card::head)),
            "recipient membership changed during encryption; retry with the current keys"
        );
        match out {
            Destination::Directory(_) => unreachable!(),
            Destination::File(path) => {
                Destination::File(path).write(stage.metadata()?.len(), |file| {
                    io::copy(stage, file)?;
                    machine.check()
                })?;
            }
            Destination::Stream(stream) => {
                let mut first = [0; 1];
                stage.read_exact(&mut first)?;
                // A stream commits at its first published byte. A slow consumer
                // need not hold up contact changes for the remaining ciphertext.
                machine.check()?;
                stream.write_all(&first)?;
                stream.flush()?;
                drop(machine);
                drop(guard);
                io::copy(stage, stream)?;
                stream.flush()?;
            }
        }
        Ok(recipients)
    }
}

pub struct ReaderIdentity<'a> {
    profile: Option<&'a Profile>,
    reviewer: ReviewIdentity,
    key: recipient::Identity,
    #[cfg(feature = "guest-candidate")]
    kind: KeyKind,
    max_staging_bytes: u64,
}

impl<'a> ReaderIdentity<'a> {
    pub fn daily(profile: &'a Profile, device: &Device) -> Result<Self> {
        device.validate(&profile.card)?;
        Ok(Self {
            profile: Some(profile),
            reviewer: ReviewIdentity {
                home: Some(profile.home.clone()),
                profile_required: true,
                fingerprint: profile.card.fingerprint().into(),
                recovery_digest: mooseoft_identity::digest(&profile.card.signed_keys()[1].bytes()),
            },
            key: device.signed_reading(),
            #[cfg(feature = "guest-candidate")]
            kind: KeyKind::Daily,
            max_staging_bytes: DEFAULT_MAX_STAGING_BYTES,
        })
    }

    pub fn recovery(
        owner: impl std::borrow::Borrow<Recovery>,
        profile: Option<&'a Profile>,
    ) -> Result<Self> {
        let owner = owner.borrow();
        let fingerprint = owner.fingerprint();
        ensure!(
            profile.is_none_or(|p| p.card.fingerprint() == fingerprint),
            "words do not match the selected identity"
        );
        Ok(Self {
            profile,
            reviewer: ReviewIdentity {
                home: profile.map(|p| p.home.clone()),
                profile_required: profile.is_some(),
                fingerprint,
                recovery_digest: mooseoft_identity::digest(
                    &owner.signed_reading.to_public().bytes(),
                ),
            },
            key: owner.signed_reading.clone(),
            #[cfg(feature = "guest-candidate")]
            kind: KeyKind::Paper,
            max_staging_bytes: DEFAULT_MAX_STAGING_BYTES,
        })
    }

    pub fn with_staging_limit(mut self, bytes: u64) -> Self {
        self.max_staging_bytes = bytes;
        self
    }

    /// Paper-only recovery can pick up trust records enrolled while its report is open.
    pub fn with_recovery_home(mut self, home: Option<&Path>) -> Self {
        if self.reviewer.home.is_none() {
            self.reviewer.home = home.map(Path::to_owned);
        }
        self
    }

    pub fn decrypt(
        &self,
        source: impl Read,
        out: Destination<'_>,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<Report> {
        let mut checked = self.check_file(source)?;
        checked.save(out, review)?;
        Ok(checked.report)
    }

    fn open_package<R: Read>(&self, source: R) -> Result<impl Read + use<R>> {
        open_signed(source, &self.key).map_err(|error| {
            if error.is::<NoMatchingRecipient>() {
                FileError::WrongKey.into()
            } else {
                error
            }
        })
    }

    /// Keep a completely verified file private while the user reviews the sender and chooses a destination.
    pub fn check_file(&self, source: impl Read) -> Result<CheckedExport> {
        #[cfg(feature = "guest-candidate")]
        let (guest, source) = guest_files::detect(source)?;
        #[cfg(feature = "guest-candidate")]
        if guest {
            return self.check_guest(source);
        }
        let mut stage = StagingFile::new(self.max_staging_bytes)?;
        let stream = self.open_package(source)?;
        let package = verify_into_staging(stream, &mut stage)?;
        let mut stage = stage.into_reader()?;
        let collection = package
            .is_collection()
            .then(|| CollectionIndex::read_seekable(&mut stage, package.manifest.length))
            .transpose()?;
        let package = CheckedPackage::Signed(package);
        let report = self.reviewer.assess(&package)?.0;
        Ok(CheckedExport {
            report,
            collection,
            reviewer: self.reviewer.clone(),
            package,
            stage,
            archive: None,
        })
    }

    /// Preserve every signed byte of the original inner package across a restore.
    pub fn recover_archive(
        &self,
        source: impl Read,
        destination: &Path,
        device: &Device,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<Report> {
        let mut checked = self.check_archive(source, device)?;
        checked.save(Destination::File(destination), review)?;
        Ok(checked.report)
    }

    pub fn check_archive(&self, source: impl Read, device: &Device) -> Result<CheckedExport> {
        let profile = self
            .profile
            .context("restore an identity before creating a personal archive")?;
        profile.allow_archive_copy()?;
        profile.authorize_machine()?;
        device.validate(&profile.card)?;
        #[cfg(feature = "guest-candidate")]
        let (guest, source) = guest_files::detect(source)?;
        #[cfg(feature = "guest-candidate")]
        ensure!(
            !guest,
            "cannot rewrap a guest attachment. Review and export the original file first"
        );
        let mut inner = StagingFile::new(self.max_staging_bytes)?;
        let stream = self.open_package(source)?;
        let archive = ArchiveReader {
            source: stream,
            staging: &mut inner,
        };
        let package = verify_into_staging(archive, io::sink())?;
        let mut stage = inner.into_reader()?;
        let collection = package.archive_collection(&mut stage)?;
        let keys = profile.card.signed_keys().clone();
        let package = CheckedPackage::Signed(package);
        let report = self.reviewer.assess(&package)?.0;
        Ok(CheckedExport {
            report,
            collection,
            reviewer: self.reviewer.clone(),
            package,
            stage,
            archive: Some(ArchiveTarget {
                keys,
                reading: device.signed_reading(),
                policy: profile.company_policy().cloned(),
                machine_head: profile.machine.head().map(str::to_owned),
            }),
        })
    }
}

// Only public evidence and the location of the reader's trust records are needed after verification.
#[derive(Clone)]
struct ReviewIdentity {
    home: Option<PathBuf>,
    profile_required: bool,
    fingerprint: String,
    recovery_digest: String,
}

impl ReviewIdentity {
    fn assess(&self, package: &CheckedPackage) -> Result<(Report, Option<File>)> {
        // Contact imports and branch confirmations take this same lock.
        let (current, guard) = match self.home.as_deref() {
            Some(home)
                if self.profile_required
                    || Profile::find_for_recovery(home, &self.fingerprint)?.is_some() =>
            {
                let guard = lock_home(home)?;
                (
                    Some(Profile::load_locked(home, &self.fingerprint)?),
                    Some(guard),
                )
            }
            _ => (None, None),
        };
        let profile = current.as_ref();
        let (sender, name, length, retained_copy, envelope) = match package {
            CheckedPackage::Signed(package) => {
                let role = package
                    .role(&self.fingerprint)
                    .ok_or(FileError::WrongAudience)?;
                ensure!(
                    role.recovery == self.recovery_digest,
                    "incorrect signed recovery recipient"
                );
                if let Some(profile) = profile
                    && role.head == profile.card.head()
                {
                    ensure!(
                        role.matches_card(&profile.card),
                        "incorrect signed account reading recipient"
                    );
                }
                (
                    &package.sender,
                    package.manifest.name.clone(),
                    package.manifest.length,
                    role.retained,
                    EnvelopeSuite::MlKem1024P384Aes256,
                )
            }
            #[cfg(feature = "guest-candidate")]
            CheckedPackage::Guest(proof) => {
                let retained =
                    guest::verify_native(proof, &self.fingerprint, profile.map(|p| &p.card))
                        .map_err(|_| FileError::WrongAudience)?;
                (
                    proof.sender(),
                    proof.name().to_owned(),
                    proof.length() as u64,
                    retained,
                    EnvelopeSuite::Guest,
                )
            }
        };
        if let (Some(profile), Some(guard)) = (profile, guard.as_ref()) {
            profile.observe_sender_locked(sender, guard)?;
        }
        let book = profile
            .map(Profile::contacts)
            .transpose()?
            .unwrap_or_default();
        let contact = book.by_root(sender.fingerprint());
        let own = profile.filter(|p| p.card.fingerprint() == sender.fingerprint());
        let mut warnings = Vec::new();
        if contact.is_some_and(|c| c.retired() || c.device_retired(sender.head()))
            || own
                .map(|p| p.is_own_predecessor(sender))
                .transpose()?
                .unwrap_or(false)
        {
            warnings.push(WARN_RETIRED);
        }
        if contact.is_some_and(Contact::conflicted)
            || book
                .by_root(&self.fingerprint)
                .is_some_and(Contact::conflicted)
        {
            warnings.push(WARN_CONFLICT);
        }
        let trusted_name = if let Some(p) = own {
            Some(p.card.state().name.clone())
        } else if sender.fingerprint() == self.fingerprint {
            Some("Your recovered identity".into())
        } else {
            contact.filter(|c| c.pinned()).map(|c| c.alias.clone())
        };
        if trusted_name.is_none() {
            warnings.push(WARN_UNVERIFIED);
        }
        let current = if let Some(p) = own {
            p.card.head() == sender.head()
                && contact.is_none_or(|c| c.selected_head() == Some(sender.head()))
        } else if let Some(c) = contact {
            let (pin, expiry) = c.snapshot()?;
            {
                let at = now()?;
                pin.head() == sender.head()
                    && c.device_confirmed(at)
                    && Contact::is_fresh(expiry, at)
            }
        } else {
            false
        };
        if !current {
            warnings.push(WARN_HISTORICAL);
        }
        Ok((
            Report {
                envelope,
                name,
                length,
                fingerprint: sender.fingerprint().into(),
                trusted_name,
                signing_device: sender.signing_device_id(),
                head: sender.head().into(),
                retained_copy,
                warnings,
            },
            guard,
        ))
    }
}

/// Called while the profile home is locked, after the sender review.
fn check_reprotection_policy(
    source: Option<&Profile>,
    target: &Profile,
    replacement_authority: Option<&str>,
) -> Result<()> {
    if let Some(source) = source
        && let Some(previous) = source.company_policy()
    {
        let next = target.company_policy().context(
            "enroll the fresh identity with the company policy before protecting this copy",
        )?;
        if previous.issuer == source.card.fingerprint()
            && source
                .contacts()?
                .by_root(&previous.issuer)
                .is_some_and(Contact::retired)
        {
            ensure!(
                next.issuer != previous.issuer,
                "the exposed authority still signs the target policy; enroll a fresh profile under the replacement authority"
            );
            let pin = replacement_authority.context("confirm the replacement authority fingerprint obtained from your administrator; on the CLI use --replacement-authority FINGERPRINT")?;
            ensure!(
                parse_fingerprint(pin)? == next.issuer,
                "replacement authority fingerprint differs from the authority pinned in the fresh profile"
            );
            return Ok(());
        }
        ensure!(
            next == previous
                || (next.issuer == previous.issuer && next.revision > previous.revision),
            "install the current company policy on the fresh identity before protecting this copy"
        );
    }
    ensure!(
        replacement_authority.is_none(),
        "a replacement authority requires a locally retired policy-signing identity"
    );
    Ok(())
}

/// A staged export owns the exact bytes covered by the displayed report. Dropping it cancels.
pub struct CheckedExport {
    reviewer: ReviewIdentity,
    package: CheckedPackage,
    collection: Option<CollectionIndex>,
    report: Report,
    stage: File,
    archive: Option<ArchiveTarget>,
}

struct ArchiveTarget {
    keys: [recipient::Recipient; 2],
    reading: recipient::Identity,
    policy: Option<CompanyPolicy>,
    machine_head: Option<String>,
}

impl CheckedExport {
    pub fn archive_policy(&self) -> Option<&CompanyPolicy> {
        self.archive.as_ref()?.policy.as_ref()
    }

    pub fn collection(&self) -> Option<&CollectionIndex> {
        self.collection.as_ref()
    }

    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn reader_fingerprint(&self) -> &str {
        &self.reviewer.fingerprint
    }

    /// Issue a new self-addressed archive from the reviewed content. Its sender and
    /// audience deliberately belong to the fresh identity. Keep the original as evidence.
    pub fn protect_personal_copy(
        &mut self,
        fresh: &Profile,
        device: &Device,
        path: &Path,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<()> {
        self.protect_for(fresh, device, path, None, review)
    }

    /// The optional independently confirmed authority is used only when replacing
    /// a locally retired policy issuer. It authorizes this copy, not a policy install.
    pub fn protect_for(
        &mut self,
        fresh: &Profile,
        device: &Device,
        path: &Path,
        replacement_authority: Option<&str>,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            self.archive.is_none(),
            "open the original file for review first"
        );
        ensure!(
            fresh.card.fingerprint() != self.reader_fingerprint(),
            "choose a different identity with fresh recovery words"
        );
        ensure!(
            self.reviewer
                .home
                .as_ref()
                .is_none_or(|home| home == &fresh.home),
            "select the new identity in the same profile folder"
        );
        review(&self.report)?;
        let (current, guard) = self.reviewer.assess(&self.package)?;
        if current != self.report {
            self.report = current;
            return Err(FileError::ReviewChanged.into());
        }
        let _guard = match guard {
            Some(guard) => guard,
            None => {
                let guard = lock_home(&fresh.home)?;
                ensure!(
                    Profile::find_locked(&fresh.home, self.reader_fingerprint())?.is_none(),
                    "source identity changed; reopen the archive for review"
                );
                guard
            }
        };
        let target = Profile::load_locked(&fresh.home, fresh.card.fingerprint())?;
        fresh.check_current_policy()?;
        let source = Profile::find_locked(&fresh.home, self.reader_fingerprint())?;
        let machine = fresh.authorize_machine()?;
        ensure!(
            fresh.same_company_audience(&target),
            "recovery audience changed. Reopen this profile"
        );
        if let Some(profile) = &source {
            profile.authorize_machine()?;
        }
        check_reprotection_policy(source.as_ref(), &target, replacement_authority)?;
        let audience = target.encryption_audience(&[])?;
        ensure!(
            !audience
                .iter()
                .any(|card| card.fingerprint() == self.reader_fingerprint()),
            "company recovery would grant access to the identity being replaced"
        );
        device.validate(&target.card)?;
        ensure!(
            mooseoft_identity::digest(&target.card.signed_keys()[1].bytes())
                != self.reviewer.recovery_digest,
            "the new identity must have independent recovery words"
        );
        self.stage.rewind()?;
        let source = if self.collection.is_some() {
            PackageSource::VerifiedCollection(&mut self.stage)
        } else {
            PackageSource::File(&mut self.stage)
        };
        publish(path, |out| {
            Location::Destination
                .check(out, mooseoft_file::signed_content_size(self.report.length))?;
            protect_payload(
                source,
                DiskWriter::new(&mut *out, Location::Destination),
                &self.report.name,
                &target.card,
                device,
                &audience,
                false,
            )?;
            out.rewind()?;
            verify_into_staging(open_signed(out, &device.signed_reading())?, io::sink())?;
            if let Some(policy) = target.company_policy() {
                target.resolve_company_recipient(policy, &target.signing_contacts()?)?;
            }
            machine.check()
        })
    }

    pub fn save(
        &mut self,
        destination: Destination<'_>,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<()> {
        let extracting = self.collection.is_some() && self.archive.is_none();
        match (&destination, extracting) {
            (Destination::Directory(_), false) => {
                anyhow::bail!("use a file destination for this output")
            }
            (Destination::File(_) | Destination::Stream(_), true) => anyhow::bail!(
                "choose a new output folder for this collection (--out-dir in the CLI)"
            ),
            _ => {}
        }
        review(&self.report)?;
        let (current, guard) = self.reviewer.assess(&self.package)?;
        if current != self.report {
            self.report = current;
            return Err(FileError::ReviewChanged.into());
        }
        self.stage.rewind()?;
        if let Some(archive) = &self.archive {
            let home = self
                .reviewer
                .home
                .as_deref()
                .context("missing archive profile")?;
            let current = Profile::load_locked(home, &self.reviewer.fingerprint)?;
            current.allow_archive_copy()?;
            let machine = current.authorize_machine()?;
            ensure!(
                current.card.signed_keys() == &archive.keys,
                "device changed during recovery; reopen the archive"
            );
            ensure!(
                current.company_policy() == archive.policy.as_ref()
                    && current.machine.head() == archive.machine_head.as_deref(),
                "company policy changed; reopen the archive for review"
            );
            let mut keys = archive.keys.to_vec();
            if let Some(policy) = current.company_policy() {
                let company =
                    current.resolve_company_recipient(policy, &current.signing_contacts()?)?;
                let authorized = matches!(&self.package, CheckedPackage::Signed(package)
                    if package.role(company.fingerprint()).is_some_and(|r| r.matches_card(&company)));
                ensure!(
                    authorized,
                    "the original signature does not authorize company recovery; export the reviewed contents and protect them as a new company archive"
                );
                for key in company.signed_keys() {
                    if !keys.contains(key) {
                        keys.push(key.clone());
                    }
                }
            }
            let Destination::File(path) = destination else {
                anyhow::bail!("choose a new archive file path");
            };
            publish(path, |out| {
                Location::Destination.check(
                    out,
                    mooseoft_file::signed_envelope_size(self.stage.metadata()?.len(), keys.len()),
                )?;
                encrypt_signed(
                    &keys,
                    DiskWriter::new(&mut *out, Location::Destination),
                    |w| Ok(io::copy(&mut self.stage, w)?),
                )?;
                out.rewind()?;
                verify_into_staging(open_signed(&mut *out, &archive.reading)?, io::sink())?;
                if let Some(policy) = current.company_policy() {
                    current.resolve_company_recipient(policy, &current.signing_contacts()?)?;
                }
                machine.check()
            })
        } else {
            match destination {
                Destination::Directory(path) => {
                    let collection = self.collection.as_ref().context("expected a collection")?;
                    publish_directory(path, |tree| {
                        let space =
                            mooseoft_platform::disk_space(&tree.try_clone()?.into_std_file())?;
                        Location::Destination
                            .budget(space, collection.allocation_bytes(space.allocation_unit))?;
                        collection.extract_into_dir_with(
                            &mut self.stage,
                            tree,
                            |source, file, size| {
                                Location::Destination.check(file, size)?;
                                io::copy(source, &mut DiskWriter::new(file, Location::Destination))
                            },
                        )
                    })
                }
                Destination::File(path) => {
                    Destination::File(path).write(self.report.length, |out| {
                        io::copy(&mut self.stage, out)?;
                        Ok(())
                    })
                }
                Destination::Stream(out) => {
                    // Commit the first byte (or the empty result) under the lock.
                    let mut first = [0; 1];
                    let n = self.stage.read(&mut first)?;
                    out.write_all(&first[..n])?;
                    out.flush()?;
                    drop(guard);
                    io::copy(&mut self.stage, out)?;
                    Ok(out.flush()?)
                }
            }
        }
    }
}

#[derive(Debug, Error)]
#[error("temporary staging byte limit exceeded")]
struct StagingLimitExceeded;

/// Distinguish the caller’s optional cap from a full disk or other I/O failure.
pub fn staging_limit_exceeded(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::get_ref)
        .is_some_and(|inner| inner.is::<StagingLimitExceeded>())
}

/// Every write of unverified bytes to disk, including archive framing, goes
/// through this budget. The file becomes readable only after the caller's checks.
struct StagingFile {
    file: DiskWriter<File>,
    remaining: u64,
}

impl StagingFile {
    fn new(limit: u64) -> Result<Self> {
        Ok(Self {
            file: DiskWriter::new(private_stage()?, Location::Temporary),
            remaining: limit,
        })
    }

    fn into_reader(self) -> Result<File> {
        let mut file = self.file.into_inner();
        file.rewind()?;
        Ok(file)
    }
}

impl Write for StagingFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other(StagingLimitExceeded));
        }
        let written = self.file.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Save the original framing and evidence as the verifier consumes them.
struct ArchiveReader<R, W> {
    source: R,
    staging: W,
}

impl<R: Read, W: Write> Read for ArchiveReader<R, W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(buf)?;
        self.staging.write_all(&buf[..n])?;
        Ok(n)
    }
}
