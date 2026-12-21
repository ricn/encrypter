use crate::desktop::{Desktop, Screen};
use crate::{desktop::Mode, ui::*};
use anyhow::Result;
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, IconName, h_flex,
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
    pub retired: bool,
    pub branches: Vec<(String, String, bool)>,
}
impl Person {
    pub fn matches(&self, search: &str) -> bool {
        self.name.to_lowercase().contains(search)
            || self.id.starts_with(&compact_identifier(search))
    }
    pub(crate) fn status_badge(&self) -> Div {
        let (icon, ink, tint) = if self.usable {
            (IconName::CircleCheck, GREEN, SAGE)
        } else if self.retired || self.conflict {
            (IconName::TriangleAlert, RED, 0xfbe9e2)
        } else {
            (IconName::Info, 0x794515, 0xffefd7)
        };
        h_flex()
            .flex_none()
            .gap_1()
            .px_2()
            .py_1()
            .rounded_full()
            .bg(rgb(tint))
            .child(symbol(icon, ink).size(px(14.)))
            .child(note(self.status).text_xs().text_color(rgb(ink)))
    }
    pub fn load(profile: &Profile) -> Result<Vec<Self>> {
        let book = profile.contacts()?;
        let mut people = Vec::new();
        let now = core::now()?;
        let managed = profile.company_policy().filter(|_| profile.is_managed());
        for (id, c) in book.entries() {
            if managed.is_some_and(|p| &p.recipient == id) {
                continue;
            }
            let issue = c.sending_issue_at(now);
            let usable = issue.is_none();
            let status = match issue {
                None => "Verified",
                Some(core::ContactIssue::Retired) => "Retired identity",
                Some(core::ContactIssue::Conflict) => "Sending paused",
                Some(core::ContactIssue::Unverified) => "Needs verification",
                Some(core::ContactIssue::ConfirmationExpired) => "Confirm device again",
                Some(core::ContactIssue::UpdateCard(_)) => "Update card",
            };
            people.push(Self {
                name: if managed.is_some_and(|p| p.name == c.alias) {
                    format!("{} · Personal contact", c.alias)
                } else {
                    c.alias.clone()
                },
                id: id.clone(),
                status,
                usable,
                conflict: c.conflicted(),
                selected_head: c.selected_head().map(str::to_owned),
                confirmed_at: c.last_confirmation(),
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
                let bytes = core::read_signed_record(source.open()?)?;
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
                v.info = Some(
                    if v.people
                        .iter()
                        .any(|p| Some(&p.id) == v.selected_person.as_ref() && p.usable)
                    {
                        "Contact verified and ready to share."
                    } else {
                        "Device code confirmed. Check the card status before sharing."
                    }
                    .into(),
                );
            },
        );
    }
}

impl Desktop {
    pub fn people_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let (title, help) = match self.screen {
            Screen::Verify => (
                "Contact details",
                "Review the card and confirm the owner’s current device.",
            ),
            Screen::RetireContact => (
                "Retire credentials",
                "Choose what the contact reported lost or exposed.",
            ),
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
                "Exchange public cards and verify the people you share files with.",
            ),
        };
        let mut body = v_flex().gap_4();
        let Some(profile) = self.profile() else {
            let header = illustrated_header(title, help, art::ADDRESS_BOOK_ART, 0xd7e3ce);
            if self.empty_profile_folder() {
                return body.child(sheet().child(header).child(v_flex().p_5().gap_3()
                    .child(ink("Start your address book").text_xl())
                    .child(note("Create your identity to get a public card of your own and keep track of the people you’ve verified. If you already have recovery words, use them to restore your identity.").max_w(px(480.)))
                    .child(self.enrollment_actions(cx))));
            }
            return body
                .child(sheet().child(header))
                .child(self.require_identity(cx));
        };
        if self.screen != Screen::People {
            let back = button("card-back", "Back to contacts")
                .ghost()
                .icon(IconName::ArrowLeft)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.screen = Screen::People;
                    v.fields.remove("alias");
                    v.fields.remove("card-pass");
                    v.selected_person = None;
                    v.error = None;
                    v.info = None;
                    cx.notify();
                }));
            body = body.child(h_flex().child(back));
        }
        if matches!(self.screen, Screen::ImportCard | Screen::ExportCard) {
            if self.screen == Screen::ImportCard {
                let form = v_flex().p_5().gap_3()
                    .child(note("Choose the public card they sent you. After import, ask them for their device code over a separate, trusted channel."))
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
                            .child(button("import", "Choose card file…").icon(IconName::FolderOpen).primary().on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.pick(false, "Import contact card", w, cx, |v, path, w, cx| {
                                        v.import_card(Some(path), w, cx)
                                    })
                                }),
                            )),
                    );
                return body.child(
                    sheet()
                        .child(illustrated_header(title, help, art::SHARE_ART, 0xd7e3ce))
                        .child(form),
                );
            }
            body = body.child(heading(title, help));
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
                            .icon(art::EXPORT)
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
                return body
                    .child(section().child(ink("This contact is no longer in the address book.")));
            };
            if self.screen == Screen::RetireContact {
                body = body.child(heading(title, help));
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
                    options = options.child(button(key, label).destructive().on_click(
                        cx.listener(move |v, _, w, cx| {
                            let result = v
                                .active_profile()
                                .and_then(|p| p.retire_checked(&id, &head, scope));
                            match result {
                                Ok(()) => {
                                    v.screen = Screen::People;
                                    v.selected_person = None;
                                    v.error = None;
                                    v.refresh();
                                    w.focus(&v.focus, cx);
                                    v.info = Some(
                                        "Reported credentials retired on this computer.".into(),
                                    );
                                    cx.notify();
                                }
                                Err(e) => v.set_error(e, cx),
                            }
                        }),
                    ));
                }
                return body.child(options.child(button("cancel-retire", "Cancel").on_click(
                    cx.listener(|v, _, _, cx| {
                        v.screen = Screen::Verify;
                        v.error = None;
                        cx.notify();
                    }),
                )));
            }
            let conflict = person.conflict;
            let person_header = h_flex()
                .gap_3()
                .px_5()
                .py_2()
                .rounded_t(px(11.))
                .bg(rgb(0xe9eee3))
                .child(identicon(&person.id).size(px(44.)))
                .child(
                    v_flex()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .child(note(title).text_xs())
                        .child(ink(person.name.clone()).text_2xl())
                        .child(h_flex().child(person.status_badge())),
                )
                .child(illustration_image(art::INSPECT_ART, 88.));
            let mut panel = v_flex().px_5().py_2().gap_2();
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
            panel = panel.child(h_flex().child(details.icon(if self.public_details {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })));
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
                panel = panel.child(note(match days {
                    0 => "Device confirmed today.".to_owned(),
                    1 => "Device confirmed yesterday.".to_owned(),
                    _ => format!("Device confirmed {days} days ago."),
                }));
            }
            if person.retired || person.status == "Update card" {
                let message = if person.retired {
                    "Ask for a public card from the owner’s new identity to share with them again."
                } else {
                    "Ask the owner for a fresh public card before sharing another file."
                };
                panel = panel.child(note(message)).child(
                    h_flex().child(
                        button("replacement-card", "Import a fresh card…")
                            .icon(IconName::Plus)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.screen = Screen::ImportCard;
                                v.error = None;
                                v.info = None;
                                cx.notify();
                            })),
                    ),
                );
                if person.retired {
                    return body.child(sheet().child(person_header).child(panel));
                }
            }
            let heads: Vec<_> = person
                .branches
                .iter()
                .filter(|(_, _, retired)| !retired)
                .map(|(_, head, _)| head.clone())
                .collect();
            let can_retire = person.selected_head.is_some();
            let verify_label = if person.usable {
                "Reconfirm device"
            } else {
                "Verify contact"
            };
            let input = self.live_input("device-code", "Current device code from the owner", w, cx);
            let entered = input.read(cx).value();
            let code = core::parse_fingerprint(&entered).ok();
            let exact_match = code.as_ref().is_some_and(|code| heads.contains(code));
            let mut verification = section().rounded_xl().p_5().gap_3()
                .child(ink("Confirm the device code").text_lg())
                .child(note("Ask for the device code in the owner’s Identities view, in person or on a call you trust. Confirm it every 30 days and after a device change."))
                .child(field("Owner’s device code", &input));
            if let Some(code) = code {
                verification = verification.child(
                    h_flex()
                        .gap_2()
                        .id(if exact_match {
                            "fingerprints-match"
                        } else {
                            "fingerprints-differ"
                        })
                        .test_support()
                        .child(identicon(&code))
                        .child(
                            note(if exact_match {
                                "Device code matches."
                            } else {
                                "Device code differs. Ask for the current card."
                            })
                            .text_color(rgb(if exact_match {
                                GREEN
                            } else {
                                RED
                            })),
                        ),
                );
            } else if !entered.trim().is_empty() {
                let digits = compact_identifier(&entered);
                let feedback = if digits.len() < 64 && digits.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    note(format!("{} of 64 digits entered", digits.len()))
                } else {
                    note("The code must contain 64 hexadecimal digits (0–9 and A–F).")
                        .text_color(rgb(RED))
                };
                verification = verification.child(feedback.text_xs());
            }
            verification = verification.child(
                h_flex().child(
                    div().child(
                        button("verify", verify_label)
                            .primary()
                            .icon(IconName::Check)
                            .disabled(!exact_match)
                            .on_click(cx.listener(|v, _, w, cx| v.verify(w, cx))),
                    ),
                ),
            );
            return body
                .child(sheet().child(person_header).child(panel))
                .child(verification)
                .when(can_retire, |body| {
                    body.child(
                        h_flex().child(
                            button("retire-contact", "Report a lost device or exposed words…")
                                .ghost()
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.screen = Screen::RetireContact;
                                    cx.notify();
                                })),
                        ),
                    )
                });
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
        if self.management.managed {
            body = body.child(self.managed_contact(cx));
        }
        body.child(self.contact_directory(w, cx))
    }

    fn contact_directory(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let card_action = |id, label, icon, to| {
            button(id, label)
                .h(px(36.))
                .icon(icon)
                .when(to == Screen::ImportCard, |b| b.primary())
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.screen = to;
                    v.error = None;
                    v.info = None;
                    cx.notify();
                }))
        };
        let add = card_action(
            "add-card",
            "Add from card…",
            art::IMPORT,
            Screen::ImportCard,
        );
        let export = card_action(
            "my-card",
            "Export my card…",
            art::EXPORT,
            Screen::ExportCard,
        );
        if self.people.is_empty() {
            return sheet().child(illustrated_header("Contacts", "Exchange public cards with the people you share files with.", art::ADDRESS_BOOK_ART, 0xd7e3ce)).child(
                v_flex().p_5().gap_3()
                    .child(ink("Add your first contact").text_xl())
                    .child(note("Ask a colleague for their public contact card. Once you import it and verify their device code, you can share encrypted files with them.").max_w(px(465.)))
                    .child(h_flex().child(add))
            ).child(h_flex().p_4().gap_3().flex_wrap().border_t_1().border_color(rgb(LINE))
                .child(v_flex().min_w(px(200.)).flex_1().gap_1()
                    .child(ink("Share your own card"))
                    .child(note("Give colleagues your public card so they can send files to you.")))
                .child(export));
        }

        let search_box = self.contact_search("contact-search", w, cx);
        let search = self.value("contact-search", cx).trim().to_lowercase();
        let count = self.people.len();
        let ready = self.people.iter().filter(|p| p.usable).count();
        let summary = format!(
            "{count} {} · {ready} ready to share",
            if count == 1 { "contact" } else { "contacts" }
        );
        let mut list = sheet()
            .child(illustrated_header(
                "Contacts",
                summary,
                art::ADDRESS_BOOK_ART,
                0xd7e3ce,
            ))
            .child(
                h_flex()
                    .p_3()
                    .gap_2()
                    .flex_wrap()
                    .child(div().min_w(px(180.)).flex_1().child(search_box))
                    .child(h_flex().gap_2().flex_wrap().child(add).child(export)),
            );
        let matches: Vec<_> = self.people.iter().filter(|p| p.matches(&search)).collect();
        if matches.is_empty() {
            list = list.child(
                v_flex()
                    .items_center()
                    .p_5()
                    .gap_2()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(symbol(IconName::Search, MUTED))
                    .id("contacts-no-results")
                    .test_support()
                    .child(ink("No matching contacts"))
                    .child(note("Try another name or the start of a fingerprint.")),
            );
        }
        for (ready, label) in [(false, "Needs attention"), (true, "Ready to share")] {
            let mut group = matches
                .iter()
                .copied()
                .filter(|p| p.usable == ready)
                .peekable();
            if group.peek().is_none() {
                continue;
            }
            list = list.child(
                div()
                    .px_4()
                    .py_1p5()
                    .border_y_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(CANVAS))
                    .child(ink(label).text_xs().text_color(rgb(MUTED))),
            );
            for person in group {
                let id = person.id.clone();
                let short = format!("{} … {}", &id[..4], &id[id.len() - 4..]);
                let row = h_flex()
                    .id(SharedString::from(format!("person-{id}")))
                    .focusable()
                    .tab_index(0)
                    .cursor_pointer()
                    .gap_3()
                    .mx_2()
                    .px_2()
                    .py_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(transparent_black())
                    .hover(|r| r.bg(rgb(0xf1f5ef)))
                    .focus(|r| r.border_color(rgb(0x1b64b0)))
                    .child(identicon(&id).flex_none().size(px(39.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(ink(person.name.clone()).truncate())
                            .child(note(short).text_xs()),
                    )
                    .child(person.status_badge())
                    .child(symbol(IconName::ChevronRight, MUTED).size(px(16.)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.show_contact(id.clone());
                        v.error = None;
                        v.info = None;
                        cx.notify();
                    }));
                list = list.child(row);
            }
        }
        list
    }
}
