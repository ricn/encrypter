use crate::{
    desktop::{Desktop, KeySource, Mode, Screen},
    ui::*,
};
use anyhow::{Result, ensure};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants, checkbox::Checkbox, h_flex, v_flex};
use mooseoft_app::{self as core, Profile, Recovery, SecretString};
use rand::{rngs::OsRng, seq::index};
use zeroize::Zeroizing;

pub struct Enrollment {
    name: String,
    pass: Option<SecretString>,
    owner: Recovery,
    words: Option<bip39::Mnemonic>,
    positions: [usize; 2],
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
            Some(field("Vault passphrase", &input))
        } else {
            None
        }
    }
    fn start_enrollment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = self.value("name", cx).trim().to_owned();
        let create = self.screen == Screen::Create;
        let expected = self.expected_paper_identity.clone();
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
                let phrase = if create { core::new_phrase()? } else { core::parse_phrase(&words)? };
                let owner = Recovery::derive(&phrase)?;
                if !create && let Some(id) = expected {
                    ensure!(id == owner.fingerprint(), "These recovery words belong to a different identity. Check the paper backup.");
                }
                let positions = index::sample(&mut OsRng, 24, 2).into_vec();
                Ok(Enrollment {
                    name,
                    pass,
                    owner,
                    words: create.then_some(phrase),
                    positions: [positions[0], positions[1]],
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
        let save = move || {
            let profile = Profile::create(
                &home,
                &enrollment.name,
                &enrollment.owner,
                enrollment.pass.clone(),
            );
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
                        "Identity restored. Recover a protected copy for this device, or finish without a file."
                    }.into());
                }
            } else {
                v.navigate(Screen::Home, w, cx);
                v.info = Some("Your identity is ready.".into());
            }
        });
    }
    pub fn setup_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut body = v_flex().gap_4();
        if matches!(self.screen, Screen::Create | Screen::Restore) {
            let create = self.screen == Screen::Create;
            body = body.child(heading(
                if create {
                    "Set up Mooseoft"
                } else {
                    "Restore your identity"
                },
                if create {
                    "Choose the name colleagues will see when you share a file."
                } else {
                    "Use your paper backup to set up a replacement identity on this computer."
                },
            ));
            let mut form = section().child(field(
                "Your name",
                &self.input("name", "Full name or business name", false, w, cx),
            ));
            if !create {
                form = form.child(field(
                    "24 recovery words, in order",
                    &self.input(
                        "words",
                        "Separate each English word with a space",
                        true,
                        w,
                        cx,
                    ),
                ));
            }
            let vault = Checkbox::new("vault")
                .label("Use a passphrase vault on this computer")
                .checked(self.vault)
                .on_click(cx.listener(|v, checked, _, cx| {
                    v.vault = *checked;
                    v.fields.remove("pass");
                    v.fields.remove("repeat");
                    cx.notify();
                }));
            form = form.child(vault).child(note(
                "By default, Mooseoft protects daily credentials with your system’s secure store.",
            ));
            if self.vault {
                form = form
                    .child(field(
                        "New vault passphrase",
                        &self.input("pass", "Passphrase", true, w, cx),
                    ))
                    .child(field(
                        "Confirm passphrase",
                        &self.input("repeat", "Enter it again", true, w, cx),
                    ));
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
        let fp = grouped(&enrollment.owner.fingerprint());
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
                "Anyone with these words controls this identity and can open its recoverable files. Keep the paper private.",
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
                        .child(grid)
                        .child(ink("Public fingerprint"))
                        .child(note(fp)),
                )
                .child(
                    actions()
                        .child(self.nav_button("cancel-backup", "Cancel setup", Screen::Home, cx))
                        .child(next),
                );
        }
        let positions = enrollment.positions;
        let create = enrollment.words.is_some();
        let mut form = section();
        if create {
            for (key, position) in ["word1", "word2"].into_iter().zip(positions) {
                form = form.child(field(
                    format!("Word {}", position + 1),
                    &self.input(key, "From your paper backup", true, w, cx),
                ));
            }
        } else {
            form = form.child(ink("Recovered fingerprint")).child(note(fp));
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
                "Compare every group with the public fingerprint on your paper before enrolling this computer.",
                "Fingerprints match · Restore",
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
    pub fn identity_view(&self, cx: &Context<Self>) -> Div {
        let mut body = v_flex().gap_4().child(heading(
            "Identity",
            "Manage the identity you use to sign and open files on this computer.",
        ));
        let mut profiles = section().child(ink("Installed identities"));
        if self.profiles.is_empty() {
            profiles = profiles.child(note(
                "Set up your first identity or recover one from paper.",
            ));
        }
        for p in &self.profiles {
            let id = p.card.fingerprint().to_string();
            let selected = self.active.as_ref() == Some(&id);
            profiles = profiles.child(
                h_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .child(ink(p.card.state().name.clone()))
                            .child(note(grouped(&id))),
                    )
                    .child(
                        button(
                            SharedString::from(format!("use-{id}")),
                            if selected { "Selected" } else { "Use identity" },
                        )
                        .disabled(selected)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.active = Some(id.clone());
                            v.expected_paper_identity = None;
                            v.fields.clear();
                            v.refresh();
                            cx.notify();
                        })),
                    ),
            );
        }
        body = body.child(
            profiles.child(
                actions()
                    .child(self.nav_button("restore", "Recover identity…", Screen::Restore, cx))
                    .child(
                        self.nav_button("new-id", "Set up identity…", Screen::Create, cx)
                            .primary(),
                    ),
            ),
        );
        if let Some(p) = self.profile() {
            let mut panel = section()
                .child(ink("Active identity"))
                .child(note(format!(
                    "{} · {}",
                    p.card.state().name,
                    if p.is_vault() {
                        "Passphrase vault"
                    } else {
                        "System secure store"
                    }
                )))
                .child(self.public_value("Fingerprint", p.card.fingerprint(), cx))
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
            if self.public_details {
                panel = panel
                    .child(self.public_value("Recovery generation", &p.card.state().generation, cx))
                    .child(self.public_value("Device record", p.card.head(), cx))
                    .child(self.public_value("Reading key", &p.card.state().reading, cx))
                    .child(self.public_value("Recovery key", &p.card.state().recovery, cx))
                    .child(note(p.path().display().to_string()));
            }
            body = body.child(panel);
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
