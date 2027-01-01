use super::*;
use mooseoft_file::guest::{self as wire, Credential, Readers, StagedKey};
use mooseoft_platform::{guest_input_length, open_guest_input};

/// A selection can be reused after a canceled save. Never reopen the path.
pub struct GuestSource {
    file: File,
    leaf: String,
    length: u64,
}

impl GuestSource {
    pub fn open(path: &Path) -> Result<Self> {
        let leaf = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("choose a file with a UTF-8 name")?;
        wire::check_file(leaf, &[])?;
        let file = open_guest_input(path)
            .context("open a regular, non-executable guest file without following links")?;
        let length = guest_input_length(&file)?;
        ensure!(
            length <= wire::MAX_FILE as u64,
            "guest files may be at most 32 MiB"
        );
        Ok(Self {
            file,
            leaf: leaf.into(),
            length,
        })
    }

    pub fn reader(&self) -> Result<File> {
        Ok(self.file.try_clone()?)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            guest_input_length(&self.file)? == self.length,
            "guest file changed. Select it again"
        );
        Ok(())
    }
}

/// All fields that affect the signature or the approved audience are immutable.
pub struct GuestPlan {
    source: GuestSource,
    name: String,
    home: PathBuf,
    head: String,
    retained: bool,
    audience: GuestAudience,
}

/// Pin both policy sources, even when the machine supersedes a compatible local
/// policy. The membership head covers the full signed record and both keys.
/// A renewal that only extends the same device's deadline leaves this unchanged.
struct GuestAudience {
    local: Option<CompanyPolicy>,
    managed: Option<CompanyPolicy>,
    company: Option<Card>,
}

impl GuestAudience {
    fn check(&self, current: &Self) -> Result<()> {
        ensure!(
            self.local == current.local
                && self.managed == current.managed
                && self.company.as_ref().map(Card::head)
                    == current.company.as_ref().map(Card::head),
            "Company recovery changed. Review the guest attachment again."
        );
        Ok(())
    }
}

impl GuestPlan {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn length(&self) -> u64 {
        self.source.length
    }
    pub fn retained(&self) -> bool {
        self.retained
    }
    pub fn company_recovery(&self) -> Option<(&CompanyPolicy, &str)> {
        let policy = self
            .audience
            .managed
            .as_ref()
            .or(self.audience.local.as_ref())?;
        Some((policy, self.audience.company.as_ref()?.head()))
    }
}

struct GuestAuthorization {
    machine: provision::Publication,
    _home: File,
    audience: GuestAudience,
}

impl Profile {
    fn guest_authorization(&self) -> Result<GuestAuthorization> {
        let home = lock_home(&self.home)?;
        self.check_current_policy()?;
        let machine = self.authorize_machine()?;
        let audience = self.guest_audience()?;
        machine.check()?;
        Ok(GuestAuthorization {
            machine,
            _home: home,
            audience,
        })
    }

    fn guest_audience(&self) -> Result<GuestAudience> {
        let book = self.signing_contacts()?;
        let company = self
            .company_policy()
            .map(|policy| self.resolve_company_recipient(policy, &book))
            .transpose()?;
        if let Some(card) = &company {
            ensure!(
                card.fingerprint() != self.card.fingerprint() || card.head() == self.card.head(),
                "conflicting company membership"
            );
        }
        Ok(GuestAudience {
            local: self.local_policy().cloned(),
            managed: self.machine.approval().map(|active| active.policy.clone()),
            company,
        })
    }

    pub fn preview_guest(
        &self,
        path: &Path,
        name: Option<&str>,
        retain: bool,
    ) -> Result<GuestPlan> {
        self.preview_guest_source(&GuestSource::open(path)?, name, retain)
    }

    pub fn preview_guest_source(
        &self,
        source: &GuestSource,
        name: Option<&str>,
        retain: bool,
    ) -> Result<GuestPlan> {
        source.check()?;
        let name = name.unwrap_or(&source.leaf);
        let mut file = source.reader()?;
        file.rewind()?;
        let mut prefix = zeroize::Zeroizing::new([0; 5]);
        let prefix = &mut prefix[..source.length.min(5) as usize];
        file.read_exact(prefix)?;
        wire::check_file(name, prefix)?;
        let audience = self.guest_authorization()?.audience;
        Ok(GuestPlan {
            source: GuestSource {
                file,
                leaf: source.leaf.clone(),
                length: source.length,
            },
            name: name.into(),
            home: self.home.clone(),
            head: self.card.head().into(),
            retained: retain,
            audience,
        })
    }

    pub fn publish_guest(
        &self,
        device: &Device,
        plan: GuestPlan,
        path: &Path,
    ) -> Result<GuestDelivery> {
        self.stage_guest(device, plan, path)?.publish()
    }

    pub(crate) fn stage_guest<'a>(
        &'a self,
        device: &Device,
        mut plan: GuestPlan,
        path: &'a Path,
    ) -> Result<PendingShare<'a>> {
        ensure!(
            plan.home == self.home && plan.head == self.card.head(),
            "guest sender changed. Review again"
        );
        ensure!(path != Path::new("-"), "choose a new guest attachment path");
        ensure!(!path.try_exists()?, "destination already exists");
        plan.audience.check(&self.guest_authorization()?.audience)?;
        plan.source.check()?;
        let bytes = wire::max_wire(plan.length());
        space::check_file_space(bytes, Some((path, bytes)))?;
        let mut stage = private_stage()?;
        let receipt = wire::stage_file(
            &mut plan.source.file,
            &plan.source.leaf,
            &plan.name,
            &Readers {
                sender: &self.card,
                device,
                retain: plan.retained,
                company: plan.audience.company.as_ref(),
            },
            DiskWriter::new(&mut stage, Location::Temporary),
        )?;
        ensure!(
            receipt.length == plan.length(),
            "guest file changed. Select it again"
        );
        stage.rewind()?;
        Ok(PendingShare {
            sender: self,
            plan,
            stage,
            path,
            receipt,
        })
    }
}

/// A delivery exists only after exclusive publication and directory sync.
pub struct GuestDelivery {
    pub key: guest::GuestKey,
    pub reference: String,
}

pub(crate) struct PendingShare<'a> {
    sender: &'a Profile,
    plan: GuestPlan,
    stage: File,
    path: &'a Path,
    receipt: StagedKey,
}

impl PendingShare<'_> {
    pub(crate) fn publish(self) -> Result<GuestDelivery> {
        let Self {
            sender,
            plan,
            mut stage,
            path,
            receipt,
        } = self;
        let authorization = sender.guest_authorization()?;
        plan.audience.check(&authorization.audience)?;
        let size = stage.metadata()?.len();
        Destination::File(path).write(size, |output| {
            ensure!(
                io::copy(&mut stage, output)? == size,
                "incomplete guest attachment"
            );
            plan.source.check()?;
            // A local device confirmation can expire even while the lock is held.
            if plan.audience.local.is_some() && plan.audience.managed.is_none() {
                plan.audience.check(&sender.guest_audience()?)?;
            }
            authorization.machine.check()
        })?;
        Ok(GuestDelivery {
            key: receipt.key,
            reference: receipt.reference,
        })
    }
}

/// Sniff the family once even on short reads. An invalid guest version or
/// suite never falls back to the signed archive parser.
pub(super) fn detect(mut input: impl Read) -> Result<(bool, impl Read)> {
    let mut prefix = Vec::new();
    input.by_ref().take(7).read_to_end(&mut prefix)?;
    Ok((prefix == b"MOOSEGT", io::Cursor::new(prefix).chain(input)))
}

impl ReaderIdentity<'_> {
    pub(super) fn check_guest(&self, source: impl Read) -> Result<CheckedExport> {
        let bytes = bounded_read(source, wire::MAX_WIRE)?;
        let limit = self.max_staging_bytes.min(wire::MAX_FILE as u64) as usize;
        let mut proof =
            wire::verify_bounded(&bytes, Credential::Native(&self.key, self.kind), limit).map_err(
                |e| -> anyhow::Error {
                    match e {
                        wire::Refused::Opening => FileError::WrongGuestKey.into(),
                        wire::Refused::Audience => FileError::WrongAudience.into(),
                        wire::Refused::Size => io::Error::other(StagingLimitExceeded).into(),
                        other => other.into(),
                    }
                },
            )?;
        let mut stage = StagingFile::new(self.max_staging_bytes)?;
        stage.write_all(&proof.take_private_stage())?;
        let stage = stage.into_reader()?;
        let package = CheckedPackage::Guest(proof);
        let report = self.reviewer.assess(&package)?.0;
        Ok(CheckedExport {
            report,
            collection: None,
            reviewer: self.reviewer.clone(),
            package,
            stage,
            archive: None,
        })
    }
}

#[test]
fn rechecks_the_pinned_source_policy_and_sender_after_staging() -> Result<()> {
    use std::fs;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let pass = || Some("fixture".into());
    let owner = Recovery::derive(&new_phrase()?)?;
    let sender = Profile::create(root, "Sender", &owner, pass())?;
    let device = sender.unlock(pass())?;
    let input = root.join("input");
    let dest = root.join("out");
    let stage = || sender.stage_guest(&device, sender.preview_guest(&input, None, true)?, &dest);
    fs::write(&input, b"payload")?;
    let pending = stage()?;
    fs::write(&dest, b"occupied")?;
    assert!(pending.publish().is_err());
    assert_eq!(fs::read(&dest)?, b"occupied");
    fs::remove_file(&dest)?;
    // Simulate a short copy from private staging, even with a valid audience.
    let mut pending = stage()?;
    pending.stage.seek(io::SeekFrom::Start(1))?;
    assert!(pending.publish().is_err() && !dest.exists());
    let pending = stage()?;
    fs::write(&input, b"changed length")?;
    assert!(pending.publish().is_err() && !dest.exists());
    let pending = stage()?;
    let mut enrolling = Profile::load(root, sender.card.fingerprint())?;
    enrolling.install_company_policy(
        &owner.sign_company_policy(&sender.card, 1)?,
        &owner.fingerprint(),
    )?;
    assert!(pending.publish().is_err() && !dest.exists());
    let personal = Profile::create(root, "Personal", &Recovery::derive(&new_phrase()?)?, pass())?;
    let pending = personal.stage_guest(
        &personal.unlock(pass())?,
        personal.preview_guest(&input, None, false)?,
        &dest,
    )?;
    personal.retire_exposed_identity()?;
    assert!(pending.publish().is_err() && !dest.exists());
    Ok(())
}
