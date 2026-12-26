use crate::{
    desktop::{Desktop, KeySource, Mode, Screen},
    ui::*,
};
use anyhow::{Result, ensure};
use gpui::{prelude::*, *};
use gpui_component::{IconName, h_flex, v_flex};
use mooseoft_app::{self as core, Profile, Recovery, SecretString};
use rand::{
    SeedableRng,
    rngs::{StdRng, SysRng},
    seq::index,
};
use zeroize::Zeroizing;

pub struct Enrollment {
    name: String,
    pass: Option<SecretString>,
    owner: Recovery,
    words: Option<bip39::Mnemonic>,
    positions: [usize; 2],
    lost_device: Option<String>,
}
#[cfg(test)]
impl Enrollment {
    pub(crate) fn backup_words(&self) -> &bip39::Mnemonic {
        self.words.as_ref().unwrap()
    }

    pub(crate) fn confirmation_words(&self) -> [String; 2] {
        self.positions
            .map(|i| self.backup_words().words().nth(i).unwrap().to_owned())
    }
}

impl Desktop {
    pub fn vault_input(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.restored.is_none() && self.profile().is_some_and(|p| p.is_vault()) {
            let input = self.input(
                "pass",
                "Enter the passphrase for this installation",
                true,
                w,
                cx,
            );
            Some(secret_field("Vault passphrase", &input))
        } else {
            None
        }
    }
    fn start_enrollment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = self.value("name", cx).trim().to_owned();
        let create = self.screen == Screen::Create;
        let expected = self.expected_paper_identity.clone();
        let lost = self.value("lost-device", cx);
        let result = || -> Result<Option<SecretString>> {
            ensure!(!name.is_empty(), "Enter the name your contacts will see.");
            core::check_name(&name).map_err(|_| anyhow::anyhow!(
                "Choose a shorter name using letters, numbers, spaces, hyphens, underscores, periods or apostrophes."
            ))?;
            if !self.vault {
                return Ok(None);
            }
            let pass = Zeroizing::new(self.value("pass", cx));
            ensure!(
                !pass.is_empty() && *pass == *Zeroizing::new(self.value("repeat", cx)),
                "Enter the same nonempty vault passphrase twice."
            );
            Ok(Some(SecretString::from(pass.to_string())))
        };
        let pass = match result() {
            Ok(p) => p,
            Err(e) => {
                self.set_error(e, cx);
                return;
            }
        };
        let words = if create {
            None
        } else {
            let Some(words) = self
                .recovery_words(w, cx)
                .update(cx, |entry, cx| entry.phrase(w, cx))
            else {
                return;
            };
            Some(words)
        };
        self.job(
            "Preparing your identity…",
            w,
            cx,
            move || {
                let (phrase, owner) = match words {
                    Some(words) => (None, Recovery::derive(&words)?),
                    None => {
                        let phrase = core::new_phrase()?;
                        let owner = Recovery::derive_version(&phrase, core::CURRENT_PAPER_VERSION)?;
                        (Some(phrase), owner)
                    }
                };
                if !create && let Some(id) = expected {
                    ensure!(id == owner.fingerprint(), "These recovery words belong to a different identity. Check the paper backup.");
                }
                let mut rng = StdRng::try_from_rng(&mut SysRng)?;
                let mut positions = index::sample(&mut rng, 24, 2).into_vec();
                positions.sort_unstable();
                Ok(Enrollment {
                    name,
                    pass,
                    owner,
                    words: phrase,
                    positions: [positions[0], positions[1]],
                    lost_device: (!create && !lost.trim().is_empty()).then(|| core::parse_fingerprint(&lost)).transpose()?,
                })
            },
            move |v, enrollment, _, _| {
                v.enrollment = Some(enrollment);
                v.clear_fields();
                v.screen = if create { Screen::Backup } else { Screen::Confirm };
            },
        );
    }
    fn enroll(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(enrollment) = &self.enrollment else {
            return;
        };
        if let Some(words) = &enrollment.words {
            for (key, position) in ["word1", "word2"].into_iter().zip(enrollment.positions) {
                if Some(self.value(key, cx).trim()) != words.words().nth(position) {
                    self.error = Some(format!(
                        "Check word {} on your paper and try again.",
                        position + 1
                    ));
                    cx.notify();
                    return;
                }
            }
        }
        let home = match self.home_path() {
            Ok(h) => h,
            Err(e) => {
                self.set_error(e, cx);
                return;
            }
        };
        let enrollment = self.enrollment.take().unwrap();
        let predecessor = self.exposed_predecessor.clone();
        let first_identity = self.empty_profile_folder()
            && predecessor.is_none()
            && !self.stdin
            && self.stdout.is_none();
        let save = move || {
            let profile = if let Some(id) = predecessor {
                Profile::load(&home, &id).and_then(|old| {
                    old.create_after_exposure(
                        &enrollment.name,
                        &enrollment.owner,
                        enrollment.pass.clone(),
                    )
                })
            } else {
                Profile::create_replacement(
                    &home,
                    &enrollment.name,
                    &enrollment.owner,
                    enrollment.pass.clone(),
                    enrollment.lost_device.as_deref(),
                )
            };
            Ok((enrollment, profile))
        };
        self.job("Saving your device credentials…", w, cx, save, move |v, (enrollment, result), w, cx| {
            let profile = match result {
                Ok(profile) => profile,
                Err(error) => {
                    v.enrollment = Some(enrollment);
                    v.set_error(error, cx);
                    return;
                }
            };
            v.active = Some(profile.card.fingerprint().to_string());
            v.expected_paper_identity = None;
            let resume = v.return_to.take();
            v.clear_fields();
            let recovered = enrollment.words.is_none();
            if resume == Some(Screen::ExportCard) {
                v.navigate(Screen::ExportCard, w, cx);
            } else if let Some(Screen::File(mode)) = resume.or(recovered.then_some(Screen::File(Mode::Archive))) {
                v.mode = mode;
                v.screen = Screen::File(mode);
                if recovered && matches!(mode, Mode::Open | Mode::Archive) {
                    v.draft.key = KeySource::Paper;
                    v.restored = Some((std::sync::Arc::new(enrollment.owner), enrollment.pass));
                }
                if recovered {
                    v.info = Some(if resume.is_some() {
                        "Identity restored. Continue with your selected file."
                    } else {
                        "Replacement ready. Send your new contact card and confirm its device code independently. You can also recover an archive here."
                    }.into());
                }
                v.refresh();
            } else {
                v.navigate(Screen::Identity, w, cx);
                if first_identity {
                    v.offer_first_file = true;
                } else {
                    v.info = Some("Your identity is ready. Export your contact card and confirm the device code with your contacts.".into());
                }
            }
        });
    }
    fn cancel_setup(&self, cx: &Context<Self>) -> ActionButton {
        button("cancel-setup", "Cancel")
            .ghost()
            .on_click(cx.listener(|v, _, w, cx| {
                if let Some(screen) = v.return_to.take() {
                    v.clear_fields();
                    v.enrollment = None;
                    v.vault = false;
                    v.error = None;
                    v.screen = screen;
                    w.focus(&v.focus, cx);
                    cx.notify();
                } else {
                    v.navigate(Screen::Identity, w, cx);
                }
            }))
    }

    pub fn setup_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let creating = self.screen == Screen::Create
            || self.enrollment.as_ref().is_some_and(|e| e.words.is_some());
        let step = match self.screen {
            Screen::Backup => 1,
            Screen::Confirm if creating => 2,
            Screen::Confirm => 1,
            _ => 0,
        };
        let body = v_flex().gap_4();
        let progress = setup_progress(creating, step);
        if matches!(self.screen, Screen::Create | Screen::Restore) {
            let create = self.screen == Screen::Create;
            let header = illustrated_header(
                if create {
                    "Name your identity"
                } else {
                    "Restore your identity"
                },
                if create {
                    "Choose the name recipients will see. Write your 24 recovery words on paper in private and back up encrypted files separately."
                } else {
                    "Use your paper backup to set up a replacement identity on this computer."
                },
                if create {
                    art::KEYS_ART
                } else {
                    art::RECOVERY_ART
                },
                if create { 0xdbe7d7 } else { 0xeee0bf },
            );
            let mut form = v_flex().px_5().py_4().gap_3().child(field(
                "Your name",
                &self.input("name", "Full name or business name", false, w, cx),
            ));
            if !create {
                form = form.child(self.recovery_words(w, cx));
                form = form.child(field("Lost device code (optional)", &self.input("lost-device", "From a saved card or a verified contact", false, w, cx)))
                    .child(note("Including the old code lets your next contact card retire that device wherever the card is imported."));
            }
            let system = if cfg!(target_os = "macos") {
                "macOS Keychain"
            } else {
                "System storage"
            };
            let mut storage = segmented_control();
            for (vault, id, label) in [
                (false, "system-store", system),
                (true, "vault", "Passphrase vault"),
            ] {
                storage = storage.child(segment(id, label, self.vault == vault).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if v.vault != vault {
                            v.vault = vault;
                            v.fields.remove("pass");
                            v.fields.remove("repeat");
                            cx.notify();
                        }
                    }),
                ));
            }
            form = form
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(ink("Device credentials").w(px(150.)).text_sm())
                        .child(storage),
                )
                .child(note(if self.vault {
                    "This passphrase unlocks your keys on this computer. You still need the 24 words for recovery."
                } else {
                    "Your system protects the keys you use every day on this computer. Keep the 24 words for recovery."
                }));
            if self.vault {
                form = form
                    .child(secret_field(
                        "New vault passphrase",
                        &self.input("pass", "Passphrase", true, w, cx),
                    ))
                    .child(secret_field(
                        "Confirm passphrase",
                        &self.input("repeat", "Enter it again", true, w, cx),
                    ));
            }
            return body.child(
                sheet()
                    .child(header)
                    .child(progress.px_5().pt_3())
                    .child(form)
                    .child(
                        sheet_footer().child(self.cancel_setup(cx)).child(
                            div().child(
                                button("setup-next", "Continue")
                                    .primary()
                                    .icon(IconName::ArrowRight)
                                    .on_click(cx.listener(|v, _, w, cx| v.start_enrollment(w, cx))),
                            ),
                        ),
                    ),
            );
        }
        let body = body.child(progress);
        let Some(enrollment) = &self.enrollment else {
            return body;
        };
        let fingerprint = enrollment.owner.fingerprint();
        if self.screen == Screen::Backup {
            let Some(words) = &enrollment.words else {
                return body;
            };
            let words: Vec<_> = words.words().collect();
            let mut grid = v_flex().gap_0p5();
            let columns = if w.viewport_size().width < px(740.) {
                3
            } else {
                4
            };
            for (r, row) in words.chunks(columns).enumerate() {
                grid = grid.child(h_flex().gap_2().children(row.iter().enumerate().map(
                    |(i, word)| {
                        h_flex()
                            .flex_1()
                            .gap_2()
                            .px_2()
                            .py_0p5()
                            .bg(rgb(CREAM))
                            .rounded_md()
                            .child(note(format!("{:02}", r * columns + i + 1)).text_xs())
                            .child(ink(word.to_string()).line_height(px(20.)))
                    },
                )));
            }
            let backup = heading(
                "Write down your recovery words",
                "Record all 24 words and the fingerprint. Keep the paper private. Anyone with the words can use your identity and read your files.",
            );
            let next = button("recorded", "I’ve written them down")
                .primary()
                .icon(IconName::Check)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.screen = Screen::Confirm;
                    cx.notify();
                }));
            return body
                .gap_2()
                .child(backup)
                .child(
                    section()
                        .child(note(format!(
                            "Mooseoft Encrypter · English recovery v{}",
                            core::CURRENT_PAPER_VERSION
                        )))
                        .child(grid)
                        .child(self.fingerprint_reader("Public fingerprint", &fingerprint, w, cx)),
                )
                .child(actions().child(self.cancel_setup(cx)).child(next));
        }
        let positions = enrollment.positions;
        let create = enrollment.words.is_some();
        let mut form = section();
        if create {
            for (key, position) in ["word1", "word2"].into_iter().zip(positions) {
                form = form.child(secret_field(
                    format!("Word {}", position + 1),
                    &self.input(key, "From your paper backup", true, w, cx),
                ));
            }
        } else {
            form =
                form.child(self.fingerprint_reader("Recovered fingerprint", &fingerprint, w, cx));
        }
        let (title, help, action) = if create {
            (
                "Check your paper backup",
                "Enter the two numbered words from the copy you just made.",
                "Create identity",
            )
        } else {
            (
                "Compare your fingerprint",
                "Compare every group with the fingerprint on your paper backup before restoring.",
                "Confirm and restore",
            )
        };
        let confirm = div().child(
            button("enroll", action)
                .primary()
                .icon(IconName::Check)
                .on_click(cx.listener(|v, _, w, cx| v.enroll(w, cx))),
        );
        body.child(heading(title, help)).child(form).child(
            actions()
                .child(self.cancel_setup(cx))
                .when(create, |row| {
                    row.child(button("review-words", "Review recovery words").on_click(
                        cx.listener(|v, _, _, cx| {
                            v.clear_fields();
                            v.error = None;
                            v.screen = Screen::Backup;
                            cx.notify();
                        }),
                    ))
                })
                .child(confirm),
        )
    }
}

fn card_header() -> Div {
    h_flex().gap_4().rounded_t_xl().bg(linear_gradient(
        105.,
        linear_color_stop(rgb(0x1d352d), 0.),
        linear_color_stop(rgb(0x426151), 1.),
    ))
}

fn setup_progress(create: bool, current: usize) -> Div {
    let labels: &[&str] = if create {
        &["Identity details", "Paper backup", "Confirm backup"]
    } else {
        &["Recovery details", "Confirm identity"]
    };
    let mut steps = h_flex().gap_2().flex_wrap();
    for (i, &label) in labels.iter().enumerate() {
        let color = if i == current { ORANGE } else { MUTED };
        let marker = div()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(if i == current {
                ORANGE
            } else if i < current {
                SAGE
            } else {
                CREAM
            }))
            .text_color(rgb(if i == current { PAPER } else { MUTED }));
        steps = steps
            .when(i > 0, |row| {
                row.child(div().w(px(16.)).h_px().bg(rgb(LINE)))
            })
            .child(
                h_flex()
                    .gap_1p5()
                    .child(if i < current {
                        marker.child(symbol(IconName::Check, GREEN).size(px(14.)))
                    } else {
                        marker.child((i + 1).to_string())
                    })
                    .child(note(label).text_xs().text_color(rgb(color))),
            );
    }
    steps
}

impl Desktop {
    pub(crate) fn enrollment_actions(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                self.nav_button("new-id", "Create identity", Screen::Create, cx)
                    .primary()
                    .icon(IconName::Plus)
                    .h(px(38.))
                    .px_4(),
            )
            .child(
                self.nav_button("restore", "Recover from paper", Screen::Restore, cx)
                    .icon(IconName::BookOpen)
                    .h(px(38.))
                    .rounded(px(9.))
                    .px_4(),
            )
    }

    fn welcome_identity(&self, cx: &Context<Self>) -> impl IntoElement {
        let title = ink("Create your first identity")
            .text_size(px(26.))
            .line_height(px(32.))
            .text_color(rgb(0xfff9ec));
        let intro =
            note("Your identity lets you sign files in your name and decrypt copies sent to you.")
                .max_w(px(400.))
                .text_color(rgb(0xd3e0d5));
        let header = card_header()
            .p_6()
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_2()
                    .child(title)
                    .child(intro),
            )
            .child(illustration_image(art::KEYS_ART, 108.));
        let instructions = v_flex().flex_1().min_w_0().gap_1()
            .child(ink("Have pen and paper ready"))
            .child(note("Write down 24 recovery words in private and confirm two of them. Anyone with the words can restore your identity."))
            .child(note("Your system or an optional vault passphrase protects keys on this device. Back up encrypted files separately. The words can’t replace a lost file."));
        let backup = h_flex()
            .gap_3()
            .child(illustration_image(art::RECOVERY_ART, 62.))
            .child(instructions);
        section()
            .p_0()
            .gap_0()
            .rounded_xl()
            .overflow_hidden()
            .id("identity-welcome")
            .test_support()
            .child(header)
            .child(
                v_flex()
                    .p_5()
                    .gap_4()
                    .child(backup)
                    .child(self.enrollment_actions(cx)),
            )
    }

    fn first_file_panel(&self, cx: &Context<Self>) -> Div {
        let practice = button("practice-file", "Try Practice.txt")
            .primary()
            .on_click(cx.listener(|v, _, w, cx| {
                v.navigate(Screen::File(Mode::Protect), w, cx);
                v.draft.file = Some(crate::files::Document::Practice);
            }));
        let choose = button("first-file-picker", "Choose my own file…").on_click(cx.listener(
            |v, _, w, cx| {
                v.pick(false, "Choose file", w, cx, |v, path, w, cx| {
                    v.navigate(Screen::File(Mode::Protect), w, cx);
                    v.selected_file(path, cx);
                });
            },
        ));
        section()
            .child(ink("Encrypt your first file").text_lg())
            .child(note("Your identity is ready. Try the built-in example offline or choose a file. You’ll see who can open the copy before you save it. The original stays readable."))
            .child(actions().justify_start()
                .child(practice)
                .child(choose)
                .child(self.nav_button("skip-first-file", "Skip", Screen::Home, cx).ghost()))
    }

    pub(crate) fn identity_card(
        &self,
        profile: &Profile,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = profile.card.fingerprint();
        let storage = if profile.is_vault() {
            "Passphrase vault"
        } else if cfg!(target_os = "macos") {
            "macOS Keychain"
        } else {
            "System secure store"
        };
        let header = card_header()
            .p_5()
            .child(identicon(id).size(px(56.)).rounded_lg())
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(symbol(IconName::CircleCheck, 0xc3dbc8).size(px(14.)))
                            .child(note("Active identity").text_xs().text_color(rgb(0xc3dbc8))),
                    )
                    .child(
                        ink(profile.card.state().name.clone())
                            .text_size(px(25.))
                            .line_height(px(30.))
                            .text_color(rgb(0xfff9ec)),
                    )
                    .child(note(storage).text_color(rgb(0xd3e0d5))),
            )
            .child(illustration_image(art::KEYS_ART, 91.));
        section()
            .p_0()
            .gap_0()
            .rounded_xl()
            .overflow_hidden()
            .child(header)
            .child(div().px_5().py_3().child(crate::device_code::reader(
                "Public fingerprint",
                id,
                None,
                w,
                cx,
            )))
    }

    fn active_identity_panel(
        &self,
        profile: &Profile,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut card = self
            .identity_card(profile, w, cx)
            .id("active-identity")
            .test_support()
            .child(crate::device_code::owner_code(profile.card.head(), w, cx))
            .child(
                h_flex()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .px_3()
                    .py_1()
                    .child(
                        button(
                            "id-details",
                            if self.public_details {
                                "Hide device record"
                            } else {
                                "Device record"
                            },
                        )
                        .ghost()
                        .icon(if self.public_details {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.public_details = !v.public_details;
                            cx.notify();
                        })),
                    ),
            );
        if self.public_details {
            let state = profile.card.state();
            let details = v_flex()
                .px_5()
                .py_3()
                .gap_3()
                .border_t_1()
                .border_color(rgb(LINE))
                .child(self.public_value("Recovery generation", &state.generation, cx));
            card = card.child(details.child(note(profile.path().display().to_string())));
        }
        card
    }

    fn profile_folder(&self, cx: &Context<Self>) -> Div {
        section()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap_3()
            .child(tile(IconName::Folder, PINE, SAGE))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(140.))
                    .gap_1()
                    .child(ink("Profile folder").text_sm())
                    .child(
                        note(
                            self.home
                                .as_ref()
                                .map(|h| h.display().to_string())
                                .unwrap_or_else(|| "Choose a folder for local profiles.".into()),
                        )
                        .text_xs(),
                    ),
            )
            .child(
                button("folder", "Change folder…")
                    .icon(IconName::FolderOpen)
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.pick(true, "Use profile folder", w, cx, |v, p, w, cx| {
                            v.home = Some(p);
                            v.active = None;
                            v.expected_paper_identity = None;
                            v.navigate(Screen::Identity, w, cx);
                        })
                    })),
            )
    }

    pub fn identity_view(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut body = v_flex().gap_4().child(heading(
            "Identities",
            "Manage the identities you use on this computer.",
        ));
        if self.screen == Screen::Exposed {
            let Some(p) = self.profile() else {
                return body;
            };
            let old = p.card.fingerprint().to_owned();
            let action = if p.replacement_setup_guidance().is_some() {
                "Retire identity for company policy replacement"
            } else {
                "Retire identity and set up fresh words"
            };
            return body.child(section().child(ink("Replace exposed recovery words"))
                .child(ink(p.card.state().name.clone()))
                .child(self.fingerprint_reader("Public fingerprint", &old, w, cx))
                .child(note("Retire this identity on this computer, then record fresh words. Keep the old profile to decrypt archives. Tell contacts to retire the old fingerprint and verify your new device code. Anyone who kept the old words and ciphertext can still decrypt that copy."))
                .child(button("confirm-exposure", action).destructive().icon(IconName::TriangleAlert).on_click(cx.listener(move |v, _, w, cx| {
                    let result = v.active_profile().and_then(|p| {
                        ensure!(p.card.fingerprint() == old, "Active identity changed");
                        p.retire_exposed_identity()?;
                        Ok(p.replacement_setup_guidance())
                    });
                    match result {
                        Ok(Some(steps)) => { v.navigate(Screen::Identity, w, cx); v.info = Some(format!("Old fingerprint retired. {steps}")); }
                        Ok(None) => { v.navigate(Screen::Create, w, cx); v.exposed_predecessor = Some(old.clone()); v.info = Some("Old fingerprint retired. Record a new independent paper backup.".into()); }
                        Err(e) => v.set_error(e, cx),
                    }
                }))).child(self.nav_button("cancel-exposure", "Cancel", Screen::Identity, cx)));
        }
        if self.empty_profile_folder() {
            return body
                .child(self.welcome_identity(cx))
                .child(self.profile_folder(cx));
        }
        if let Some(profile) = self.profile() {
            if self.offer_first_file && self.management.blocked.is_none() {
                body = body.child(self.first_file_panel(cx));
            }
            body = body.child(self.active_identity_panel(profile, w, cx));
            if self
                .people
                .iter()
                .any(|person| person.id == profile.card.fingerprint() && person.retired)
            {
                body = body.child(note(
                    "Archive-only identity. These words were reported exposed.",
                ));
            }
        }
        let mut others = self
            .profiles
            .available
            .iter()
            .filter(|p| Some(p.card.fingerprint()) != self.active.as_deref())
            .peekable();
        if others.peek().is_some() {
            let mut list = section().gap_0().p_0().child(
                ink(if self.profile().is_some() {
                    "Other identities"
                } else {
                    "Choose an identity"
                })
                .px_4()
                .py_3(),
            );
            for p in others {
                let id = p.card.fingerprint().to_string();
                list = list.child(
                    h_flex()
                        .gap_3()
                        .px_4()
                        .py_3()
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .child(identicon(&id).size(px(36.)))
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(ink(p.card.state().name.clone()))
                                .child(note(grouped(&id[..12])).text_xs()),
                        )
                        .child(
                            button(SharedString::from(format!("use-{id}")), "Use identity")
                                .rounded(px(8.))
                                .icon(IconName::ArrowRight)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.offer_first_file = false;
                                    v.active = Some(id.clone());
                                    v.expected_paper_identity = None;
                                    v.public_details = false;
                                    v.error = None;
                                    v.info = None;
                                    v.clear_fields();
                                    v.refresh();
                                    cx.notify();
                                })),
                        ),
                );
            }
            body = body.child(list);
        }
        if !self.profiles.unavailable.is_empty() {
            let mut issues = section().gap_3().child(
                h_flex()
                    .gap_2()
                    .child(symbol(IconName::TriangleAlert, ORANGE))
                    .child(ink("Unavailable identities")),
            );
            for issue in &self.profiles.unavailable {
                let row = v_flex().gap_1();
                issues = issues.child(row.child(ink("Profile could not be opened")).child(note(
                    format!("{} · {:#}", issue.path.display(), issue.error),
                )));
            }
            body = body.child(issues);
        }
        let recovery = section()
            .rounded_xl()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(illustration_image(art::RECOVERY_ART, 68.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(ink("Setup and recovery").text_lg())
                            .child(self.enrollment_actions(cx)),
                    ),
            )
            .when(self.profile().is_some(), |panel| {
                panel.child(
                    h_flex().pt_2().border_t_1().border_color(rgb(LINE)).child(
                        self.nav_button(
                            "exposed",
                            "My recovery words were exposed…",
                            Screen::Exposed,
                            cx,
                        )
                        .ghost()
                        .icon(IconName::TriangleAlert),
                    ),
                )
            });
        body.child(recovery).child(self.profile_folder(cx))
    }
}
