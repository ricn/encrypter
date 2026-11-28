use crate::*;
use anyhow::{Context, Result, ensure};
use mooseoft_file::{VerifiedPackage, encrypt_age, open_age, protect, verify_into_staging};
use mooseoft_platform::private_stage;
use std::{
    io::{self, Read, Seek, Write},
    path::Path,
};
use thiserror::Error;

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
    pub fn encrypt(
        &self,
        device: &Device,
        input: impl Read,
        out: Destination<'_>,
        name: &str,
        to: &[String],
        keep_copy: bool,
    ) -> Result<()> {
        let book = self.signing_contacts()?;
        let audience = if to.is_empty() {
            vec![self.card.clone()]
        } else {
            to.iter()
                .map(|name| {
                    let (root, contact) = book.resolve(name)?;
                    let card = contact.for_encryption()?;
                    ensure!(root == card.fingerprint(), "contact fingerprint mismatch");
                    Ok(card)
                })
                .collect::<Result<_>>()?
        };
        out.write(|w| protect(input, w, name, &self.card, device, &audience, keep_copy))
    }
}

pub struct ReaderIdentity<'a> {
    profile: Option<&'a Profile>,
    fingerprint: String,
    recovery_recipient: String,
    key: x25519::Identity,
}

impl<'a> ReaderIdentity<'a> {
    pub fn daily(profile: &'a Profile, device: &Device) -> Result<Self> {
        device.validate(&profile.card)?;
        Ok(Self {
            profile: Some(profile),
            fingerprint: profile.card.fingerprint().into(),
            recovery_recipient: profile.card.state().recovery.clone(),
            key: device.reading(),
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
        })
    }

    fn assess(&self, package: &VerifiedPackage) -> Result<Report> {
        let role = package
            .role(&self.fingerprint)
            .ok_or(FileError::WrongAudience)?;
        ensure!(
            role.recovery == self.recovery_recipient,
            "incorrect signed recovery recipient"
        );
        if let Some(profile) = self.profile {
            if role.head == profile.card.head() {
                ensure!(
                    role.reading == profile.card.state().reading,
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
        let mut staged = private_stage()?;
        let package = verify_into_staging(open(source, &self.key)?, &mut staged)?;
        let report = self.assess(&package)?;
        review(&report)?;
        staged.rewind()?;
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
        let mut inner = private_stage()?;
        let archive = ArchiveReader {
            source: open(source, &self.key)?,
            staging: &mut inner,
        };
        let package = verify_into_staging(archive, io::sink())?;
        let report = self.assess(&package)?;
        review(&report)?;
        inner.rewind()?;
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
            encrypt_age(&keys, &mut *out, |w| Ok(io::copy(&mut inner, w)?))?;
            out.rewind()?;
            verify_into_staging(open(&mut *out, &device.reading())?, io::sink())?;
            Ok(())
        })?;
        Ok(report)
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

fn open(source: impl Read, key: &x25519::Identity) -> Result<impl Read> {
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
    let keys = recipients
        .iter()
        .map(|r| r.parse::<x25519::Recipient>().map_err(anyhow::Error::msg))
        .collect::<Result<Vec<_>>>()?;
    out.write(|w| encrypt_age(&keys, w, |stream| Ok(io::copy(&mut source, stream)?)))?;
    Ok(())
}

pub fn raw_decrypt(source: impl Read, out: Destination<'_>, key: &x25519::Identity) -> Result<()> {
    let mut stage = private_stage()?;
    io::copy(&mut open(source, key)?, &mut stage)?;
    stage.rewind()?;
    out.write(|w| Ok(io::copy(&mut stage, w)?))?;
    Ok(())
}
