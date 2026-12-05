use crate::desktop::{Desktop, KeySource, Mode, Screen};
use anyhow::{Context as _, Result, ensure};
use gpui::{Context, Window};
use mooseoft_app::{self as core, CheckedExport, Profile, ReaderIdentity, Recovery, SecretString};
use std::{
    fs::File,
    io::{self, Read, Seek},
    path::PathBuf,
};
use zeroize::Zeroizing;

pub fn open_regular(path: &std::path::Path) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .with_context(|| format!("Open {}", path.display()))?;
    ensure!(file.metadata()?.is_file(), "Choose one regular file.");
    Ok(file)
}

pub struct Source {
    pub file: Option<File>,
    pub pipe: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub progress: std::sync::Arc<crate::progress::FileProgress>,
}
impl Source {
    pub fn open(self) -> Result<impl Read> {
        let reader: Box<dyn Read> = if let Some(mut file) = self.file {
            file.rewind()?;
            Box::new(file)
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
            None => std::sync::Arc::new(Recovery::from_paper(words)?),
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
        archive: bool,
    ) -> Result<CheckedExport> {
        match self {
            Self::Device(p) => {
                ReaderIdentity::daily(&p, &p.unlock(pass)?)?.check_file(source.open()?)
            }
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
                    .with_recovery_home(home.as_deref());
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
                    self.active
                        .clone()
                        .or_else(|| self.expected_paper_identity.clone())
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
            !self.draft.paths.is_empty() || self.has_piped_input(),
            "Choose a file first."
        );
        let mode = self.mode;
        if mode == Mode::Share {
            ensure!(
                !self.draft.recipients.is_empty()
                    || self.profile().is_some_and(|p| p.company_policy().is_some()),
                "Choose at least one verified contact."
            );
        }
        if matches!(mode, Mode::Open | Mode::Archive) {
            let key = self.file_key(cx)?;
            let pass = self.pass(cx);
            let source = self.read_source(
                self.draft.file.as_ref().map(File::try_clone).transpose()?,
                true,
                w,
                cx,
            )?;
            let stdout = self.stdout.is_some();
            self.job(
                "Checking the complete signed file…",
                w,
                cx,
                move || {
                    if let Some(size) = source.progress.total {
                        core::FileOperation::Decrypt.check_space(size, None)?;
                    }
                    let checked = key.check(source, pass, mode == Mode::Archive)?;
                    ensure!(
                        !(stdout && mode != Mode::Archive && checked.collection().is_some()),
                        "Open this collection without --stdout to save it to a new folder."
                    );
                    Ok(checked)
                },
                |v, file, _, _| {
                    v.restored = None;
                    v.draft.page = 0;
                    v.draft.show_contents = false;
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
            _ => "parcel.moose",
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
        let profile = if matches!(mode, Mode::Protect | Mode::Share) {
            Some(self.reviewed_profile(self.active.as_deref().context("Choose an identity.")?)?)
        } else {
            None
        };
        let raw_key = if mode == Mode::RawDecrypt {
            Some(self.file_key(cx)?)
        } else {
            None
        };
        let collection = self.draft.collection.clone();
        let mut name = self.value("display", cx);
        if name.trim().is_empty() {
            name = collection
                .as_ref()
                .map(|plan| plan.suggested_name())
                .or_else(|| self.draft.paths.first()?.file_name()?.to_str())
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
            let mut selected: Vec<_> = self.draft.recipients.iter().cloned().collect();
            // The Share picker can contain just its locked company recipient.
            if let Some(p) = &profile
                && let Some(policy) = p.company_policy()
                && selected.is_empty()
                && policy.recipient != p.card.fingerprint()
            {
                selected.push(policy.recipient.clone());
            }
            selected
        } else {
            Vec::new()
        };
        let retained = mode == Mode::Protect || self.draft.retained;
        let source = if collection.is_none() {
            Some(self.read_source(
                self.draft.file.as_ref().map(File::try_clone).transpose()?,
                false,
                w,
                cx,
            )?)
        } else {
            None
        };
        let status = if mode == Mode::RawDecrypt {
            "Opening the age file…"
        } else {
            "Protecting the file…"
        };
        let pipe = self.stdout.clone();
        let write = move || {
            // Collections carry their exact tar size to the shared encryption path.
            if let Some(size) = source.as_ref().and_then(|s| s.progress.total) {
                let operation = match mode {
                    Mode::RawEncrypt => core::FileOperation::EncryptAge,
                    Mode::RawDecrypt => core::FileOperation::Decrypt,
                    _ => core::FileOperation::Protect,
                };
                operation.check_space(size, path.as_deref())?;
            }
            crate::output::publish(path.as_deref(), pipe.as_deref(), |out| {
                match mode {
                    Mode::Protect | Mode::Share => {
                        let p = profile.context("Choose an identity.")?;
                        let device = p.unlock(pass)?;
                        if let Some(plan) = collection {
                            p.encrypt_collection(
                                &device,
                                &plan,
                                out,
                                &name,
                                &recipients,
                                retained,
                            )?;
                        } else {
                            p.encrypt(
                                &device,
                                source.context("Choose a file first.")?.open()?,
                                out,
                                &name,
                                &recipients,
                                retained,
                            )?;
                        }
                    }
                    Mode::RawEncrypt => core::raw_encrypt(
                        source.context("Choose a file first.")?.open()?,
                        out,
                        &recipients,
                    )?,
                    Mode::RawDecrypt => {
                        let key = raw_key.context("Choose an age key.")?.raw_key(pass)?;
                        core::raw_decrypt(
                            source.context("Choose a file first.")?.open()?,
                            out,
                            key.as_ref(),
                        )?;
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
    pub fn write_personal(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.copy_target.clone() else {
            return;
        };
        let profile = self.reviewed_profile(&target);
        let authority = self
            .fields
            .remove("replacement-authority")
            .map(|s| s.read(cx).value().to_string());
        let pass = self
            .fields
            .remove("copy-pass")
            .map(|s| SecretString::from(s.read(cx).value().to_string()));
        let Some(mut file) = self.staged.take() else {
            return;
        };
        self.job("Protecting your personal copy…", w, cx, move || {
            let result = (|| {
                let profile = profile?;
                file.protect_for(&profile, &profile.unlock(pass)?, &path, authority.as_deref(), |_| Ok(()))
            })();
            Ok((file,path,result))
        }, |v,(file,path,result),_,cx| match result {
            Ok(()) => v.completed("Personal copy protected", "Your fresh identity signed this archive and holds its reading and recovery keys.".into(), Some(path)),
            Err(e) => { v.staged = Some(file); v.screen = Screen::Review; v.set_error(e,cx); }
        });
    }

    pub fn export_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &self.staged else { return };
        let archive = self.mode == Mode::Archive;
        let suggested = if archive {
            "restored.moose"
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
        let folder = !archive && file.collection().is_some();
        // The review button authorizes this staged object only. Keep it on a failed save for retry.
        let pipe = self.stdout.clone();
        self.job(
            "Saving your copy…",
            w,
            cx,
            move || {
                let result = if folder {
                    path.as_deref().context("Choose a new folder.").and_then(|p| file.save(core::Destination::Directory(p), |_| Ok(())))
                } else {
                    crate::output::publish(path.as_deref(), pipe.as_deref(), |destination| {
                        file.save(destination, |_| Ok(()))
                    })
                };
                Ok((file, path, result))
            },
            move |v, (file, path, result), w, cx| match result {
                Ok(()) => {
                    if path.is_none() {
                        w.remove_window();
                    }
                    v.completed(
                        if archive { "Recovered copy saved" } else if folder { "Unencrypted folder saved" } else { "Unencrypted copy saved" },
                        if archive {
                            "This device can now open the recovered copy with its everyday credentials."
                        } else if folder {
                            "Your files and folders are ready in the selected location."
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
