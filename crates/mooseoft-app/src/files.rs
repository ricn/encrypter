use crate::*;
use anyhow::{Context, Result, ensure};
use mooseoft_file::{
    VerifiedPackage, encrypt_age, encrypt_hybrid_age, open_age, protect, verify_into_staging,
};
use mooseoft_platform::{lock_home, private_stage};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::Path,
};
use thiserror::Error;

/// Per operation, for unverified data spooled to temporary disk.
pub const DEFAULT_MAX_STAGING_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FileError {
    #[error("this identity cannot decrypt the file")]
    WrongKey,
    #[error("the active identity has no signed recipient or retained-sender role")]
    WrongAudience,
    #[error("sender review required before export")]
    ReviewRequired,
}

pub enum Destination<'a> {
    File(&'a Path),
    Stream(&'a mut dyn Write),
}

impl Destination<'_> {
    fn write<T>(self, writer: impl FnOnce(&mut dyn Write) -> Result<T>) -> Result<T> {
        match self {
            Self::File(path) => publish(path, |out| writer(out)),
            Self::Stream(out) => {
                let result = writer(out)?;
                out.flush()?;
                Ok(result)
            }
        }
    }
}

pub struct Report {
    pub fingerprint: String,
    pub trusted_name: Option<String>,
    pub signing_device: String,
    pub head: String,
    pub retained_copy: bool,
    pub warnings: Vec<&'static str>,
}

impl Report {
    pub fn require_verified(&self) -> Result<()> {
        if !self.warnings.is_empty() {
            return Err(FileError::ReviewRequired.into());
        }
        Ok(())
    }
}

impl Profile {
    fn encryption_audience(&self, to: &[String]) -> Result<Vec<Card>> {
        let book = self.signing_contacts()?;
        if to.is_empty() {
            return Ok(vec![self.card.clone()]);
        }
        to.iter()
            .map(|name| {
                let (root, contact) = book.resolve(name)?;
                let card = contact.for_encryption()?;
                ensure!(root == card.fingerprint(), "contact fingerprint mismatch");
                Ok(card)
            })
            .collect()
    }

    pub fn encrypt(
        &self,
        device: &Device,
        input: impl Read,
        out: Destination<'_>,
        name: &str,
        to: &[String],
        keep_copy: bool,
    ) -> Result<()> {
        let audience = self.encryption_audience(to)?;
        if let Destination::File(path) = &out {
            ensure!(!path.try_exists()?, "destination already exists");
        }
        // The destination directory can be shared. Even its temporary files
        // must only receive ciphertext after the final trust check.
        let mut stage = private_stage()?;
        protect(
            input, &mut stage, name, &self.card, device, &audience, keep_copy,
        )?;
        stage.rewind()?;
        let guard = lock_home(&self.home)?;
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
            Destination::File(path) => publish(path, |file| {
                io::copy(&mut stage, file)?;
                Ok(())
            }),
            Destination::Stream(stream) => {
                let mut first = [0; 1];
                stage.read_exact(&mut first)?;
                // A stream commits at its first published byte. A slow consumer
                // need not hold up contact changes for the remaining ciphertext.
                stream.write_all(&first)?;
                stream.flush()?;
                drop(guard);
                io::copy(&mut stage, stream)?;
                Ok(stream.flush()?)
            }
        }
    }
}

pub struct ReaderIdentity<'a> {
    profile: Option<&'a Profile>,
    fingerprint: String,
    recovery_recipient: String,
    key: hybrid::Identity,
    max_staging_bytes: u64,
}

impl<'a> ReaderIdentity<'a> {
    pub fn daily(profile: &'a Profile, device: &Device) -> Result<Self> {
        device.validate(&profile.card)?;
        Ok(Self {
            profile: Some(profile),
            fingerprint: profile.card.fingerprint().into(),
            recovery_recipient: profile.card.state().recovery.clone(),
            key: device.reading(),
            max_staging_bytes: DEFAULT_MAX_STAGING_BYTES,
        })
    }

    pub fn recovery(owner: Recovery, profile: Option<&'a Profile>) -> Result<Self> {
        let fingerprint = owner.fingerprint();
        ensure!(
            profile.is_none_or(|p| p.card.fingerprint() == fingerprint),
            "words do not match the selected identity"
        );
        Ok(Self {
            profile,
            fingerprint,
            recovery_recipient: owner.reading.to_public().to_string(),
            key: owner.reading,
            max_staging_bytes: DEFAULT_MAX_STAGING_BYTES,
        })
    }

    pub fn with_staging_limit(mut self, bytes: u64) -> Self {
        self.max_staging_bytes = bytes;
        self
    }

    fn assess(&self, package: &VerifiedPackage) -> Result<Report> {
        let role = package
            .role(&self.fingerprint)
            .ok_or(FileError::WrongAudience)?;
        ensure!(
            role.recovery == mooseoft_identity::digest(self.recovery_recipient.as_bytes()),
            "incorrect signed recovery recipient"
        );
        if let Some(profile) = self.profile {
            if role.head == profile.card.head() {
                ensure!(
                    role.reading
                        == mooseoft_identity::digest(profile.card.state().reading.as_bytes()),
                    "incorrect signed account reading recipient"
                );
            }
            profile.observe_sender(&package.sender)?;
        }
        let book = self
            .profile
            .map(Profile::contacts)
            .transpose()?
            .unwrap_or_default();
        let sender = &package.sender;
        let contact = book.by_root(sender.fingerprint());
        let own = self
            .profile
            .filter(|p| p.card.fingerprint() == sender.fingerprint());
        let mut warnings = Vec::new();
        if contact.is_some_and(Contact::conflicted)
            || book
                .by_root(&self.fingerprint)
                .is_some_and(Contact::conflicted)
        {
            warnings.push("Identity state conflicted; verification required");
        }
        let trusted_name = if let Some(p) = own {
            Some(p.card.state().name.clone())
        } else if sender.fingerprint() == self.fingerprint {
            Some("Your recovered identity".into())
        } else {
            contact.filter(|c| c.pinned()).map(|c| c.alias.clone())
        };
        if trusted_name.is_none() {
            warnings.push("Valid signature from an unverified identity");
        }
        let current = if let Some(p) = own {
            p.card.head() == sender.head()
                && contact.is_none_or(|c| c.selected_head() == Some(sender.head()))
        } else if let Some(c) = contact {
            let (pin, expiry) = c.snapshot()?;
            pin.head() == sender.head() && Contact::is_fresh(expiry, now()?)
        } else {
            false
        };
        if !current {
            warnings.push("Valid signature; historical device status uncertain");
        }
        Ok(Report {
            fingerprint: sender.fingerprint().into(),
            trusted_name,
            signing_device: sender.state().signing.clone(),
            head: sender.head().into(),
            retained_copy: role.retained,
            warnings,
        })
    }

    pub fn decrypt(
        &self,
        source: impl Read,
        out: Destination<'_>,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<Report> {
        let mut staged = StagingFile::new(self.max_staging_bytes)?;
        let package = verify_into_staging(open(source, &self.key)?, &mut staged)?;
        let report = self.assess(&package)?;
        review(&report)?;
        let mut staged = staged.into_reader()?;
        out.write(|w| Ok(io::copy(&mut staged, w)?))?;
        Ok(report)
    }

    /// Preserve every signed byte of the original inner package across a restore.
    pub fn recover_archive(
        &self,
        source: impl Read,
        destination: &Path,
        device: &Device,
        review: impl FnOnce(&Report) -> Result<()>,
    ) -> Result<Report> {
        let profile = self
            .profile
            .context("restore an identity before creating a personal archive")?;
        device.validate(&profile.card)?;
        let mut inner = StagingFile::new(self.max_staging_bytes)?;
        let archive = ArchiveReader {
            source: open(source, &self.key)?,
            staging: &mut inner,
        };
        let package = verify_into_staging(archive, io::sink())?;
        let report = self.assess(&package)?;
        review(&report)?;
        let mut inner = inner.into_reader()?;
        let keys = [
            device.reading().to_public(),
            profile
                .card
                .state()
                .recovery
                .parse()
                .map_err(anyhow::Error::msg)?,
        ];
        publish(destination, |out| {
            encrypt_hybrid_age(&keys, &mut *out, |w| Ok(io::copy(&mut inner, w)?))?;
            out.rewind()?;
            verify_into_staging(open(&mut *out, &device.reading())?, io::sink())?;
            Ok(())
        })?;
        Ok(report)
    }
}

/// Every write of unverified bytes to disk, including archive framing, goes
/// through this budget. The file becomes readable only after the caller's checks.
struct StagingFile {
    file: File,
    remaining: u64,
}

impl StagingFile {
    fn new(limit: u64) -> Result<Self> {
        Ok(Self {
            file: private_stage()?,
            remaining: limit,
        })
    }

    fn into_reader(mut self) -> Result<File> {
        self.file.rewind()?;
        Ok(self.file)
    }
}

impl Write for StagingFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other("temporary staging byte limit exceeded"));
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

fn open(source: impl Read, key: &dyn AgeIdentity) -> Result<impl Read> {
    open_age(source, key).map_err(|e| match e.downcast_ref::<age::DecryptError>() {
        Some(age::DecryptError::NoMatchingKeys) => FileError::WrongKey.into(),
        _ => e,
    })
}

pub fn raw_encrypt(
    mut source: impl Read,
    out: Destination<'_>,
    recipients: &[String],
) -> Result<()> {
    let write = |stream: &mut dyn Write| Ok(io::copy(&mut source, stream)?);
    if recipients.iter().any(|r| r.starts_with("age1pq1")) {
        let keys = recipients
            .iter()
            .map(|r| r.parse::<hybrid::Recipient>().map_err(anyhow::Error::msg))
            .collect::<Result<Vec<_>>>()?;
        out.write(|w| encrypt_hybrid_age(&keys, w, write))?;
    } else {
        let keys = recipients
            .iter()
            .map(|r| r.parse::<x25519::Recipient>().map_err(anyhow::Error::msg))
            .collect::<Result<Vec<_>>>()?;
        out.write(|w| encrypt_age(&keys, w, write))?;
    }
    Ok(())
}

pub fn raw_decrypt(source: impl Read, out: Destination<'_>, key: &dyn AgeIdentity) -> Result<()> {
    raw_decrypt_with_limit(source, out, key, DEFAULT_MAX_STAGING_BYTES)
}

pub fn raw_decrypt_with_limit(
    source: impl Read,
    out: Destination<'_>,
    key: &dyn AgeIdentity,
    max_staging_bytes: u64,
) -> Result<()> {
    let mut stage = StagingFile::new(max_staging_bytes)?;
    io::copy(&mut open(source, key)?, &mut stage)?;
    let mut stage = stage.into_reader()?;
    out.write(|w| Ok(io::copy(&mut stage, w)?))?;
    Ok(())
}
