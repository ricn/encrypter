use crate::desktop::{Desktop, Screen};
use crate::{desktop::Mode, ui::*};
use anyhow::{Result, ensure};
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
    pub branches: Vec<(String, String)>,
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
            let status = if c.conflicted() {
                "Sending paused"
            } else if !c.pinned() {
                "Needs verification"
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
                branches: c
                    .branches()?
                    .into_iter()
                    .map(|b| (b.state().generation.clone(), b.head().to_owned()))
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
        for key in ["fingerprint", "generation", "head"] {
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
        let inputs = self
            .active_profile()
            .and_then(|profile| Ok((profile, self.read_source(path, false, w, cx)?)));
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
                Ok(card.fingerprint().to_string())
            },
            |v, id, _, _| {
                v.refresh();
                v.fields.remove("alias");
                v.show_contact(id);
                v.info = Some("Contact card imported.".into());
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
            let fingerprint = core::parse_fingerprint(&self.value("fingerprint", cx))?;
            let generation = compact_identifier(&self.value("generation", cx));
            let head = compact_identifier(&self.value("head", cx));
            let check_branch = person.conflict || !generation.is_empty() || !head.is_empty();
            ensure!(
                !check_branch || (!generation.is_empty() && !head.is_empty()),
                "Ask for the full recovery generation and device record."
            );
            Ok((
                p,
                person.id.clone(),
                fingerprint,
                check_branch.then_some((generation, head)),
            ))
        };
        let (p, id, fp, branch) = match begin() {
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
            move || {
                p.verify_contact(
                    &id,
                    &fp,
                    branch.as_ref().map(|(g, h)| (g.as_str(), h.as_str())),
                )
            },
            |v, _, _, _| {
                v.refresh();
                v.fields.remove("fingerprint");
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
                    f.child(field(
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
        if self.screen == Screen::Verify {
            let Some(person) = self
                .people
                .iter()
                .find(|p| Some(&p.id) == self.selected_person.as_ref())
            else {
                return body;
            };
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
            for (g, h) in person
                .branches
                .iter()
                .filter(|_| self.public_details || conflict)
            {
                panel = panel.child(note(format!(
                    "Recovery generation · {}\nDevice record · {}",
                    grouped(g),
                    grouped(h)
                )));
            }
            let card_fingerprint = person.id.clone();
            let input = self.live_input("fingerprint", "Full fingerprint from the owner", w, cx);
            let entered = input.read(cx).value();
            let owner_fingerprint = core::parse_fingerprint(&entered).ok();
            let exact_match = owner_fingerprint.as_deref() == Some(&card_fingerprint);
            let sample = |label: &'static str, fingerprint: &str| {
                h_flex()
                    .gap_2()
                    .child(identicon(fingerprint).size(px(54.)))
                    .child(ink(label).text_sm())
            };
            let comparison = h_flex()
                .gap_5()
                .flex_wrap()
                .child(sample("On the card", &card_fingerprint))
                .when_some(owner_fingerprint.as_deref(), |row, fp| {
                    row.child(sample("From the owner", fp))
                });
            panel = panel
                .child(ink("Verify with the owner"))
                .child(note("Get the full 64-digit fingerprint in person or by calling a number you already trust."))
                .child(field("Fingerprint from the owner", &input))
                .child(comparison);
            if owner_fingerprint.is_some() {
                let (message, icon, color) = if exact_match {
                    ("The full fingerprints match.", IconName::Check, INK)
                } else {
                    (
                        "The fingerprints differ. Check the card and the value with its owner.",
                        IconName::TriangleAlert,
                        RED,
                    )
                };
                panel = panel.child(
                    h_flex()
                        .debug_selector(move || {
                            if exact_match {
                                "fingerprints-match".into()
                            } else {
                                "fingerprints-differ".into()
                            }
                        })
                        .gap_2()
                        .child(symbol(icon, color))
                        .child(note(message).text_color(rgb(color))),
                );
            } else if !entered.trim().is_empty() {
                panel = panel.child(note(
                    "Enter all 64 hexadecimal digits (0–9, a–f) to compare.",
                ));
            }
            if conflict {
                panel = panel.child(note("These device records share one identity fingerprint. Confirm the current recovery generation and device record with the owner."));
            }
            if conflict || self.public_details {
                panel = panel
                    .child(field(
                        "Confirmed recovery generation",
                        &self.input(
                            "generation",
                            "From the owner’s current identity",
                            false,
                            w,
                            cx,
                        ),
                    ))
                    .child(field(
                        "Confirmed device record",
                        &self.input("head", "Full membership head", false, w, cx),
                    ));
            }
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
