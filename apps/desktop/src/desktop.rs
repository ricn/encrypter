use crate::{Launch, contacts::Person, identity::Enrollment};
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
    RawEncrypt,
    RawDecrypt,
}
impl Mode {
    pub fn title(self) -> &'static str {
        match self {
            Self::Protect => "Protect files and folders",
            Self::Share => "Prepare files to share",
            Self::Open => "Open a protected file",
            Self::Archive => "Recover a protected copy",
            Self::RawEncrypt => "Encrypt a plain age file",
            Self::RawDecrypt => "Open a plain age file",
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
    Upgrade,
    Backup,
    Confirm,
    File(Mode),
    Review,
    ProtectCopy,
    Done,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Device,
    Paper,
    External,
}
pub struct Draft {
    pub paths: Vec<PathBuf>,
    pub file: Option<std::fs::File>,
    pub collection: Option<std::sync::Arc<core::Collection>>,
    pub page: usize,
    pub show_contents: bool,
    pub key_file: Option<PathBuf>,
    pub recipients: BTreeSet<String>,
    pub retained: bool,
    pub key: KeySource,
    pub details: bool,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            file: None,
            collection: None,
            page: 0,
            show_contents: false,
            key_file: None,
            recipients: BTreeSet::new(),
            retained: true,
            key: KeySource::Device,
            details: false,
        }
    }
}
pub struct Receipt {
    pub title: String,
    pub message: String,
    pub path: Option<PathBuf>,
}
pub struct Desktop {
    pub screen: Screen,
    pub home: Option<PathBuf>,
    pub profiles: core::ProfileInventory,
    pub active: Option<String>,
    pub people: Vec<Person>,
    pub selected_person: Option<String>,
    pub draft: Draft,
    pub fields: BTreeMap<&'static str, Entity<InputState>>,
    pub focus: FocusHandle,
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
    pub return_to: Option<Mode>,
    pub limit: u64,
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
            profiles: Default::default(),
            people: vec![],
            selected_person: None,
            draft: Draft::default(),
            fields: BTreeMap::new(),
            focus: cx.focus_handle(),
            error,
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
            limit: core::DEFAULT_MAX_STAGING_BYTES,
            stdin,
            stdout,
            piped_consumed: Default::default(),
            public_details: false,
        };
        if let Some(path) = args.file.filter(|_| !stdin) {
            app.selected_file(path, cx);
        }
        app.refresh();
        w.focus(&app.focus);
        app
    }
    pub fn home_path(&self) -> Result<PathBuf> {
        self.home
            .clone()
            .context("Choose your profile folder in Identity.")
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
    pub(crate) fn reviewed_profile(&self, id: &str) -> Result<Profile> {
        let displayed = self
            .profiles
            .available
            .iter()
            .find(|p| p.card.fingerprint() == id)
            .context("Choose an available identity.")?;
        let current = Profile::load(&self.home_path()?, id)?;
        ensure!(
            displayed.company_policy() == current.company_policy(),
            "Company recovery changed. Reopen this screen to review the current recipient."
        );
        Ok(current)
    }
    pub fn refresh(&mut self) {
        self.people.clear();
        match self.home_path().and_then(|home| Profile::discover(&home)) {
            Ok(list) => self.profiles = list,
            Err(e) => {
                self.profiles = Default::default();
                self.error = Some(format!("{e:#}"));
                return;
            }
        }
        if self.active.is_none()
            && let [only] = self.profiles.available.as_slice()
            && self
                .profiles
                .unavailable
                .iter()
                .all(|issue| issue.is_prototype())
        {
            self.active = Some(only.card.fingerprint().into());
        }
        if self.active.is_some() && self.profile().is_none() {
            self.error = Some(
                "That identity is unavailable in this folder. Choose an identity to continue."
                    .into(),
            );
            // Keep an explicit choice until the user selects a different profile.
        }
        if let Some(p) = self.profile() {
            match Person::load(p) {
                Ok(people) => self.people = people,
                Err(e) => self.error = Some(format!("{e:#}")),
            }
        }
    }
    pub fn navigate(&mut self, to: Screen, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.enrollment = None;
        self.restored = None;
        self.staged = None;
        self.copy_target = None;
        self.pending_policy = None;
        self.exposed_predecessor = None;
        self.receipt = None;
        self.vault = false;
        self.fields.clear();
        self.return_to = None;
        self.selected_person = None;
        self.public_details = false;
        self.error = None;
        self.info = None;
        self.draft = Draft::default();
        if let Screen::File(mode) = to {
            self.mode = mode;
            if mode == Mode::Archive {
                self.draft.key = KeySource::Paper;
            }
        }
        self.screen = to;
        self.refresh();
        w.focus(&self.focus);
        cx.notify();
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
        let message = if matches!(
            e.downcast_ref::<core::FileError>(),
            Some(core::FileError::WrongKey | core::FileError::WrongAudience)
        ) {
            "This identity can’t open this file. Choose another identity or ask the sender for a new copy.".into()
        } else if detail == "destination already exists" {
            "A file already has that name. Choose a new name or another folder.".into()
        } else if detail == "temporary staging byte limit exceeded" {
            "Checking this file needs more temporary storage. Open Advanced to raise the staging limit and try again.".into()
        } else if e
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::StorageFull)
        {
            "The disk is full. Free up some space and try again.".into()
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
                    w.focus(&v.focus);
                    cx.notify();
                    return;
                }
                match result {
                    Ok(value) => finish(v, value, w, cx),
                    Err(e) => v.set_error(e, cx),
                }
                w.focus(&v.focus);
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
        if matches!(self.mode, Mode::Protect | Mode::Share) {
            self.pick_inputs(false, w, cx);
        } else {
            self.pick(false, "Choose file", w, cx, |v, path, _, cx| {
                v.selected_file(path, cx)
            });
        }
    }

    pub fn pick_inputs(&mut self, folders_only: bool, w: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: !folders_only,
            directories: folders_only || cx.can_select_mixed_files_and_dirs(),
            multiple: true,
            prompt: Some("Choose".into()),
        };
        self.pick_paths(options, w, cx, |v, paths, w, cx| {
            v.drop_paths(&paths, w, cx)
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
    pub fn completed(&mut self, title: &str, message: String, path: Option<PathBuf>) {
        self.fields.clear();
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
            title: title.into(),
            message,
            path,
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
        file: Option<std::fs::File>,
        can_cancel: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Result<crate::files::Source> {
        let total = file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map(|m| m.len());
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
