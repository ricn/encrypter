use crate::desktop::{Desktop, KeySource, Mode, Screen};
use anyhow::{Context as _, Result, ensure};
use gpui::{Context, Window};
use mooseoft_app::{self as core, CheckedExport, Profile, ReaderIdentity, Recovery, SecretString};
use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
};
use zeroize::Zeroizing;

pub struct Source {
    pub path: Option<PathBuf>,
    pub pipe: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub progress: std::sync::Arc<crate::progress::FileProgress>,
}
impl Source {
    pub fn open(self) -> Result<impl Read> {
        let reader: Box<dyn Read> = if let Some(path) = self.path {
            Box::new(File::open(&path).with_context(|| format!("Open {}", path.display()))?)
        } else {
            let pipe = self.pipe.context("No input selected.")?;
            ensure!(
                !pipe.swap(true, std::sync::atomic::Ordering::Relaxed),
                "Standard input was already consumed."
            );
            Box::new(io::stdin().lock())
        };
        Ok(self.progress.reader(reader))
    }
}
enum FileKey {
    Device(Box<Profile>),
    Paper {
        owner: Option<std::sync::Arc<Recovery>>,
        words: Zeroizing<String>,
        home: Option<PathBuf>,
        expected: Option<String>,
    },
    External(PathBuf),
}
impl FileKey {
    fn owner(
        owner: Option<std::sync::Arc<Recovery>>,
        words: &str,
        expected: Option<&str>,
    ) -> Result<std::sync::Arc<Recovery>> {
        let owner = match owner {
            Some(owner) => owner,
            None => std::sync::Arc::new(Recovery::derive(&core::parse_phrase(words)?)?),
        };
        ensure!(
            expected.is_none_or(|id| id == owner.fingerprint()),
            "These words belong to a different identity."
        );
        Ok(owner)
    }
    fn check(
        self,
        source: Source,
        pass: Option<SecretString>,
        limit: u64,
        archive: bool,
    ) -> Result<CheckedExport> {
        match self {
            Self::Device(p) => ReaderIdentity::daily(&p, &p.unlock(pass)?)?
                .with_staging_limit(limit)
                .check_file(source.open()?),
            Self::Paper {
                owner,
                words,
                home,
                expected,
            } => {
                let owner = Self::owner(owner, &words, expected.as_deref())?;
                let profile = home
                    .as_deref()
                    .map(|h| Profile::find(h, &owner.fingerprint()))
                    .transpose()?
                    .flatten();
                let reader = ReaderIdentity::recovery(owner, profile.as_ref())?
                    .with_recovery_home(home.as_deref())
                    .with_staging_limit(limit);
                if archive {
                    let profile = profile.as_ref().context(
                        "Restore this identity on this computer before preparing a protected copy.",
                    )?;
                    reader.check_archive(source.open()?, &profile.unlock(pass)?)
                } else {
                    reader.check_file(source.open()?)
                }
            }
            Self::External(_) => {
                anyhow::bail!("An external age key can only open a plain age file.")
            }
        }
    }
    fn raw_key(self, pass: Option<SecretString>) -> Result<Box<dyn core::AgeIdentity>> {
        match self {
            Self::Device(p) => Ok(Box::new(p.unlock(pass)?.reading())),
            Self::Paper {
                owner,
                words,
                expected,
                ..
            } => Ok(Box::new(
                Self::owner(owner, &words, expected.as_deref())?
                    .reading
                    .clone(),
            )),
            Self::External(path) => core::read_age_identity(&path),
        }
    }
}

impl Desktop {
    fn file_key(&mut self, cx: &Context<Self>) -> Result<FileKey> {
        match self.draft.key {
            KeySource::Device => Ok(FileKey::Device(Box::new(self.active_profile()?))),
            KeySource::Paper => Ok(FileKey::Paper {
                words: Zeroizing::new(self.value("words", cx)),
                owner: self.restored.as_ref().map(|(owner, _)| owner.clone()),
                home: self.home.clone(),
                expected: if self.mode == Mode::Archive {
                    self.active.clone()
                } else {
                    self.expected_paper_identity.clone()
                },
            }),
            KeySource::External => Ok(FileKey::External(
                self.draft
                    .key_file
                    .clone()
                    .context("Choose an age identity file.")?,
            )),
        }
    }
    pub fn file_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.begin_file(w, cx) {
            self.set_error(e, cx);
        }
    }
    fn begin_file(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.draft.path.is_some() || self.has_piped_input(),
            "Choose a file first."
        );
        let mode = self.mode;
        if mode == Mode::Share {
            ensure!(
                !self.draft.recipients.is_empty(),
                "Choose at least one verified contact."
            );
        }
        if matches!(mode, Mode::Open | Mode::Archive) {
            let limit = self.limit;
            let key = self.file_key(cx)?;
            let pass = self.pass(cx);
            let source = self.read_source(self.draft.path.clone(), true, w, cx)?;
            self.job(
                "Checking the complete signed file…",
                w,
                cx,
                move || key.check(source, pass, limit, mode == Mode::Archive),
                |v, file, _, _| {
                    v.restored = None;
                    v.staged = Some(file);
                    v.screen = Screen::Review;
                    v.fields.remove("words");
                    v.fields.remove("pass");
                    v.public_details = false;
                },
            );
            return Ok(());
        }
        let name = match mode {
            Mode::RawDecrypt => "opened-file",
            Mode::RawEncrypt => "parcel.age",
            _ => "parcel.moose.age",
        };
        if self.stdout.is_some() {
            self.write_file(None, w, cx);
        } else {
            self.save_as(name, w, cx, |v, p, w, cx| v.write_file(Some(p), w, cx));
        }
        Ok(())
    }
    fn write_file(&mut self, path: Option<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.start_write(path, w, cx) {
            self.set_error(e, cx);
        }
    }
    fn start_write(
        &mut self,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Some(path) = &path {
            ensure!(
                !path.try_exists()?,
                "That name already exists. Choose a new name."
            );
        }
        let mode = self.mode;
        let pass = self.pass(cx);
        let limit = self.limit;
        let profile = if matches!(mode, Mode::Protect | Mode::Share) {
            Some(self.active_profile()?)
        } else {
            None
        };
        let raw_key = if mode == Mode::RawDecrypt {
            Some(self.file_key(cx)?)
        } else {
            None
        };
        let mut name = self.value("display", cx);
        if name.trim().is_empty() {
            name = self
                .draft
                .path
                .as_ref()
                .and_then(|p| p.file_name()?.to_str())
                .unwrap_or("document")
                .to_owned();
        }
        let recipients = if mode == Mode::RawEncrypt {
            let keys = self
                .value("recipients", cx)
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            ensure!(!keys.is_empty(), "Enter at least one public age recipient.");
            keys
        } else if mode == Mode::Share {
            self.draft.recipients.iter().cloned().collect()
        } else {
            Vec::new()
        };
        let retained = mode == Mode::Protect || self.draft.retained;
        let source = self.read_source(self.draft.path.clone(), false, w, cx)?;
        let status = if mode == Mode::RawDecrypt {
            "Opening the age file…"
        } else {
            "Protecting the file…"
        };
        let pipe = self.stdout.clone();
        let write = move || {
            crate::output::publish(path.as_deref(), pipe.as_deref(), |out| {
                match mode {
                    Mode::Protect | Mode::Share => {
                        let p = profile.context("Choose an identity.")?;
                        p.encrypt(
                            &p.unlock(pass)?,
                            source.open()?,
                            out,
                            &name,
                            &recipients,
                            retained,
                        )?;
                    }
                    Mode::RawEncrypt => core::raw_encrypt(source.open()?, out, &recipients)?,
                    Mode::RawDecrypt => {
                        let key = raw_key.context("Choose an age key.")?.raw_key(pass)?;
                        core::raw_decrypt_with_limit(source.open()?, out, key.as_ref(), limit)?;
                    }
                    _ => anyhow::bail!("Open and review this signed file first."),
                }
                Ok(())
            })?;
            Ok(path)
        };
        self.job(status, w, cx, write, move |v, path, w, _| {
            let (title, description) = match mode {
                Mode::RawDecrypt => (
                    "Unencrypted copy saved",
                    "Plain age files do not identify their sender.",
                ),
                Mode::Share => (
                    "Ready to share",
                    "Deliver this protected copy using your usual email, drive or file service.",
                ),
                _ => (
                    "Protected copy saved",
                    "Your original file is still in its original location.",
                ),
            };
            if path.is_none() {
                w.remove_window();
            }
            v.completed(title, description.into(), path);
        });
        Ok(())
    }
    pub fn export_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &self.staged else { return };
        let archive = self.mode == Mode::Archive;
        let suggested = if archive {
            "restored.moose.age"
        } else {
            file.report().name.as_str()
        }
        .to_owned();
        if self.stdout.is_some() && !archive {
            self.write_checked(None, w, cx);
        } else {
            self.save_as(&suggested, w, cx, |v, p, w, cx| {
                v.write_checked(Some(p), w, cx)
            });
        }
    }
    fn write_checked(&mut self, path: Option<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut file) = self.staged.take() else {
            return;
        };
        let archive = self.mode == Mode::Archive;
        // The review button authorizes this staged object only. Keep it on a failed save for retry.
        let pipe = self.stdout.clone();
        self.job(
            "Saving your copy…",
            w,
            cx,
            move || {
                let result = crate::output::publish(path.as_deref(), pipe.as_deref(), |destination| {
                    file.save(destination, |_| Ok(()))
                });
                Ok((file, path, result))
            },
            move |v, (file, path, result), w, cx| match result {
                Ok(()) => {
                    if path.is_none() {
                        w.remove_window();
                    }
                    v.completed(
                        if archive { "Recovered copy saved" } else { "Unencrypted copy saved" },
                        if archive {
                            "This device can now open the recovered copy with its everyday credentials."
                        } else {
                            "The saved file can be opened by anyone with access to its location."
                        }
                        .into(),
                        path,
                    );
                }
                Err(e) => {
                    v.staged = Some(file);
                    v.set_error(e, cx);
                }
            },
        );
    }
}
