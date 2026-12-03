use crate::{
    desktop::{Desktop, KeySource, Mode, Screen},
    ui::*,
};
use anyhow::{Result, ensure};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants, h_flex, v_flex};
use mooseoft_app::{self as core, Profile, Recovery, SecretString};
use rand::{rngs::OsRng, seq::index};
use zeroize::Zeroizing;

pub struct Enrollment {
    name: String,
    pass: Option<SecretString>,
    owner: Recovery,
    words: Option<bip39::Mnemonic>,
    positions: [usize; 2],
    lost_device: Option<String>,
    upgrading: bool,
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
        let upgrading = self.screen == Screen::Upgrade;
        let expected = if upgrading {
            self.active.clone()
        } else {
            self.expected_paper_identity.clone()
        };
        let lost = self.value("lost-device", cx);
        let words = Zeroizing::new(self.value("words", cx));
        let result = || -> Result<Option<SecretString>> {
            ensure!(!name.is_empty(), "Enter the name your contacts will see.");
            core::check_name(&name).map_err(|_| anyhow::anyhow!(
                "Choose a shorter name using letters, numbers, spaces, hyphens, underscores, periods or apostrophes."
            ))?;
            if !self.vault {
                return Ok(None);
            }
            let pass = Zeroizing::new(self.value("pass", cx));
            if upgrading {
                ensure!(
                    !pass.is_empty(),
                    "Unlock the existing vault to upgrade this identity."
                );
                return Ok(Some(SecretString::from(pass.to_string())));
            }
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
        self.job(
            "Preparing your identity…",
            w,
            cx,
            move || {
                let phrase = create.then(core::new_phrase).transpose()?;
                let owner = match &phrase {
                    Some(words) => Recovery::derive_version(words, core::CURRENT_PAPER_VERSION)?,
                    None => Recovery::from_paper(&words)?,
                };
                if !create && let Some(id) = expected {
                    ensure!(id == owner.fingerprint(), "These recovery words belong to a different identity. Check the paper backup.");
                }
                let positions = index::sample(&mut OsRng, 24, 2).into_vec();
                Ok(Enrollment {
                    upgrading,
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
                v.fields.clear();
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
        let save = move || {
            let profile = if enrollment.upgrading {
                Profile::load(&home, &enrollment.owner.fingerprint()).and_then(|current| {
                    current.upgrade_encryption(
                        &enrollment.name,
                        &enrollment.owner,
                        enrollment.pass.clone(),
                    )
                })
            } else if let Some(id) = predecessor {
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
        self.job("Saving your device credentials…", w, cx, save, |v, (enrollment, result), w, cx| {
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
            if enrollment.upgrading {
                v.navigate(Screen::Identity, w, cx);
                v.info = Some("Signed encryption upgraded. Share your updated contact card and confirm the new device code with each contact.".into());
                return;
            }
            let draft = v.return_to.take();
            v.fields.clear();
            v.refresh();
            let recovered = enrollment.words.is_none();
            if let Some(mode) = draft.or(recovered.then_some(Mode::Archive)) {
                v.mode = mode;
                v.screen = Screen::File(mode);
                if recovered && matches!(mode, Mode::Open | Mode::RawDecrypt | Mode::Archive) {
                    v.draft.key = KeySource::Paper;
                    v.restored = Some((std::sync::Arc::new(enrollment.owner), enrollment.pass));
                }
                if recovered {
                    v.info = Some(if draft.is_some() {
                        "Identity restored. Continue with your selected file."
                    } else {
                        "Replacement ready. Send your new contact card and confirm its device code independently. You can also recover an archive here."
                    }.into());
                }
            } else {
                v.navigate(Screen::Home, w, cx);
                v.info = Some("Your identity is ready. Export your contact card and confirm the device code with your contacts.".into());
            }
        });
    }
    pub fn setup_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut body = v_flex().gap_4();
        if matches!(
            self.screen,
            Screen::Create | Screen::Restore | Screen::Upgrade
        ) {
            let create = self.screen == Screen::Create;
            let upgrading = self.screen == Screen::Upgrade;
            body = body.child(heading(
                if create {
                    "Set up Mooseoft"
                } else if upgrading {
                    "Upgrade signed encryption"
                } else {
                    "Restore your identity"
                },
                if create {
                    "Choose the name colleagues will see when you share a file."
                } else if upgrading {
                    "Use your existing words to authorize new signed-file keys. This keeps your fingerprint and this device’s plain age address."
                } else {
                    "Use your paper backup to set up a replacement identity on this computer."
                },
            ));
            let mut form = section().child(field(
                "Your name",
                &self.input("name", "Full name or business name", false, w, cx),
            ));
            if !create {
                form = form.child(secret_field(
                    "24 recovery words, in order",
                    &self.input(
                        "words",
                        "24 English words, optionally prefixed with v1:",
                        true,
                        w,
                        cx,
                    ),
                ));
            }
            if !create && !upgrading {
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
            if upgrading {
                if self.vault {
                    form = form.child(secret_field(
                        "Existing vault passphrase",
                        &self.input("pass", "Passphrase", true, w, cx),
                    ));
                }
            } else {
                form = form
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(ink("Device credentials").w(px(150.)).text_sm())
                            .child(storage),
                    )
                    .child(note(if self.vault {
                        "Choose a passphrase to unlock the device keys on this computer."
                    } else {
                        "Your operating system protects the device keys on this computer."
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
            }
            return body.child(form).child(
                actions()
                    .child(self.nav_button("cancel-enroll", "Cancel", Screen::Home, cx))
                    .child(
                        div().debug_selector(|| "enrollment-next".into()).child(
                            button("setup-next", "Continue")
                                .primary()
                                .on_click(cx.listener(|v, _, w, cx| v.start_enrollment(w, cx))),
                        ),
                    ),
            );
        }
        let Some(enrollment) = &self.enrollment else {
            return body;
        };
        let fingerprint = enrollment.owner.fingerprint();
        if self.screen == Screen::Backup {
            let Some(words) = &enrollment.words else {
                return body;
            };
            let words: Vec<_> = words.words().collect();
            let mut grid = v_flex().gap_1();
            for (r, row) in words.chunks(4).enumerate() {
                grid = grid.child(h_flex().gap_2().children(row.iter().enumerate().map(
                    |(i, word)| {
                        h_flex()
                            .flex_1()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .bg(rgb(CREAM))
                            .rounded_md()
                            .child(note(format!("{:02}", r * 4 + i + 1)))
                            .child(ink(word.to_string()))
                    },
                )));
            }
            let backup = heading(
                "Write down your recovery words",
                "Write the fingerprint with the 24 numbered words. Anyone with these words controls the identity and can open its files. Keep the paper private.",
            );
            let next = button("recorded", "I’ve written them down")
                .primary()
                .on_click(cx.listener(|v, _, _, cx| {
                    v.screen = Screen::Confirm;
                    cx.notify();
                }));
            return body
                .child(backup)
                .child(
                    section()
                        .child(note(format!(
                            "Mooseoft Encrypter · English recovery v{}",
                            core::CURRENT_PAPER_VERSION
                        )))
                        .child(grid)
                        .child(self.fingerprint_value("Public fingerprint", &fingerprint, cx)),
                )
                .child(
                    actions()
                        .child(self.nav_button("cancel-backup", "Cancel setup", Screen::Home, cx))
                        .child(next),
                );
        }
        let upgrading = enrollment.upgrading;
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
            form = form.child(self.fingerprint_value("Recovered fingerprint", &fingerprint, cx));
        }
        let (title, help, action) = if create {
            (
                "Check your paper backup",
                "Enter the two numbered words from the copy you just made.",
                "Create identity",
            )
        } else if upgrading {
            (
                "Confirm your fingerprint",
                "Compare the fingerprint with your paper backup before upgrading this identity.",
                "Confirm and upgrade",
            )
        } else {
            (
                "Compare your fingerprint",
                "Compare every group with the fingerprint on your paper backup before restoring.",
                "Confirm and restore",
            )
        };
        let confirm = div().debug_selector(|| "enroll".into()).child(
            button("enroll", action)
                .primary()
                .on_click(cx.listener(|v, _, w, cx| v.enroll(w, cx))),
        );
        body.child(heading(title, help)).child(form).child(
            actions()
                .child(self.nav_button("cancel-confirm", "Cancel", Screen::Home, cx))
                .when(create, |row| {
                    row.child(button("review-words", "Review recovery words").on_click(
                        cx.listener(|v, _, _, cx| {
                            v.fields.clear();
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

impl Desktop {
    pub(crate) fn identity_card(&self, profile: &Profile, cx: &Context<Self>) -> Div {
        let header = h_flex()
            .gap_3()
            .px_4()
            .py_3()
            .bg(rgb(PINE))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0xc8d7c9))
                            .child("Public identity"),
                    )
                    .child(
                        ink(profile.card.state().name.clone())
                            .text_size(px(23.))
                            .text_color(rgb(0xfff9ec)),
                    ),
            )
            .child(embedded_art("moose.webp").w(px(49.)).h(px(41.)));
        section()
            .p_0()
            .gap_0()
            .overflow_hidden()
            .child(header)
            .child(div().px_4().py_2().child(self.fingerprint_value(
                "Public fingerprint",
                profile.card.fingerprint(),
                cx,
            )))
    }

    pub fn identity_view(&self, cx: &Context<Self>) -> Div {
        let mut body = v_flex().gap_4().child(heading(
            "Identity",
            "Manage the identity you use to sign and open files on this computer.",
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
                .child(note(format!("{} · {}", p.card.state().name, grouped(&old))))
                .child(note("Retire this identity on this computer, then record fresh words. Keep the old profile for opening archives. Tell contacts to retire the old fingerprint and verify your new device code. Anyone who kept the old words and ciphertext can still open that copy."))
                .child(button("confirm-exposure", action).debug_selector(|| "confirm-exposure".into()).primary().on_click(cx.listener(move |v, _, w, cx| {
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
        let mut profiles = section().child(ink("Installed identities"));
        if self.profiles.available.is_empty() && self.profiles.unavailable.is_empty() {
            profiles = profiles.child(note(
                "Set up your first identity or recover one from paper.",
            ));
        }
        for p in &self.profiles.available {
            let id = p.card.fingerprint().to_string();
            let selected = self.active.as_ref() == Some(&id);
            profiles = profiles.child(
                h_flex()
                    .gap_3()
                    .px_2()
                    .py_2()
                    .rounded_md()
                    .when(selected, |r| r.bg(rgb(SAGE)))
                    .child(identicon(&id))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(ink(p.card.state().name.clone()))
                            .child(note(format!(
                                "{} · {}",
                                if p.is_vault() {
                                    "Passphrase vault"
                                } else {
                                    "System secure store"
                                },
                                &id[..12]
                            ))),
                    )
                    .child(
                        button(
                            SharedString::from(format!("use-{id}")),
                            if selected { "In use" } else { "Use identity" },
                        )
                        .disabled(selected)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.active = Some(id.clone());
                            v.expected_paper_identity = None;
                            v.error = None;
                            v.fields.clear();
                            v.refresh();
                            cx.notify();
                        })),
                    ),
            );
        }
        for issue in &self.profiles.unavailable {
            let row = v_flex().gap_1().px_2().py_2();
            profiles = profiles.child(row.child(ink("Profile could not be opened")).child(note(
                format!("{} · {:#}", issue.path.display(), issue.error),
            )));
        }
        body = body.child(
            profiles.child(
                actions()
                    .child(self.nav_button(
                        "restore",
                        "Replace a lost device…",
                        Screen::Restore,
                        cx,
                    ))
                    .child(
                        self.nav_button("new-id", "Set up identity…", Screen::Create, cx)
                            .primary(),
                    ),
            ),
        );
        if let Some(p) = self.profile() {
            let mut panel = v_flex()
                .gap_2()
                .child(self.identity_card(p, cx))
                .child(self.public_value("Device code", p.card.head(), cx))
                .child(
                    button(
                        "id-details",
                        if self.public_details {
                            "Hide public details"
                        } else {
                            "View public keys and device record"
                        },
                    )
                    .ghost()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.public_details = !v.public_details;
                        cx.notify();
                    })),
                );
            if p.card.needs_encryption_upgrade() {
                let name = p.card.state().name.clone();
                let vault = p.is_vault();
                let upgrade = button("upgrade-encryption", "Upgrade signed encryption…")
                    .primary()
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.navigate(Screen::Upgrade, w, cx);
                        v.vault = vault;
                        let input = v.input("name", "Name", false, w, cx);
                        input.update(cx, |input, cx| input.set_value(name.clone(), w, cx));
                    }));
                panel = panel
                    .child(note("Upgrade this identity once to protect new signed files. Have your existing 24 words ready."))
                    .child(div().debug_selector(|| "upgrade-encryption".into()).child(upgrade));
            }
            if self.public_details {
                panel = panel
                    .child(self.public_value("Recovery generation", &p.card.state().generation, cx))
                    .child(self.public_value(
                        "Plain age reading address",
                        &p.card.state().reading,
                        cx,
                    ))
                    .child(self.public_value(
                        "Plain age recovery address",
                        &p.card.state().recovery,
                        cx,
                    ))
                    .child(note(p.path().display().to_string()));
            }
            if self
                .people
                .iter()
                .any(|person| person.id == p.card.fingerprint() && person.retired)
            {
                panel = panel.child(note(
                    "Archive-only identity. These words were reported exposed.",
                ));
            }
            body = body.child(panel.child(self.nav_button(
                "exposed",
                "My recovery words were exposed…",
                Screen::Exposed,
                cx,
            )));
        }
        body.child(
            section()
                .child(ink("Profile folder"))
                .child(note(
                    self.home
                        .as_ref()
                        .map(|h| h.display().to_string())
                        .unwrap_or_else(|| "Choose a folder for local profiles.".into()),
                ))
                .child(
                    button("folder", "Choose profile folder…").on_click(cx.listener(
                        |v, _, w, cx| {
                            v.pick(true, "Use profile folder", w, cx, |v, p, w, cx| {
                                v.home = Some(p);
                                v.active = None;
                                v.expected_paper_identity = None;
                                v.navigate(Screen::Identity, w, cx);
                            })
                        },
                    )),
                ),
        )
    }
}
