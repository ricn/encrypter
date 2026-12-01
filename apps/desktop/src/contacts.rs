use crate::desktop::{Desktop, Screen};
use crate::{desktop::Mode, ui::*};
use anyhow::{Result, ensure};
use gpui::{prelude::*, *};
use gpui_component::{IconName, button::ButtonVariants, h_flex, v_flex};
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
    pub fn contact_search(
        &mut self,
        key: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use gpui_component::input::InputEvent;
        let new = !self.fields.contains_key(key);
        let state = self.input(key, "Search by name or fingerprint", false, w, cx);
        if new {
            cx.subscribe(&state, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        crate::ui::field("Find a contact", &state)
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
                v.selected_person = Some(id);
                v.public_details = false;
                v.screen = Screen::Verify;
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
        let pass = self.pass(cx);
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
                    v.fields.remove("pass");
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
        let mut body = v_flex().gap_4().child(heading(
            "Contacts",
            "Exchange public cards, then verify the people you share with.",
        ));
        if self.profile().is_none() {
            return body.child(self.require_identity(cx));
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
            let independently_obtained = self.input(
                "fingerprint",
                "Full fingerprint from the owner",
                false,
                w,
                cx,
            );
            panel = panel
                .child(ink("Verify with the owner"))
                .child(note("Call a number you already trust or meet in person. Enter the full fingerprint they give you."))
                .child(field("Independently confirmed fingerprint", &independently_obtained));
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
                        button("verify", "Verify contact")
                            .primary()
                            .on_click(cx.listener(|v, _, w, cx| v.verify(w, cx))),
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
        let mut list = section().child(ink(format!("Your contacts ({})", self.people.len())));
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
            list = list.child(
                h_flex()
                    .gap_2()
                    .py_1()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(symbol(IconName::User, MUTED))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(ink(person.name.clone()))
                            .child(note(person.status)),
                    )
                    .child(
                        button(SharedString::from(format!("person-{id}")), "View contact")
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.selected_person = Some(id.clone());
                                v.public_details = false;
                                for k in ["fingerprint", "generation", "head"] {
                                    v.fields.remove(k);
                                }
                                v.screen = Screen::Verify;
                                v.error = None;
                                v.info = None;
                                cx.notify();
                            })),
                    ),
            );
        }
        let import = section()
            .child(ink("Add or update a contact"))
            .child(field(
                "Local name (optional)",
                &self.input("alias", "Use the name on the card", false, w, cx),
            ))
            .child(
                actions()
                    .when(self.has_piped_input(), |row| {
                        row.child(
                            button("import-pipe", "Read card from standard input")
                                .on_click(cx.listener(|v, _, w, cx| v.import_card(None, w, cx))),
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
        let export = section()
            .child(ink("Your public card"))
            .child(note(
                "Give this card to colleagues who need to prepare files for you.",
            ))
            .children(self.vault_input(w, cx))
            .child(
                actions().child(
                    button("export", "Export my card…")
                        .on_click(cx.listener(|v, _, w, cx| v.export_card(w, cx))),
                ),
            );
        body.child(list).child(import).child(export)
    }
}
