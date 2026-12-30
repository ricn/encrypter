#[cfg(feature = "guest-candidate")]
use crate::controls::ButtonFocus;
use crate::{Launch, contacts::Person, files::Document, identity::Enrollment};
use anyhow::{Context as _, Result, ensure};
use gpui::{prelude::*, *};
use gpui_component::input::InputState;
use mooseoft_app::{self as core, CheckedExport, Profile, Recovery, SecretString};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Protect,
    Share,
    Open,
    Archive,
}
impl Mode {
    pub fn title(self) -> &'static str {
        match self {
            Self::Protect => "Encrypt files and folders",
            Self::Share => "Prepare files to share",
            Self::Open => "Decrypt a file",
            Self::Archive => "Recover an encrypted copy",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    People,
    ImportCard,
    ExportCard,
    Verify,
    RetireContact,
    Exposed,
    Identity,
    Advanced,
    CompanyPolicy,
    IssuePolicy,
    Create,
    Restore,
    Backup,
    Confirm,
    File(Mode),
    Review,
    ProtectCopy,
    Done,
}
impl Screen {
    pub(crate) fn is_contacts(self) -> bool {
        matches!(
            self,
            Self::People | Self::Verify | Self::RetireContact | Self::ImportCard | Self::ExportCard
        )
    }
}
#[derive(Clone, PartialEq, Eq)]
pub enum KeySource {
    Device,
    Paper,
    // Check the creator's paper even when other recipients can also open the archive.
    TestPaper(String),
}
pub struct Draft {
    pub paths: Vec<PathBuf>,
    pub file: Option<Document>,
    pub collection: Option<std::sync::Arc<core::Collection>>,
    // Identity setup clears the form fields while keeping the selected file and its budget.
    pub staging_limit: Option<Entity<InputState>>,
    pub focus_staging_limit: bool,
    pub staging_correction: Option<&'static str>,
    pub page: usize,
    pub show_contents: bool,
    pub recipients: BTreeSet<String>,
    #[cfg(feature = "guest-candidate")]
    pub guest: bool,
    pub retained: bool,
    pub key: KeySource,
    pub details: bool,
}
impl Draft {
    pub fn guest_share(&self) -> bool {
        #[cfg(feature = "guest-candidate")]
        {
            self.guest
        }
        #[cfg(not(feature = "guest-candidate"))]
        {
            false
        }
    }

    pub fn testing_recovery(&self) -> bool {
        matches!(self.key, KeySource::TestPaper(_))
    }

    pub fn is_practice(&self) -> bool {
        matches!(self.file, Some(Document::Practice))
    }

    pub fn staging_limit_text(&self, cx: &App) -> SharedString {
        self.staging_limit
            .as_ref()
            .map(|field| field.read(cx).value())
            .unwrap_or_default()
    }

    pub fn staging_limit_bytes(&self, cx: &App) -> Result<Option<u64>, std::num::ParseIntError> {
        match self.staging_limit_text(cx).trim() {
            "" => Ok(None),
            value => value.parse().map(Some),
        }
    }

    pub fn reveal_staging_limit(&mut self, correction: &'static str) {
        self.staging_correction = Some(correction);
        self.details = true;
        self.focus_staging_limit = true;
    }
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            file: None,
            collection: None,
            staging_limit: None,
            focus_staging_limit: false,
            staging_correction: None,
            page: 0,
            show_contents: false,
            recipients: BTreeSet::new(),
            #[cfg(feature = "guest-candidate")]
            guest: false,
            retained: true,
            key: KeySource::Device,
            details: false,
        }
    }
}
#[cfg(feature = "guest-candidate")]
pub struct GuestFocus {
    pub choose: ButtonFocus,
    pub save: ButtonFocus,
    pub attachment: ButtonFocus,
    pub done: ButtonFocus,
}
pub struct Receipt {
    #[cfg(feature = "guest-candidate")]
    pub guest: Option<crate::guest_delivery::GuestReceipt>,
    pub title: String,
    pub message: String,
    pub path: Option<PathBuf>,
    pub recovery_identity: Option<String>,
}
pub struct Desktop {
    pub screen: Screen,
    pub home: Option<PathBuf>,
    pub profiles: core::ProfileInventory,
    pub profile_error: Option<String>,
    pub management: core::provision::Status,
    pub active: Option<String>,
    pub offer_first_file: bool,
    pub people: Vec<Person>,
    pub recovery_device: Option<core::CompanyRecoveryDevice>,
    pub selected_person: Option<String>,
    pub draft: Draft,
    pub fields: BTreeMap<&'static str, Entity<InputState>>,
    pub(crate) device_code: Option<crate::device_code::DeviceCode>,
    pub(crate) paper: Option<Entity<crate::recovery_words::RecoveryWords>>,
    pub focus: FocusHandle,
    #[cfg(feature = "guest-candidate")]
    pub guest_focus: GuestFocus,
    pub error: Option<String>,
    pub info: Option<String>,
    pub busy: Option<&'static str>,
    pub progress: Option<std::sync::Arc<crate::progress::FileProgress>>,
    pub mode: Mode,
    pub staged: Option<CheckedExport>,
    pub exposed_predecessor: Option<String>,
    pub pending_policy: Option<(Vec<u8>, core::CompanyPolicy)>,
    pub copy_target: Option<String>,
    pub receipt: Option<Receipt>,
    pub vault: bool,
    pub enrollment: Option<Enrollment>,
    pub restored: Option<(std::sync::Arc<Recovery>, Option<SecretString>)>,
    pub expected_paper_identity: Option<String>,
    pub return_to: Option<Screen>,
    pub stdin: bool,
    pub stdout: Option<std::sync::Arc<crate::output::StdoutExport>>,
    pub piped_consumed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub public_details: bool,
}

impl Desktop {
    pub fn new(
        args: Launch,
        stdout: Option<std::sync::Arc<crate::output::StdoutExport>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let home = args.home.map_or_else(core::default_home, Ok);
        let error = home.as_ref().err().map(|e| format!("{e:#}"));
        let stdin = args.file.as_deref() == Some(Path::new("-"));
        let open = args.file.is_some() && !stdin;
        let active = args.identity;
        let mut app = Self {
            screen: if open {
                Screen::File(Mode::Open)
            } else {
                Screen::Home
            },
            home: home.ok(),
            expected_paper_identity: active.clone(),
            active,
            offer_first_file: false,
            profiles: Default::default(),
            people: vec![],
            recovery_device: None,
            selected_person: None,
            draft: Draft::default(),
            fields: BTreeMap::new(),
            device_code: None,
            paper: None,
            focus: cx.focus_handle(),
            #[cfg(feature = "guest-candidate")]
            guest_focus: GuestFocus {
                choose: ButtonFocus::new(cx),
                save: ButtonFocus::new(cx),
                attachment: ButtonFocus::new(cx),
                done: ButtonFocus::new(cx),
            },
            profile_error: error,
            management: core::provision::status(None),
            error: None,
            info: None,
            busy: None,
            progress: None,
            mode: Mode::Open,
            staged: None,
            exposed_predecessor: None,
            pending_policy: None,
            copy_target: None,
            receipt: None,
            vault: false,
            enrollment: None,
            restored: None,
            return_to: None,
            stdin,
            stdout,
            piped_consumed: Default::default(),
            public_details: false,
        };
        if let Some(path) = args.file.filter(|_| !stdin) {
            app.selected_file(path, cx);
        }
        app.refresh();
        if !open && !stdin && app.empty_profile_folder() {
            app.screen = Screen::Identity;
        }
        #[cfg(feature = "guest-candidate")]
        {
            let view = cx.weak_entity();
            w.on_window_should_close(cx, move |w, cx| {
                view.update(cx, |v, cx| {
                    if v.has_guest_receipt() {
                        if v.busy.is_none() {
                            v.confirm_clear_guest(None, w, cx);
                        }
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
            });
        }
        Self::watch_profiles(w, cx);
        w.focus(&app.focus, cx);
        app
    }
    pub fn home_path(&self) -> Result<PathBuf> {
        self.home
            .clone()
            .context("Choose your profile folder in Identities.")
    }
    pub fn profile(&self) -> Option<&Profile> {
        self.profiles
            .available
            .iter()
            .find(|p| Some(p.card.fingerprint()) == self.active.as_deref())
    }
    pub fn active_profile(&self) -> Result<Profile> {
        let id = self
            .active
            .as_deref()
            .context("Choose or set up an identity first.")?;
        Profile::load(&self.home_path()?, id)
    }
    pub fn empty_profile_folder(&self) -> bool {
        self.home.is_some()
            && self.profile_error.is_none()
            && self.profiles.available.is_empty()
            && self.profiles.unavailable.is_empty()
    }

    pub(crate) fn reviewed_profile(&self, id: &str) -> Result<Profile> {
        let displayed = self
            .profiles
            .available
            .iter()
            .find(|p| p.card.fingerprint() == id)
            .context("Choose an available identity.")?;
        let current = Profile::load(&self.home_path()?, id)?;
        ensure!(
            displayed.same_company_audience(&current),
            "Company recovery changed. Reopen this screen to review the current recipient."
        );
        Ok(current)
    }
    pub fn refresh(&mut self) {
        self.reload_profiles(true);
    }

    fn reload_profiles(&mut self, auto_select: bool) {
        let Some(home) = &self.home else { return };
        self.profile_error = None;
        self.recovery_device = None;
        self.profiles = Profile::discover(home).unwrap_or_else(|e| {
            self.profile_error = Some(format!("Couldn’t read {}. {e:#}", home.display()));
            Default::default()
        });
        // Retired development profiles are never usable in this client. Keep
        // them on disk, but don't let them block setup or identity selection.
        self.profiles
            .unavailable
            .retain(|issue| !issue.is_prototype());
        if self.active.is_some() && self.profile().is_none() {
            self.active = None;
            self.offer_first_file = false;
            self.selected_person = None;
            self.device_code = None;
            self.public_details = false;
            self.draft.recipients.clear();
            self.restored = None;
            self.info = None;
            if self.screen == Screen::IssuePolicy {
                self.clear_fields();
            } else if !matches!(
                self.screen,
                Screen::Create | Screen::Restore | Screen::Backup | Screen::Confirm
            ) {
                self.fields.remove("pass");
                self.fields.remove("card-pass");
            }
        }
        if let Some(id) = &self.expected_paper_identity {
            if self
                .profiles
                .available
                .iter()
                .any(|p| p.card.fingerprint() == id)
            {
                self.active = Some(id.clone());
            } else if self.profile_error.is_none() {
                self.profile_error = Some("The requested identity is unavailable in this folder. Choose an identity or recover it from paper.".into());
            }
        } else if auto_select
            && self.active.is_none()
            && let [only] = self.profiles.available.as_slice()
            && self.profiles.unavailable.is_empty()
        {
            self.active = Some(only.card.fingerprint().into());
        }
        self.management = core::provision::status(self.profile());
        if matches!(self.screen, Screen::File(_)) && self.file_write_paused() {
            self.fields.remove("pass");
            self.paper = None;
            if self.restored.take().is_some() {
                self.info = Some("Identity restored. Send your new contact card and confirm its device code independently. You can still decrypt existing files.".into());
            }
        }
        if self.screen == Screen::ProtectCopy && self.management.blocked.is_some() {
            self.cancel_personal_copy();
        }
        if let Some(p) = self.profile() {
            if self.screen == Screen::CompanyPolicy && p.company_policy().is_some() {
                match p.company_recovery_device() {
                    Ok(device) => self.recovery_device = Some(device),
                    Err(e) => self.profile_error = Some(format!("{e:#}")),
                }
                self.people.clear();
                return;
            }
            if let Err(e) = self.reload_people() {
                self.people.clear();
                self.profile_error = Some(format!("{e:#}"));
            }
        } else {
            self.people.clear();
        }
    }

    pub(crate) fn reload_people(&mut self) -> Result<()> {
        let people = Person::load(self.profile().context("Choose an identity.")?)?;
        // A still-blocked selection can be removed or reviewed. A different client
        // may have renewed it or confirmed another device since the last review.
        let selected = self.draft.recipients.len();
        self.draft.recipients.retain(|id| {
            let Some(current) = people.iter().find(|p| p.id == *id) else {
                return false;
            };
            !current.usable
                || self.people.iter().any(|old| {
                    old.id == *id && old.usable && old.selected_head == current.selected_head
                })
        });
        if selected != self.draft.recipients.len() {
            self.info = Some(
                "Contacts changed. Review the recipients and select any renewed contacts again."
                    .into(),
            );
        }
        self.people = people;
        Ok(())
    }

    pub(crate) fn cancel_personal_copy(&mut self) {
        self.copy_target = None;
        self.fields.remove("copy-pass");
        self.fields.remove("replacement-authority");
        self.screen = Screen::Review;
    }

    // The profile watcher waits while a native dialog is open.
    pub(crate) fn can_save_encrypted_copy(&mut self, cx: &mut Context<Self>) -> bool {
        if core::provision::status(self.profile()).ready {
            return true;
        }
        self.refresh();
        cx.notify();
        false
    }

    fn showing_policy_status(&self) -> bool {
        self.screen == Screen::CompanyPolicy && self.pending_policy.is_none()
    }

    // Refresh only the address book. Keep the company audience the sender reviewed.
    pub(crate) fn refresh_due_contacts(&mut self) -> Result<bool> {
        let now = core::now()?;
        if !self
            .people
            .iter()
            .any(|p| p.status.next_change.is_some_and(|t| t <= now))
        {
            return Ok(false);
        }
        self.reload_people()?;
        Ok(true)
    }

    fn watch_profiles(w: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(w, |v, w, cx| {
            if w.is_window_active()
                && v.busy.is_none()
                && (matches!(v.screen, Screen::Identity | Screen::Home)
                    || v.showing_policy_status())
            {
                v.refresh();
                cx.notify();
            }
        })
        .detach();
        cx.spawn(async move |view, cx| {
            let mut last = None;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let Ok(home) = view.update(cx, |v, cx| {
                    if v.busy.is_none()
                        && matches!(
                            v.screen,
                            Screen::People | Screen::Verify | Screen::File(Mode::Share)
                        )
                    {
                        match v.refresh_due_contacts() {
                            Ok(false) => {}
                            Ok(true) => cx.notify(),
                            Err(e) => {
                                v.people.clear();
                                v.set_error(e, cx);
                            }
                        }
                    }
                    v.home.clone()
                }) else {
                    break;
                };
                let Some(path) = home else { continue };
                let snapshot = cx
                    .background_executor()
                    .spawn(async move {
                        let state = core::ProfileInventory::folder_state(&path)
                            .map_err(|e| format!("{e:#}"));
                        (path, state, core::provision::status(None))
                    })
                    .await;
                if last.as_ref() == Some(&snapshot) {
                    continue;
                }
                let applied = view.update(cx, |v, cx| {
                    if v.home.as_ref() != Some(&snapshot.0) || v.busy.is_some() {
                        return false;
                    }
                    let library = matches!(v.screen, Screen::Home | Screen::Identity);
                    // Keep the profile shown for an open review until its action revalidates
                    // the policy on disk. A removed active profile still invalidates the draft.
                    if snapshot.2.device == v.management.device
                        && snapshot.2.managed == v.management.managed
                        && snapshot.2.sequence == v.management.sequence
                        && snapshot.2.ready == v.management.ready
                        && !library
                        && !v.showing_policy_status()
                        && v.profile().is_some_and(|p| {
                            snapshot
                                .1
                                .as_ref()
                                .is_ok_and(|files| files.contains_key(&p.path()))
                        })
                    {
                        return true;
                    }
                    v.reload_profiles(library);
                    cx.notify();
                    true
                });
                if matches!(applied, Ok(true)) {
                    last = Some(snapshot);
                }
            }
        })
        .detach();
    }

    pub fn navigate(&mut self, to: Screen, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        #[cfg(feature = "guest-candidate")]
        if self.has_guest_receipt() {
            self.confirm_clear_guest(Some(to), w, cx);
            return;
        }
        self.offer_first_file = false;
        self.enrollment = None;
        self.restored = None;
        self.staged = None;
        self.copy_target = None;
        self.pending_policy = None;
        self.exposed_predecessor = None;
        self.receipt = None;
        self.vault = false;
        // Entering Contacts from the sidebar should keep the same draft as Manage contacts.
        let share = Screen::File(Mode::Share);
        if to.is_contacts()
            && (self.screen == share
                || (self.screen.is_contacts() && self.return_to == Some(share)))
        {
            self.return_to = Some(share);
            self.fields.remove("alias");
            self.fields.remove("card-pass");
            self.device_code = None;
        } else {
            self.clear_fields();
            self.return_to = None;
            self.draft = Draft::default();
        }
        self.selected_person = None;
        self.public_details = false;
        self.error = None;
        self.info = None;
        if let Screen::File(mode) = to {
            self.mode = mode;
            if mode == Mode::Archive {
                self.draft.key = KeySource::Paper;
            }
        }
        self.screen = to;
        self.refresh();
        w.focus(&self.focus, cx);
        cx.notify();
    }
    pub(crate) fn clear_fields(&mut self) {
        self.fields.clear();
        self.device_code = None;
        self.paper = None;
    }
    pub fn value(&self, key: &str, cx: &App) -> String {
        self.fields
            .get(key)
            .map(|s| s.read(cx).value().to_string())
            .unwrap_or_default()
    }
    pub fn pass(&self, cx: &App) -> Option<SecretString> {
        if let Some((_, pass)) = &self.restored {
            return pass.clone();
        }
        self.fields
            .get("pass")
            .map(|s| SecretString::from(s.read(cx).value().to_string()))
    }
    pub fn input(
        &mut self,
        key: &'static str,
        hint: &'static str,
        secret: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        self.fields
            .entry(key)
            .or_insert_with(|| cx.new(|cx| InputState::new(w, cx).placeholder(hint).masked(secret)))
            .clone()
    }
    pub fn set_error(&mut self, e: anyhow::Error, cx: &mut Context<Self>) {
        let detail = e.to_string();
        let message = if matches!(e.downcast_ref(), Some(core::FileError::WrongKey)) {
            match self.draft.key {
                KeySource::Device => "This device could not open the archive. If you replaced your device, try Recovery words for one-time access or Advanced → Recover encrypted copy for daily use. If the sender left you out, ask for a new copy.".into(),
                KeySource::Paper | KeySource::TestPaper(_) => "These recovery words could not open the archive. Check which identity the sender used. If they left you out, ask for a new copy.".into(),
            }
        } else if matches!(e.downcast_ref(), Some(core::FileError::WrongAudience)) {
            "The signed recipient list does not authorize this identity. Choose another identity or ask the sender for a new copy.".into()
        } else if let Some(conflict) = e.downcast_ref::<core::OwnDeviceConflict>() {
            format!(
                "{conflict} In Identities & recovery, select the signing identity with fingerprint {}. Check its device code, then open the same fingerprint in Contacts to verify it.",
                crate::ui::grouped(&conflict.fingerprint)
            )
        } else if core::staging_limit_exceeded(&e) {
            self.draft
                .reveal_staging_limit(if self.stdin && self.draft.file.is_none() {
                    "Restart the pipeline and raise or clear the limit."
                } else {
                    "Raise or clear the limit and check again."
                });
            "Temporary staging byte limit exceeded.".into()
        } else if detail == "destination already exists" {
            "A file already has that name. Choose a new name or another folder.".into()
        } else if e
            .downcast_ref::<std::io::Error>()
            .is_some_and(|err| err.kind() == std::io::ErrorKind::StorageFull)
        {
            format!(
                "{}. Free up space on that drive or choose another save location.",
                format!("{e:#}").trim_end_matches('.')
            )
        } else {
            format!("{e:#}")
        };
        self.error = Some(message);
        cx.notify();
    }
    pub fn job<T: Send + 'static>(
        &mut self,
        status: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        finish: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(status);
        self.error = None;
        self.info = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn_in(w, async move |view, cx| {
            let result = task.await;
            let _ = view.update_in(cx, |v, w, cx| {
                v.busy = None;
                if v.progress.take().is_some_and(|p| p.canceled()) {
                    v.info = Some("File check canceled.".into());
                    w.focus(&v.focus, cx);
                    cx.notify();
                    return;
                }
                w.focus(&v.focus, cx);
                match result {
                    Ok(value) => finish(v, value, w, cx),
                    Err(e) => v.set_error(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn pick(
        &mut self,
        directory: bool,
        label: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
        selected: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.pick_paths(
            PathPromptOptions {
                files: !directory,
                directories: directory,
                multiple: false,
                prompt: Some(label.into()),
            },
            w,
            cx,
            move |v, paths, w, cx| {
                if let Some(path) = paths.into_iter().next() {
                    selected(v, path, w, cx);
                }
            },
        );
    }

    fn pick_paths(
        &mut self,
        options: PathPromptOptions,
        w: &mut Window,
        cx: &mut Context<Self>,
        selected: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy.is_some() {
            return;
        }
        let picker = cx.prompt_for_paths(options);
        self.busy = Some("Choosing a location…");
        cx.notify();
        cx.spawn_in(w, async move |view, cx| {
            let result = picker.await.map_err(anyhow::Error::from).and_then(|v| v);
            let _ = view.update_in(cx, |v, w, cx| {
                v.busy = None;
                #[cfg(feature = "guest-candidate")]
                if v.draft.guest_share() && v.screen == Screen::File(Mode::Share) {
                    v.guest_focus.choose.restore(w, cx);
                }
                match result {
                    Ok(Some(paths)) => {
                        if !paths.is_empty() {
                            selected(v, paths, w, cx);
                        }
                    }
                    Ok(None) => (),
                    Err(e) => v.set_error(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn save_as(
        &mut self,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
        selected: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let dir = self
            .draft
            .paths
            .first()
            .and_then(|p| p.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let picker = cx.prompt_for_new_path(&dir, Some(name));
        self.busy = Some("Choosing a destination…");
        cx.notify();
        cx.spawn_in(w, async move |view, cx| {
            let result = picker.await.map_err(anyhow::Error::from).and_then(|v| v);
            let _ = view.update_in(cx, |v, w, cx| {
                v.busy = None;
                #[cfg(feature = "guest-candidate")]
                if v.draft.guest_share() && v.screen == Screen::File(Mode::Share) {
                    v.guest_focus.save.restore(w, cx);
                }
                match result {
                    Ok(Some(path)) => selected(v, path, w, cx),
                    Ok(None) => (),
                    Err(e) => v.set_error(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn selected_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match crate::files::open_regular(&path) {
            Ok(file) => {
                self.draft.paths = vec![path];
                self.draft.staging_correction = None;
                self.draft.file = Some(file);
                self.draft.collection = None;
                self.fields.remove("display");
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }
    pub fn pick_source(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.mode, Mode::Protect | Mode::Share) && !self.draft.guest_share() {
            self.pick_inputs(false, w, cx);
        } else {
            self.pick(false, "Choose file", w, cx, |v, path, _, cx| {
                v.selected_file(path, cx)
            });
        }
    }

    pub(crate) fn start_file_task(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let piped = self.has_piped_input();
        if self.screen == Screen::Home
            && !piped
            && (mode == Mode::Open || cx.can_select_mixed_files_and_dirs())
        {
            self.choose_inputs(Some(mode), false, w, cx);
        } else {
            self.navigate(Screen::File(mode), w, cx);
            if mode == Mode::Open && !piped {
                self.pick_source(w, cx);
            }
        }
    }

    pub(crate) fn start_desk_selection(
        &mut self,
        mode: Mode,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::Home || self.busy.is_some() || paths.is_empty() {
            return;
        }
        if mode == Mode::Open && !matches!(paths, [path] if path.is_file()) {
            self.error = Some("Drop one encrypted file onto Decrypt.".into());
            cx.notify();
            return;
        }
        self.navigate(Screen::File(mode), w, cx);
        self.drop_paths(paths, w, cx);
    }

    pub fn pick_inputs(&mut self, folders_only: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.choose_inputs(None, folders_only, w, cx);
    }

    fn choose_inputs(
        &mut self,
        task: Option<Mode>,
        folders_only: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let single = task == Some(Mode::Open);
        let options = PathPromptOptions {
            files: !folders_only,
            directories: !single && (folders_only || cx.can_select_mixed_files_and_dirs()),
            multiple: !single,
            prompt: Some("Choose".into()),
        };
        self.pick_paths(options, w, cx, move |v, paths, w, cx| {
            if let Some(mode) = task {
                v.start_desk_selection(mode, &paths, w, cx);
            } else {
                v.drop_paths(&paths, w, cx);
            }
        });
    }

    pub fn set_inputs(&mut self, paths: Vec<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            self.draft.paths.clear();
            self.draft.file = None;
            self.draft.collection = None;
            self.fields.remove("display");
            self.error = None;
            cx.notify();
        } else if let [path] = paths.as_slice()
            && !path.is_dir()
        {
            self.selected_file(path.clone(), cx);
        } else {
            self.job(
                "Counting files and folders…",
                w,
                cx,
                move || {
                    let plan = core::Collection::from_paths(&paths)?;
                    Ok((paths, plan))
                },
                |v, (paths, plan), _, _| {
                    v.draft.page = 0;
                    v.draft.paths = paths;
                    v.draft.file = None;
                    v.draft.collection = Some(std::sync::Arc::new(plan));
                    v.fields.remove("display");
                },
            );
        }
    }
    pub fn completed(
        &mut self,
        title: &str,
        message: String,
        path: Option<PathBuf>,
        recovery_identity: Option<String>,
    ) {
        self.clear_fields();
        self.restored = None;
        self.enrollment = None;
        self.staged = None;
        self.copy_target = None;
        self.pending_policy = None;
        self.exposed_predecessor = None;
        self.return_to = None;
        self.draft.file = None;
        self.screen = Screen::Done;
        self.receipt = Some(Receipt {
            #[cfg(feature = "guest-candidate")]
            guest: None,
            title: title.into(),
            message,
            path,
            recovery_identity,
        });
    }
    pub fn has_piped_input(&self) -> bool {
        self.stdin
            && !self
                .piped_consumed
                .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn read_source(
        &mut self,
        file: Option<Document>,
        can_cancel: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Result<crate::files::Source> {
        let total = file.as_ref().and_then(Document::byte_length);
        let pipe = if file.is_none() {
            ensure!(self.has_piped_input(), "Choose a file first.");
            Some(self.piped_consumed.clone())
        } else {
            None
        };
        let progress = std::sync::Arc::new(crate::progress::FileProgress::new(
            total,
            can_cancel && file.is_some(),
        ));
        self.progress = Some(progress.clone());
        let watching = progress.clone();
        cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                let active = view.update(cx, |v, cx| {
                    let active = v
                        .progress
                        .as_ref()
                        .is_some_and(|p| std::sync::Arc::ptr_eq(p, &watching));
                    if active {
                        cx.notify();
                    }
                    active
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        Ok(crate::files::Source {
            file,
            pipe,
            progress,
        })
    }
}
