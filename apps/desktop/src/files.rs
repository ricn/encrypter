use crate::desktop::{Desktop, KeySource, Mode, Screen};
use anyhow::{Context as _, Result, ensure};
use gpui::{Context, Window};
use mooseoft_app::{self as core, CheckedExport, Profile, ReaderIdentity, Recovery, SecretString};
use std::{
    fs::File,
    io::{self, Read, Seek},
    path::PathBuf,
};

pub const PRACTICE_NAME: &str = "Practice.txt";
pub const PRACTICE_TEXT: &str = "This is my practice file.\n";

// The example has no filesystem path. A user file with the same name is always a real file.
pub enum Document {
    Local(File),
    #[cfg(feature = "guest-candidate")]
    Pinned(core::GuestSource),
    Practice,
}

impl Document {
    pub fn byte_length(&self) -> Option<u64> {
        match self {
            #[cfg(feature = "guest-candidate")]
            Self::Pinned(source) => source.reader().ok()?.metadata().ok().map(|m| m.len()),
            Self::Local(file) => file.metadata().ok().map(|m| m.len()),
            Self::Practice => Some(PRACTICE_TEXT.len() as u64),
        }
    }
}

pub fn open_regular(path: &std::path::Path) -> Result<Document> {
    // A file outside the guest profile may still be a valid ordinary input.
    // Only the pinned variant can enter the guest path.
    #[cfg(feature = "guest-candidate")]
    if let Ok(source) = core::GuestSource::open(path) {
        return Ok(Document::Pinned(source));
    }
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
    Ok(Document::Local(file))
}

pub struct Source {
    pub file: Option<Document>,
    pub pipe: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub progress: std::sync::Arc<crate::progress::FileProgress>,
}
impl Source {
    pub fn open(self) -> Result<impl Read> {
        let reader: Box<dyn Read> = match self.file {
            #[cfg(feature = "guest-candidate")]
            Some(Document::Pinned(source)) => {
                let mut file = source.reader()?;
                file.rewind()?;
                Box::new(file)
            }
            Some(Document::Local(mut file)) => {
                file.rewind()?;
                Box::new(file)
            }
            Some(Document::Practice) => Box::new(PRACTICE_TEXT.as_bytes()),
            None => {
                let pipe = self.pipe.as_ref().context("No input selected.")?;
                // Hold the lock from the availability check through the reader's last read.
                let input = io::stdin().lock();
                ensure!(
                    !pipe.load(std::sync::atomic::Ordering::Relaxed),
                    "Standard input was already consumed."
                );
                Box::new(input)
            }
        };
        Ok(self.progress.reader(reader, self.pipe))
    }
}
enum PaperKey {
    Restored(std::sync::Arc<Recovery>),
    Words(bip39::Mnemonic),
}

enum FileKey {
    Device(Box<Profile>),
    Paper {
        key: PaperKey,
        home: Option<PathBuf>,
        expected: Option<String>,
    },
}
impl FileKey {
    fn check(
        self,
        source: Source,
        pass: Option<SecretString>,
        archive: bool,
        staging_limit: u64,
    ) -> Result<CheckedExport> {
        match self {
            Self::Device(p) => ReaderIdentity::daily(&p, &p.unlock(pass)?)?
                .with_staging_limit(staging_limit)
                .check_file(source.open()?),
            Self::Paper {
                key,
                home,
                expected,
            } => {
                let owner = match key {
                    PaperKey::Restored(owner) => owner,
                    PaperKey::Words(words) => std::sync::Arc::new(Recovery::derive(&words)?),
                };
                ensure!(
                    expected.is_none_or(|id| id == owner.fingerprint()),
                    "These words belong to a different identity."
                );
                let profile = home
                    .as_deref()
                    .map(|h| Profile::find_for_recovery(h, &owner.fingerprint()))
                    .transpose()?
                    .flatten();
                let reader = ReaderIdentity::recovery(owner, profile.as_ref())?
                    .with_recovery_home(home.as_deref())
                    .with_staging_limit(staging_limit);
                if archive {
                    let profile = profile.as_ref().context(
                        "Restore this identity on this computer before preparing an encrypted copy.",
                    )?;
                    let device = profile.unlock(pass)?;
                    reader.check_archive(source.open()?, &device)
                } else {
                    reader.check_file(source.open()?)
                }
            }
        }
    }
}

impl Desktop {
    pub fn start_recovery_test(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(receipt) = &self.receipt else { return };
        let (Some(path), Some(sender)) = (&receipt.path, &receipt.recovery_identity) else {
            return;
        };
        // Report a missing archive before asking for any words.
        let file = match open_regular(path) {
            Ok(file) => file,
            Err(error) => return self.set_error(error, cx),
        };
        let path = path.clone();
        let key = KeySource::TestPaper(sender.clone());
        self.navigate(Screen::File(Mode::Open), w, cx);
        self.draft.key = key;
        self.draft.paths.push(path);
        self.draft.file = Some(file);
    }

    fn file_key(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<Option<FileKey>> {
        let expected = match &self.draft.key {
            KeySource::Device => {
                return Ok(Some(FileKey::Device(Box::new(self.active_profile()?))));
            }
            KeySource::TestPaper(id) => Some(id.clone()),
            KeySource::Paper if self.mode == Mode::Archive => self
                .active
                .clone()
                .or_else(|| self.expected_paper_identity.clone()),
            KeySource::Paper => self.expected_paper_identity.clone(),
        };
        let key = if !self.draft.testing_recovery()
            && let Some((owner, _)) = &self.restored
        {
            PaperKey::Restored(owner.clone())
        } else {
            let Some(words) = self
                .recovery_words(w, cx)
                .update(cx, |entry, cx| entry.phrase(w, cx))
            else {
                return Ok(None);
            };
            if self.draft.testing_recovery() {
                // A failed or canceled check must also discard the submitted entry.
                self.paper = None;
            }
            PaperKey::Words(words)
        };
        Ok(Some(FileKey::Paper {
            key,
            home: self.home.clone(),
            expected,
        }))
    }
    pub fn file_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.draft.staging_correction = None;
        if let Err(e) = self.begin_file(w, cx) {
            self.set_error(e, cx);
        }
    }
    fn draft_source(
        &mut self,
        can_cancel: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Result<Source> {
        let file = match &self.draft.file {
            // The archive may have been replaced while the user was entering 24 words.
            _ if self.draft.testing_recovery() => Some(open_regular(
                self.draft
                    .paths
                    .first()
                    .context("Choose an archive to check.")?,
            )?),
            #[cfg(feature = "guest-candidate")]
            Some(Document::Pinned(source)) => Some(Document::Local(source.reader()?)),
            Some(Document::Local(file)) => Some(Document::Local(file.try_clone()?)),
            Some(Document::Practice) => Some(Document::Practice),
            None => None,
        };
        self.read_source(file, can_cancel, w, cx)
    }

    fn check_share_selection(&mut self, previous_count: usize) -> Result<()> {
        ensure!(
            previous_count == self.draft.recipients.len(),
            "The contact list changed. Review the recipients before sharing."
        );
        let required = self.profile().and_then(|p| p.company_policy());
        if let Some(person) = self.people.iter().find(|p| {
            !p.usable
                && (self.draft.recipients.contains(&p.id)
                    || required.is_some_and(|policy| policy.recipient == p.id))
        }) {
            self.fields.remove("recipient-search");
            anyhow::bail!(
                "Review {} before sharing. {}",
                person.label(),
                person.guidance()
            );
        }
        Ok(())
    }

    fn begin_file(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.draft.file.is_some() || self.draft.collection.is_some() || self.has_piped_input(),
            if self.stdin {
                "Standard input was already read. Restart the pipeline or choose a file."
            } else {
                "Choose a file first."
            }
        );
        let mode = self.mode;
        if mode != Mode::Open
            && let Some(profile) = self.profile()
        {
            profile.check_managed_encryption()?;
        }
        #[cfg(feature = "guest-candidate")]
        if mode == Mode::Share && self.draft.guest {
            return self.begin_guest(w, cx);
        }
        if mode == Mode::Share {
            ensure!(
                !self.draft.recipients.is_empty()
                    || self.profile().is_some_and(|p| p.company_policy().is_some()),
                "Choose at least one verified contact."
            );
            let selected = self.draft.recipients.len();
            self.refresh_due_contacts()?;
            self.check_share_selection(selected)?;
        }
        if matches!(mode, Mode::Open | Mode::Archive) {
            let staging_limit = self
                .draft
                .staging_limit_bytes(cx)
                .map_err(|error| {
                    self.draft.reveal_staging_limit(match error.kind() {
                        std::num::IntErrorKind::PosOverflow => {
                            "Enter a smaller number of bytes or leave the limit blank."
                        }
                        _ => {
                            "Use digits only, such as 1048576 for 1 MiB, or leave the limit blank."
                        }
                    });
                    anyhow::anyhow!("The staging limit must be a whole number of bytes.")
                })?
                .unwrap_or(core::DEFAULT_MAX_STAGING_BYTES);
            let Some(key) = self.file_key(w, cx)? else {
                return Ok(());
            };
            let pass = self.pass(cx);
            let source = self.draft_source(true, w, cx)?;
            let stdout = self.stdout.is_some();
            self.job(
                "Checking the complete signed file…",
                w,
                cx,
                move || {
                    if let Some(size) = source.progress.total {
                        core::FileOperation::Decrypt.check_space(size, None)?;
                    }
                    let checked = key.check(source, pass, mode == Mode::Archive, staging_limit)?;
                    ensure!(
                        !(stdout && mode != Mode::Archive && checked.collection().is_some()),
                        "Decrypt this collection without --stdout to save it to a new folder."
                    );
                    Ok(checked)
                },
                |v, file, _, _| {
                    v.restored = None;
                    v.draft.page = 0;
                    v.draft.show_contents = false;
                    v.staged = Some(file);
                    v.screen = Screen::Review;
                    v.paper = None;
                    v.fields.remove("pass");
                    v.draft.staging_limit = None;
                    v.public_details = false;
                },
            );
            return Ok(());
        }
        if self.stdout.is_some() {
            self.write_file(None, w, cx);
        } else {
            self.save_as("parcel.moose", w, cx, |v, p, w, cx| {
                v.write_file(Some(p), w, cx)
            });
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
        ensure!(
            matches!(mode, Mode::Protect | Mode::Share),
            "Decrypt and review this signed file first."
        );
        let profile =
            self.reviewed_profile(self.active.as_deref().context("Choose an identity.")?)?;
        let collection = self.draft.collection.clone();
        let practice = self.draft.is_practice();
        let mut name = self.value("display", cx);
        if name.trim().is_empty() {
            name = collection
                .as_ref()
                .map(|plan| plan.suggested_name())
                .or_else(|| self.draft.paths.first()?.file_name()?.to_str())
                .unwrap_or(if practice { PRACTICE_NAME } else { "document" })
                .to_owned();
        }
        let recipients = if mode == Mode::Share {
            // The profile watcher pauses while the native save dialog is open.
            let selected = self.draft.recipients.len();
            self.reload_people()?;
            self.check_share_selection(selected)?;
            let mut selected: Vec<_> = self.draft.recipients.iter().cloned().collect();
            // The Share picker can contain just its locked company recipient.
            if let Some(policy) = profile.company_policy()
                && selected.is_empty()
                && policy.recipient != profile.card.fingerprint()
            {
                selected.push(policy.recipient.clone());
            }
            selected
        } else {
            Vec::new()
        };
        let retained = mode == Mode::Protect || self.draft.retained;
        let source = if collection.is_none() {
            Some(self.draft_source(false, w, cx)?)
        } else {
            None
        };
        let pipe = self.stdout.clone();
        let write = move || {
            // Collections carry their exact tar size to the shared encryption path.
            if let Some(size) = source.as_ref().and_then(|s| s.progress.total) {
                core::FileOperation::Protect.check_space(size, path.as_deref())?;
            }
            let mut recovery_identity = None;
            crate::output::publish(path.as_deref(), pipe.as_deref(), |out| {
                let device = profile.unlock(pass)?;
                let audience = if let Some(plan) = collection {
                    profile.encrypt_collection(&device, &plan, out, &name, &recipients, retained)
                } else {
                    profile.encrypt(
                        &device,
                        source.context("Choose a file first.")?.open()?,
                        out,
                        &name,
                        &recipients,
                        retained,
                    )
                }?;
                // Use the published audience, including any required company recipient.
                if path.is_some() {
                    recovery_identity = audience
                        .into_iter()
                        .find(|r| r.fingerprint == profile.card.fingerprint())
                        .map(|r| r.fingerprint);
                }
                Ok(())
            })?;
            Ok((path, recovery_identity))
        };
        self.job("Encrypting the file…", w, cx, write, move |v, (path, recovery_identity), w, _| {
            let (title, description) = match mode {
                Mode::Share => (
                    "Ready to share",
                    "Deliver this encrypted copy using your usual email, drive or file service.",
                ),
                _ if practice => (
                    "Encrypted copy saved",
                    "Choose Test my recovery copy to check your paper backup. You can also decrypt this file later from File desk.",
                ),
                _ => (
                    "Encrypted copy saved",
                    "Your original stays readable where it is. Back up the encrypted copy separately.",
                ),
            };
            if path.is_none() {
                w.remove_window();
            }
            v.completed(title, description.into(), path, recovery_identity);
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
        self.job("Encrypting your personal copy…", w, cx, move || {
            let result = (|| {
                let profile = profile?;
                profile.check_managed_encryption()?;
                file.protect_for(&profile, &profile.unlock(pass)?, &path, authority.as_deref(), |_| Ok(()))
            })();
            Ok((file,path,result))
        }, |v,(file,path,result),_,cx| match result {
            Ok(()) => v.completed("Personal copy encrypted", "Your fresh identity signed this archive and holds its reading and recovery keys.".into(), Some(path), None),
            Err(e) => { v.staged = Some(file); v.screen = Screen::Review; v.set_error(e,cx); }
        });
    }

    pub fn export_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let archive = self.mode == Mode::Archive;
        if archive && !self.can_save_encrypted_copy(cx) {
            return;
        }
        let Some(file) = &self.staged else { return };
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
                            "This device can now decrypt the recovered copy with its everyday credentials."
                        } else if folder {
                            "Your files and folders are ready in the selected location."
                        } else {
                            "The saved file can be opened by anyone with access to its location."
                        }
                        .into(),
                        path,
                        None,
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

#[cfg(feature = "guest-candidate")]
impl Desktop {
    fn begin_guest(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.stdout.is_none(),
            "Guest attachments require a new file. Reopen without --stdout."
        );
        let Some(Document::Pinned(source)) = &self.draft.file else {
            anyhow::bail!(
                "Choose one regular file of at most 32 MiB. Links, executable files, folders and streams are unavailable for guests."
            );
        };
        let name = self.value("display", cx);
        let profile = self.profile().context("Choose an identity.")?;
        let plan = profile.preview_guest_source(
            source,
            (!name.is_empty()).then_some(name.as_str()),
            self.draft.retained,
        )?;
        let Some((policy, device)) = plan.company_recovery() else {
            self.save_guest(plan, w, cx);
            return Ok(());
        };
        use gpui::{PromptButton, PromptLevel};
        let detail = format!(
            "{} can open this attachment with the company device or recovery words, even with Include me off.\n\nRecovery identity\n{}\n\nRecovery device\n{}",
            policy.name,
            crate::ui::grouped(&policy.recipient),
            crate::ui::grouped(device)
        );
        let answer = w.prompt(
            PromptLevel::Info,
            "Required company recovery",
            Some(&detail),
            &[
                PromptButton::cancel("Go back"),
                PromptButton::new("Continue to save"),
            ],
            cx,
        );
        self.busy = Some("Review company recovery.");
        cx.notify();
        cx.spawn_in(w, async move |view, cx| {
            let approved = matches!(answer.await, Ok(1));
            let _ = view.update_in(cx, |v, w, cx| {
                v.busy = None;
                if approved {
                    v.save_guest(plan, w, cx);
                } else {
                    v.guest_focus.save.restore(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    fn save_guest(&mut self, plan: core::GuestPlan, w: &mut Window, cx: &mut Context<Self>) {
        self.save_as("attachment.mguest", w, cx, move |v, path, w, cx| {
            let Some(id) = v.active.as_deref() else {
                return v.set_error(anyhow::anyhow!("Choose an identity."), cx);
            };
            let profile = match v.reviewed_profile(id) {
                Ok(profile) => profile,
                Err(error) => return v.set_error(error, cx),
            };
            let pass = v.pass(cx);
            v.job(
                "Signing the guest attachment…",
                w,
                cx,
                move || {
                    let receipt = profile.publish_guest(&profile.unlock(pass)?, plan, &path)?;
                    Ok((path, receipt))
                },
                |v, (path, receipt), w, cx| {
                    let reference = receipt.reference;
                    let message =
                        format!("Reference {reference} · Attach only the saved .mguest file.");
                    v.completed("Send the file", message, Some(path), None);
                    if let Some(done) = &mut v.receipt {
                        done.guest = Some(crate::guest_delivery::GuestReceipt::new(
                            receipt.key,
                            reference,
                            w,
                            cx,
                        ));
                        v.guest_focus.attachment.restore(w, cx);
                    }
                },
            );
        });
    }

    pub(crate) fn has_guest_receipt(&self) -> bool {
        self.receipt.as_ref().is_some_and(|r| r.guest.is_some())
    }

    pub(crate) fn confirm_clear_guest(
        &mut self,
        to: Option<Screen>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui::{PromptButton, PromptLevel};
        let answer = w.prompt(
            PromptLevel::Warning,
            "Clear the guest key?",
            Some("This is the only time Mooseoft can show this key. If you lose it, create a fresh pair from the original. Clearing the key cannot revoke an existing pair or erase clipboard history."),
            &[PromptButton::cancel("Keep key"), PromptButton::new("Clear key")],
            cx,
        );
        self.busy = Some("Confirm whether to clear the key.");
        cx.notify();
        cx.spawn_in(w, async move |view, cx| {
            let clear = matches!(answer.await, Ok(1));
            let _ = view.update_in(cx, |v, w, cx| {
                v.busy = None;
                if clear {
                    v.receipt = None;
                    if let Some(screen) = to {
                        v.navigate(screen, w, cx);
                    } else {
                        w.remove_window();
                    }
                } else {
                    v.guest_focus.done.restore(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
