use crate::desktop::{Desktop, Screen};
use crate::{desktop::Mode, ui::*};
use anyhow::Result;
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, IconName,
    button::ButtonVariants,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use mooseoft_app::{self as core, Profile};
use std::io::Write;

fn compact_identifier(value: &str) -> String {
    value
        .split_ascii_whitespace()
        .collect::<String>()
        .to_ascii_lowercase()
}

pub struct Person {
    pub name: String,
    pub id: String,
    pub status: &'static str,
    pub usable: bool,
    pub conflict: bool,
    pub selected_head: Option<String>,
    pub confirmed_at: Option<u64>,
    pub recovery_renewal: Option<String>,
    pub retired: bool,
    pub branches: Vec<(String, String, bool)>,
}
impl Person {
    pub fn matches(&self, search: &str) -> bool {
        self.name.to_lowercase().contains(search)
            || self.id.starts_with(&compact_identifier(search))
    }
    pub fn load(profile: &Profile) -> Result<Vec<Self>> {
        let book = profile.contacts()?;
        let mut people = Vec::new();
        for (id, c) in book.entries() {
            let status = if c.retired() {
                "Retired identity"
            } else if c.conflicted() {
                "Sending paused"
            } else if !c.pinned() {
                "Needs verification"
            } else if !c.device_confirmed(core::now()?) {
                "Confirm device again"
            } else if c.for_encryption().is_ok() {
                "Verified"
            } else {
                "Update card"
            };
            people.push(Self {
                name: c.alias.clone(),
                id: id.clone(),
                status,
                usable: status == "Verified",
                conflict: c.conflicted(),
                selected_head: c.selected_head().map(str::to_owned),
                confirmed_at: c.last_confirmation(),
                recovery_renewal: profile
                    .company_policy()
                    .filter(|p| p.recipient == *id && status == "Verified")
                    .map(|_| c.renew_before())
                    .transpose()?,
                retired: c.retired(),
                branches: c
                    .branches()?
                    .into_iter()
                    .map(|b| {
                        (
                            b.state().generation.clone(),
                            b.head().to_owned(),
                            c.device_retired(b.head()),
                        )
                    })
                    .collect(),
            });
        }
        people.sort_by_key(|p| p.name.to_lowercase());
        Ok(people)
    }
}

impl Desktop {
    fn live_input(
        &mut self,
        key: &'static str,
        hint: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let new = !self.fields.contains_key(key);
        let state = self.input(key, hint, false, w, cx);
        if new {
            cx.subscribe(&state, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        state
    }

    pub fn contact_search(
        &mut self,
        key: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = self.live_input(key, "Search by name or fingerprint", w, cx);
        div().child(
            Input::new(&state)
                .prefix(symbol(IconName::Search, MUTED))
                .cleanable(true),
        )
    }
    fn show_contact(&mut self, id: String) {
        for key in ["device-code", "generation", "head"] {
            self.fields.remove(key);
        }
        self.selected_person = Some(id);
        self.public_details = false;
        self.screen = Screen::Verify;
    }

    pub fn import_card(
        &mut self,
        path: Option<std::path::PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let alias = self.value("alias", cx);
        let inputs = self.active_profile().and_then(|profile| {
            Ok((
                profile,
                self.read_source(
                    path.as_deref()
                        .map(crate::files::open_regular)
                        .transpose()?,
                    false,
                    w,
                    cx,
                )?,
            ))
        });
        let (profile, source) = match inputs {
            Ok(inputs) => inputs,
            Err(error) => {
                self.set_error(error, cx);
                return;
            }
        };
        self.job(
            "Checking the contact card…",
            w,
            cx,
            move || {
                let bytes = core::bounded_read(source.open()?, 65536)?;
                let card =
                    profile.import(&bytes, (!alias.trim().is_empty()).then_some(alias.trim()))?;
                let retired = profile
                    .contacts()?
                    .by_root(card.fingerprint())
                    .is_some_and(|c| c.retired() || c.device_retired(card.head()));
                Ok((card.fingerprint().to_string(), retired))
            },
            |v, (id, retired), _, _| {
                v.refresh();
                v.fields.remove("alias");
                v.show_contact(id);
                v.info = Some(
                    if retired {
                        "This card belongs to a retired identity or device."
                    } else {
                        "Contact card imported."
                    }
                    .into(),
                );
            },
        );
    }
    pub fn export_card(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let profile = match self.active_profile() {
            Ok(p) => p,
            Err(e) => {
                self.set_error(e, cx);
                return;
            }
        };
        let pass = self
            .fields
            .get("card-pass")
            .map(|s| core::SecretString::from(s.read(cx).value().to_string()));
        self.save_as("my-card.contact", w, cx, move |v, path, w, cx| {
            v.job(
                "Saving your public card…",
                w,
                cx,
                move || {
                    let bytes = profile.introduction(&profile.unlock(pass)?)?;
                    core::publish(&path, |f| Ok(f.write_all(&bytes)?))?;
                    Ok(path)
                },
                |v, path, _, _| {
                    v.fields.remove("card-pass");
                    v.screen = Screen::People;
                    v.info = Some(format!("Public contact card saved to {}", path.display()));
                },
            );
        });
    }
    pub fn verify(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let begin = || -> Result<_> {
            let p = self.active_profile()?;
            let person = self
                .people
                .iter()
                .find(|p| Some(&p.id) == self.selected_person.as_ref())
                .ok_or_else(|| anyhow::anyhow!("Select a contact."))?;
            Ok((p, person.id.clone(), self.value("device-code", cx)))
        };
        let (p, id, code) = match begin() {
            Ok(v) => v,
            Err(e) => {
                self.set_error(e, cx);
                return;
            }
        };
        self.job(
            "Verifying this contact…",
            w,
            cx,
            move || p.confirm_device(&id, &code),
            |v, _, _, _| {
                v.refresh();
                v.fields.remove("device-code");
                v.fields.remove("generation");
                v.fields.remove("head");
                v.screen = Screen::People;
                v.info = Some("Contact verified.".into());
            },
        );
    }
}

impl Desktop {
    pub fn people_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let (title, help) = match self.screen {
            Screen::Verify => ("Contact details", "Confirm the public card with its owner."),
            Screen::ImportCard => (
                "Import a contact card",
                "Add a colleague or update their existing card.",
            ),
            Screen::ExportCard => (
                "Your public card",
                "Give this card to colleagues who need to prepare files for you.",
            ),
            _ => (
                "Contacts",
                "Manage the people you exchange protected files with.",
            ),
        };
        let mut body = v_flex().gap_4().child(heading(title, help));
        let Some(profile) = self.profile() else {
            return body.child(self.require_identity(cx));
        };
        if matches!(self.screen, Screen::ImportCard | Screen::ExportCard) {
            let back = button("card-back", "Back to contacts")
                .ghost()
                .icon(IconName::ArrowLeft)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.screen = Screen::People;
                    v.fields.remove("alias");
                    v.fields.remove("card-pass");
                    v.error = None;
                    cx.notify();
                }));
            body = body.child(h_flex().child(back));
            if self.screen == Screen::ImportCard {
                let form = section()
                    .child(field(
                        "Local name (optional)",
                        &self.input("alias", "Use the name on the card", false, w, cx),
                    ))
                    .child(
                        actions()
                            .when(self.has_piped_input(), |row| {
                                row.child(
                                    button("import-pipe", "Read card from standard input")
                                        .on_click(
                                            cx.listener(|v, _, w, cx| v.import_card(None, w, cx)),
                                        ),
                                )
                            })
                            .child(button("import", "Import contact card…").primary().on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.pick(false, "Import contact card", w, cx, |v, path, w, cx| {
                                        v.import_card(Some(path), w, cx)
                                    })
                                }),
                            )),
                    );
                return body.child(form);
            }
            let form = v_flex()
                .gap_4()
                .child(self.identity_card(profile, cx))
                .when(profile.is_vault(), |f| {
                    f.child(secret_field(
                        "Vault passphrase",
                        &self.input("card-pass", "Unlock this identity", true, w, cx),
                    ))
                })
                .child(
                    actions().child(
                        button("export", "Export my card…")
                            .primary()
                            .on_click(cx.listener(|v, _, w, cx| v.export_card(w, cx))),
                    ),
                );
            return body.child(form);
        }
        if matches!(self.screen, Screen::Verify | Screen::RetireContact) {
            let Some(person) = self
                .people
                .iter()
                .find(|p| Some(&p.id) == self.selected_person.as_ref())
            else {
                return body;
            };
            if self.screen == Screen::RetireContact {
                let Some(head) = person.selected_head.clone() else {
                    return body;
                };
                let id = person.id.clone();
                let mut options = section()
                    .child(ink(person.name.clone()))
                    .child(self.fingerprint_value("Contact fingerprint", &id, cx))
                    .child(self.public_value("Selected device code", &head, cx))
                    .child(note("A lost device can be replaced under the same paper identity. If the words were exposed, retire the entire fingerprint and ask for a new identity. Retirement on this computer is permanent."));
                for (key, label, scope) in [
                    ("lost", "Retire lost device", core::Retirement::LostDevice),
                    (
                        "compromised",
                        "Retire exposed identity",
                        core::Retirement::ExposedIdentity,
                    ),
                ] {
                    let id = id.clone();
                    let head = head.clone();
                    options = options.child(button(key, label).on_click(cx.listener(
                        move |v, _, w, cx| {
                            let result = v
                                .active_profile()
                                .and_then(|p| p.retire_checked(&id, &head, scope));
                            match result {
                                Ok(()) => {
                                    v.navigate(Screen::People, w, cx);
                                    v.info = Some(
                                        "Reported credentials retired on this computer.".into(),
                                    );
                                }
                                Err(e) => v.set_error(e, cx),
                            }
                        },
                    )));
                }
                return body.child(options.child(self.nav_button(
                    "cancel-retire",
                    "Cancel",
                    Screen::People,
                    cx,
                )));
            }
            let conflict = person.conflict;
            let mut panel = section()
                .child(ink(person.name.clone()).text_lg())
                .child(note(person.status));
            let details = button(
                "contact-details",
                if self.public_details {
                    "Hide card details"
                } else {
                    "View card details"
                },
            )
            .ghost()
            .on_click(cx.listener(|v, _, _, cx| {
                v.public_details = !v.public_details;
                cx.notify();
            }));
            panel = panel.child(details);
            if self.public_details {
                panel = panel
                    .child(ink("Fingerprint on the imported card"))
                    .child(note(grouped(&person.id)));
            }
            for (g, h, retired) in person
                .branches
                .iter()
                .filter(|_| self.public_details || conflict)
            {
                panel = panel.child(note(format!(
                    "Recovery generation · {}\nDevice code · {}{}",
                    grouped(g),
                    grouped(h),
                    if *retired { " (retired)" } else { "" }
                )));
            }
            if let Some(at) = person.confirmed_at {
                let days = core::now().unwrap_or(at).saturating_sub(at) / 86400;
                panel = panel.child(note(format!(
                    "Last independently confirmed {days} days ago."
                )));
            }
            if person.retired {
                return body.child(panel.child(note(
                    "Import a card from the owner's fresh identity to share again.",
                )));
            }
            let heads: Vec<_> = person
                .branches
                .iter()
                .filter(|(_, _, retired)| !retired)
                .map(|(_, head, _)| head.clone())
                .collect();
            let input = self.live_input("device-code", "Current device code from the owner", w, cx);
            let entered = input.read(cx).value();
            let code = core::parse_fingerprint(&entered).ok();
            let exact_match = code.as_ref().is_some_and(|code| heads.contains(code));
            panel = panel.child(note("Ask the owner for the device code shown in Identity, in person or over an independent channel. Confirm it every 30 days and after a replacement."))
                .child(field("Device code from the owner", &input));
            if let Some(code) = code {
                panel = panel.child(
                    h_flex()
                        .gap_2()
                        .debug_selector(move || {
                            if exact_match {
                                "fingerprints-match".into()
                            } else {
                                "fingerprints-differ".into()
                            }
                        })
                        .child(identicon(&code))
                        .child(note(if exact_match {
                            "Device code matches."
                        } else {
                            "Device code differs. Ask for the current card."
                        })),
                );
            }
            panel = panel.child(
                button("retire-contact", "Report a lost device or exposed words…")
                    .debug_selector(|| "retire-contact".into())
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.screen = Screen::RetireContact;
                        cx.notify();
                    })),
            );
            return body.child(panel).child(
                actions()
                    .child(
                        button("people-back", "Back to contacts").on_click(cx.listener(
                            |v, _, _, cx| {
                                v.screen = Screen::People;
                                v.error = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div().debug_selector(|| "verify-contact".into()).child(
                            button("verify", "Verify contact")
                                .primary()
                                .disabled(!exact_match)
                                .on_click(cx.listener(|v, _, w, cx| v.verify(w, cx))),
                        ),
                    ),
            );
        }
        if self.return_to.is_some() {
            body = body.child(
                button("back-draft", "Return to sharing draft")
                    .icon(IconName::ArrowLeft)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.screen = Screen::File(Mode::Share);
                        v.return_to = None;
                        v.error = None;
                        v.info = None;
                        cx.notify();
                    })),
            );
        }
        let mut tools = h_flex().gap_2().flex_wrap();
        for (id, label, icon, to) in [
            (
                "add-card",
                "Import card…",
                IconName::Plus,
                Screen::ImportCard,
            ),
            (
                "my-card",
                "My public card…",
                IconName::CircleUser,
                Screen::ExportCard,
            ),
        ] {
            tools = tools.child(
                button(id, label)
                    .icon(icon)
                    .when(to == Screen::ImportCard, |b| b.primary())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.screen = to;
                        v.error = None;
                        v.info = None;
                        cx.notify();
                    })),
            );
        }
        body = body.child(tools);
        let mut list = section()
            .gap_1()
            .child(ink(format!("Your contacts ({})", self.people.len())));
        if self.people.is_empty() {
            list = list.child(note(
                "No contacts yet. Import a colleague’s card to get started.",
            ));
        }
        if self.people.len() > 1 {
            list = list.child(self.contact_search("contact-search", w, cx));
        }
        let search = self.value("contact-search", cx).trim().to_lowercase();
        if !self.people.is_empty() && !self.people.iter().any(|p| p.matches(&search)) {
            list = list.child(note("No contacts match your search."));
        }
        for person in self.people.iter().filter(|p| p.matches(&search)) {
            let id = person.id.clone();
            let row =
                gpui_component::button::Button::new(SharedString::from(format!("person-{id}")))
                    .ghost()
                    .w_full()
                    .h(px(50.))
                    .px_2()
                    .justify_start()
                    .tooltip(format!("View {}", person.name))
                    .child(identicon(&person.id))
                    .child(
                        v_flex()
                            .min_w_0()
                            .items_start()
                            .child(ink(person.name.clone()).text_sm())
                            .child(
                                note(person.status)
                                    .text_xs()
                                    .text_color(rgb(if person.usable { GREEN } else { ORANGE })),
                            ),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.show_contact(id.clone());
                        v.error = None;
                        v.info = None;
                        cx.notify();
                    }));
            list = list.child(
                div()
                    .relative()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(row)
                    .child(
                        div()
                            .absolute()
                            .right_2()
                            .top(px(16.))
                            .child(symbol(IconName::ChevronRight, MUTED)),
                    ),
            );
        }
        body.child(list)
    }
}
