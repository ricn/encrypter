use crate::{
    desktop::{Desktop, KeySource, Mode, Screen},
    ui::*,
};
use anyhow::Result;
use gpui::{prelude::*, *};
use gpui_component::{
    IconName, h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use mooseoft_app::{self as core, ContactReadiness, Profile, Renewal};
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
    pub status: core::ContactStatus,
    pub usable: bool,
    pub conflict: bool,
    pub previously_confirmed: bool,
    pub selected_head: Option<String>,
    pub retired: bool,
    pub branches: Vec<(String, String, bool)>,
}
impl Person {
    pub fn matches(&self, search: &str) -> bool {
        self.name.to_lowercase().contains(search)
            || self.id.starts_with(&compact_identifier(search))
    }
    fn short_id(&self) -> String {
        format!("{}…{}", &self.id[..4], &self.id[self.id.len() - 4..])
    }

    pub(crate) fn label(&self) -> String {
        format!("{} · {}", self.name, self.short_id())
    }

    pub(crate) fn guidance(&self) -> String {
        use ContactReadiness::*;
        match &self.status.readiness {
            Ready { first, before } => {
                let what = match first {
                    Renewal::Card => "Card expires first",
                    Renewal::Confirmation => "Device confirmation expires first",
                    Renewal::Both => "Card and device confirmation expire together",
                };
                format!("{what} · {before}")
            }
            Renew(Renewal::Card) => "Ask the owner to export a fresh contact card.".into(),
            Renew(Renewal::Both) => "Request a fresh card, then confirm the full current device code with the owner in person or on a trusted call.".into(),
            Renew(Renewal::Confirmation) | Unverified => "Confirm the full current device code with the owner in person or on a trusted call.".into(),
            Conflict => "Multiple devices are on record. Confirm the full current code with the owner over a trusted channel.".into(),
            LostDevice => "Use the replacement device’s card. Confirm its full current code with the owner over a trusted channel.".into(),
            Retired => "Ask for a card from the owner’s new identity. This identity is permanently retired.".into(),
        }
    }

    fn status_label(&self) -> &'static str {
        use ContactReadiness::*;
        match self.status.readiness {
            Ready { .. } => "Verified",
            Renew(Renewal::Card) => "Needs card",
            Renew(Renewal::Confirmation) => "Confirm again",
            Renew(Renewal::Both) => "Renew both",
            Unverified => "Unverified",
            Conflict => "Device conflict",
            LostDevice => "Lost device",
            Retired => "Retired identity",
        }
    }

    pub(crate) fn share_guidance(&self, cx: &mut Context<Desktop>) -> Div {
        let detail = note(self.guidance()).text_xs().min_w_0().flex_1();
        let row = h_flex().pl_8().pr_2().pb_2().gap_2();
        let id = self.id.clone();
        use ContactReadiness::*;
        let action = match self.status.readiness {
            Ready { .. } => {
                return row.child(
                    detail
                        .id(SharedString::from(format!("renew-before-{id}")))
                        .test_support(),
                );
            }
            Renew(Renewal::Card) => "Update card…",
            Renew(Renewal::Confirmation) | Unverified => "Verify code…",
            Renew(Renewal::Both) => "Renew contact…",
            Conflict => "Review devices…",
            LostDevice => "Replace device…",
            Retired => "New identity…",
        };
        row.child(detail).child(
            button(SharedString::from(format!("renew-{id}")), action).on_click(cx.listener(
                move |v, _, _, cx| {
                    v.return_to = Some(Screen::File(Mode::Share));
                    v.error = None;
                    v.info = None;
                    v.show_contact(id.clone());
                    v.refresh();
                    cx.notify();
                },
            )),
        )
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
            .child(note(self.status_label()).text_xs().text_color(rgb(ink)))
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
            anyhow::ensure!(
                core::parse_fingerprint(id)? == *id,
                "Invalid contact fingerprint"
            );
            let status = c.sending_status_at(now)?;
            let usable = matches!(status.readiness, ContactReadiness::Ready { .. });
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
                previously_confirmed: c.last_confirmation().is_some(),
                selected_head: c.selected_head().map(str::to_owned),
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
        self.device_code = None;
        self.selected_person = Some(id);
        self.public_details = false;
        self.screen = Screen::Verify;
    }

    fn review_updated_contact(&mut self, id: &str) -> bool {
        if self.return_to == Some(Screen::File(Mode::Share)) {
            self.draft.recipients.remove(id);
        }
        self.people.iter().any(|p| p.id == id && p.usable)
    }

    pub fn import_card(
        &mut self,
        path: Option<std::path::PathBuf>,
        target: Option<String>,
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
                let card = if let Some(id) = target {
                    profile.refresh_contact(&id, &bytes)?
                } else {
                    profile.import(&bytes, (!alias.trim().is_empty()).then_some(alias.trim()))?
                };
                let retired = profile
                    .contacts()?
                    .by_root(card.fingerprint())
                    .is_some_and(|c| c.retired() || c.device_retired(card.head()));
                Ok((card.fingerprint().to_string(), retired))
            },
            |v, (id, retired), _, _| {
                v.refresh();
                v.fields.remove("alias");
                let ready = v.review_updated_contact(&id);
                v.show_contact(id);
                v.info = Some(
                    if retired {
                        "This card belongs to a retired identity or device."
                    } else if ready {
                        "Card imported. Your device confirmation is still valid."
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
        // The card we sign must match the code the recipient is reading on screen.
        if self
            .profile()
            .is_none_or(|shown| shown.card.head() != profile.card.head())
        {
            self.fields.remove("card-pass");
            self.refresh();
            self.set_error(
                anyhow::anyhow!("Your device code changed. Check the current identity and code before exporting again."),
                cx,
            );
            return;
        }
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
                    v.info = Some(format!(
                        "Public card saved to {}. Send the card and confirm the device code separately.",
                        path.display()
                    ));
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
            let code = self
                .device_code
                .as_ref()
                .and_then(|entry| entry.matching_code(person, cx))
                .ok_or_else(|| anyhow::anyhow!("Check the full device code with the owner."))?;
            Ok((p, person.id.clone(), code))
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
            // Refresh on either outcome. Another client may have retired the
            // device since we compared the code on screen.
            move || Ok((p.confirm_device(&id, &code), id)),
            |v, (confirmation, id), _, cx| {
                v.refresh();
                if let Err(error) = confirmation {
                    v.set_error(error, cx);
                    return;
                }
                v.device_code = None;
                let ready = v.review_updated_contact(&id);
                if ready {
                    v.screen = Screen::People;
                }
                v.info = Some(
                    if ready {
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
            _ => (
                "Contacts",
                "Exchange public cards and verify the people you share files with.",
            ),
        };
        let mut body = v_flex().gap_4();
        if self.return_to == Some(Screen::File(Mode::Share)) {
            body = body.child(
                button("back-draft", "Return to sharing draft")
                    .icon(IconName::ArrowLeft)
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.screen = Screen::File(Mode::Share);
                        v.return_to = None;
                        v.fields.remove("alias");
                        v.fields.remove("card-pass");
                        v.device_code = None;
                        v.selected_person = None;
                        v.public_details = false;
                        v.error = None;
                        v.info = Some("Select new or renewed contacts, then review Include me and any required company access before saving.".into());
                        v.refresh();
                        w.focus(&v.focus, cx);
                        cx.notify();
                    })),
            );
        }
        if self.screen != Screen::People {
            let back = self
                .nav_button("card-back", "Back to contacts", Screen::People, cx)
                .ghost()
                .icon(IconName::ArrowLeft);
            body = body.child(h_flex().child(back));
        }
        if self.screen == Screen::ExportCard {
            return body.child(self.receive_view(w, cx));
        }
        if self.profile().is_none() {
            if self.return_to.is_some() {
                return body.child(self.require_identity(cx));
            }
            let header = illustrated_header(title, help, art::ADDRESS_BOOK_ART, 0xd7e3ce);
            let receive = v_flex()
                .p_5()
                .gap_3()
                .child(ink("Expecting a file or folder?").text_xl())
                .child(note(
                    "Give the sender your public card before they encrypt a copy for you.",
                ))
                .child(h_flex().child(self.receive_action(cx).primary()));
            body = body.child(sheet().child(header).child(receive));
            if self.empty_profile_folder() {
                return body.child(
                    section()
                        .child(ink("Start your address book"))
                        .child(note(
                            "Create your identity or restore one from your paper backup.",
                        ))
                        .child(self.enrollment_actions(cx)),
                );
            }
            return body.child(self.require_identity(cx));
        }
        if self.screen == Screen::ImportCard {
            let sharing_stdin =
                self.return_to == Some(Screen::File(Mode::Share)) && self.draft.paths.is_empty();
            let form = v_flex().p_5().gap_3()
                    .child(note("Choose the public card they sent you. After import, ask them for their device code over a separate, trusted channel."))
                    .child(field(
                        "Local name (optional)",
                        &self.input("alias", "Use the name on the card", false, w, cx),
                    ))
                    .child(
                        actions()
                            .when(self.has_piped_input() && !sharing_stdin, |row| {
                                row.child(
                                    button("import-pipe", "Read card from standard input")
                                        .on_click(
                                            cx.listener(|v, _, w, cx| v.import_card(None, None, w, cx)),
                                        ),
                                )
                            })
                            .child(button("import", "Choose card file…").icon(IconName::FolderOpen).primary().on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.pick(false, "Import contact card", w, cx, |v, path, w, cx| {
                                        v.import_card(Some(path), None, w, cx)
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
        if matches!(self.screen, Screen::Verify | Screen::RetireContact) {
            let Some(person) = self
                .people
                .iter()
                .find(|p| Some(&p.id) == self.selected_person.as_ref())
            else {
                self.device_code = None;
                return body
                    .child(section().child(ink("This contact is no longer in the address book.")));
            };
            if person.retired
                || self.screen == Screen::RetireContact
                || self
                    .device_code
                    .as_ref()
                    .is_some_and(|entry| entry.contact != person.id)
            {
                self.device_code = None;
            }
            if self.screen == Screen::RetireContact {
                body = body.child(heading(title, help));
                let Some(head) = person.selected_head.clone() else {
                    return body;
                };
                let id = person.id.clone();
                let mut options = section()
                    .child(ink(person.name.clone()))
                    .child(self.fingerprint_reader("Contact fingerprint", &id, w, cx))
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
                                    v.device_code = None;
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
            let comparing = self
                .device_code
                .as_ref()
                .is_some_and(|entry| entry.comparing());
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
                        .child(ink(person.label()).text_xl())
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
            panel = panel.when(!comparing, |p| {
                p.child(h_flex().child(details.icon(if self.public_details {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })))
            });
            if self.public_details && !comparing {
                panel = panel
                    .child(crate::device_code::reader(
                        "Contact fingerprint",
                        &person.id,
                        None,
                        w,
                        cx,
                    ))
                    .child(note(
                        "To verify this contact, ask the owner for the full device code.",
                    ));
            }
            for (g, h, retired) in person
                .branches
                .iter()
                .filter(|_| !comparing && (self.public_details || conflict))
            {
                panel = panel.child(note(format!(
                    "Recovery generation · {}\nDevice code · {}{}",
                    grouped(g),
                    grouped(h),
                    if *retired { " (retired)" } else { "" }
                )));
            }
            panel = panel.child(note(person.guidance()));
            if matches!(
                person.status.readiness,
                ContactReadiness::Renew(Renewal::Card | Renewal::Both)
                    | ContactReadiness::Conflict
                    | ContactReadiness::LostDevice
                    | ContactReadiness::Retired
            ) {
                let retired = person.retired;
                let id = person.id.clone();
                panel = panel.child(
                    h_flex().child(
                        button(
                            "replacement-card",
                            if retired {
                                "Add a new identity…"
                            } else {
                                "Import a fresh card…"
                            },
                        )
                        .icon(IconName::Plus)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if retired {
                                v.screen = Screen::ImportCard;
                                v.error = None;
                                v.info = None;
                                cx.notify();
                            } else {
                                let target = id.clone();
                                v.pick(
                                    false,
                                    "Import a fresh card",
                                    w,
                                    cx,
                                    move |v, path, w, cx| {
                                        v.import_card(Some(path), Some(target), w, cx)
                                    },
                                );
                            }
                        })),
                    ),
                );
                if person.retired {
                    return body.child(sheet().child(person_header).child(panel));
                }
            }
            let can_retire = person.selected_head.is_some();
            let entry = self
                .device_code
                .get_or_insert_with(|| crate::device_code::DeviceCode::new(&person.id, w, cx));
            let verification = entry.form(person, w, cx);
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
        if self.management.managed {
            body = body.child(self.managed_contact(cx));
        }
        body.child(self.contact_directory(w, cx))
    }

    fn receive_action(&self, cx: &Context<Self>) -> ActionButton {
        self.nav_button("receive-file", "Receive a file", Screen::ExportCard, cx)
            .h(px(36.))
            .icon(art::EXPORT)
            .tooltip("Export your public card and confirm your device code")
    }

    fn receive_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut body = v_flex().gap_3().child(heading(
            "Receive a file",
            "Before the sender encrypts a file or folder, give them the public card for the identity you’ll use to open it.",
        ));
        if self.return_to.is_none() {
            body = body.child(section()
                .child(ink("Already have a .moose file?"))
                .child(note("Use the original identity or its recovery words. A new identity with the same name can’t open it. If the sender left you out, ask for a new copy."))
                .child(actions().justify_start()
                    .child(self.nav_button("receive-decrypt", "Decrypt", Screen::File(Mode::Open), cx))
                    .child(button("receive-paper", "Use recovery words").on_click(cx.listener(|v, _, w, cx| {
                        v.navigate(Screen::File(Mode::Open), w, cx);
                        v.draft.key = KeySource::Paper;
                    })))));
        }
        let Some(profile) = self.profile() else {
            return body.child(self.require_identity(cx));
        };
        let vault = profile.is_vault();
        let code = crate::device_code::owner_code(profile.card.head(), None, w, cx);
        let mut card = self.identity_card(profile, w, cx);
        if self.profiles.available.len() > 1 && self.return_to.is_none() {
            card = card.child(actions().px_4().pb_3().child(
                button("change-receiver", "Choose another identity").on_click(cx.listener(
                    |v, _, w, cx| {
                        v.active = None;
                        v.expected_paper_identity = None;
                        v.navigate(Screen::ExportCard, w, cx);
                    },
                )),
            ));
        }
        body.child(card)
            .child(section()
                .child(ink("1. Send your public card"))
                .child(note("Send only the exported .contact file. Keep your recovery words, vault passphrase and profile private."))
                .when(vault, |f| f.child(secret_field(
                    "Vault passphrase",
                    &self.input("card-pass", "Unlock this identity", true, w, cx),
                )))
                .child(actions().child(
                    button("export", "Export my card…").icon(art::EXPORT).primary()
                        .on_click(cx.listener(|v, _, w, cx| v.export_card(w, cx))),
                )))
            .child(sheet()
                .child(v_flex().px_5().pt_3().gap_1()
                    .child(ink("2. Confirm your device code separately"))
                    .child(note("Compare all 16 groups in person or over a separate channel you both already trust. Never send the code with the card.")))
                .child(code))
            .child(section()
                .child(ink("Recognize the sender’s signature"))
                .child(note("You can also import the sender’s card in Contacts and verify their device code separately. Even a verified sender can send an unsafe file.")))
    }

    fn contact_directory(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let add = self
            .nav_button("add-card", "Add from card…", Screen::ImportCard, cx)
            .h(px(36.))
            .icon(art::IMPORT)
            .primary();
        let receive = self.receive_action(cx);
        if self.people.is_empty() {
            return sheet().child(illustrated_header("Contacts", "Exchange public cards with the people you share files with.", art::ADDRESS_BOOK_ART, 0xd7e3ce)).child(
                v_flex().p_5().gap_3()
                    .child(ink("Add your first contact").text_xl())
                    .child(note("Ask a colleague for their public contact card. Once you import it and verify their device code, you can share encrypted files with them.").max_w(px(465.)))
                    .child(h_flex().child(add))
            ).child(h_flex().p_4().gap_3().flex_wrap().border_t_1().border_color(rgb(LINE))
                .child(v_flex().min_w(px(200.)).flex_1().gap_1()
                    .child(ink("Expecting a file or folder?"))
                    .child(note("Export your public card so the sender can include you.")))
                .child(receive));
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
                    .child(h_flex().gap_2().flex_wrap().child(add).child(receive)),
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
                let short = person.short_id();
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
                            .child(note(short).text_xs())
                            .when(person.usable, |row| {
                                row.child(note(person.guidance()).text_xs())
                            }),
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
