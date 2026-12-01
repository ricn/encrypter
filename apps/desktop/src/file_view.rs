use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, IconName, button::*, checkbox::Checkbox, h_flex, v_flex};

fn sender_warning(reason: &str) -> &str {
    match reason {
        mooseoft_app::WARN_UNVERIFIED => {
            "The signature is valid. You haven’t verified who it belongs to. Confirm the fingerprint with the sender on a channel you already trust."
        }
        mooseoft_app::WARN_HISTORICAL => {
            "The signature is valid, but the available records can’t confirm whether the signing device is still current."
        }
        mooseoft_app::WARN_CONFLICT => {
            "Identity records disagree. Check the recovery generation and device record with the owner before relying on this file."
        }
        other => other,
    }
}
impl Desktop {
    pub fn file_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mode = self.mode;
        let mut body = v_flex().gap_4().child(heading(
            mode.title(),
            match mode {
                Mode::Protect => "Save a signed, encrypted copy for your own identity.",
                Mode::Share => "Choose who can open the copy you’ll deliver.",
                Mode::Open => "Check the file and its sender before saving an unencrypted copy.",
                Mode::Archive => "Prepare an existing signed archive to open with this device’s daily credentials.",
                Mode::RawEncrypt | Mode::RawDecrypt => "Plain age files carry no Mooseoft sender signature.",
            },
        ));
        let mut file_row = section().border_dashed().child(
            h_flex()
                .gap_3()
                .items_center()
                .child(symbol(IconName::File, ORANGE))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(ink(self
                            .draft
                            .path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| {
                                if self.has_piped_input() {
                                    "Standard input".into()
                                } else {
                                    "Drop a file here".into()
                                }
                            })))
                        .child(note(
                            self.draft
                                .path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "Or choose a file from this computer.".into()),
                        )),
                )
                .child(
                    button(
                        "choose-file",
                        if self.draft.path.is_some() {
                            "Change…"
                        } else {
                            "Choose file…"
                        },
                    )
                    .on_click(cx.listener(|v, _, w, cx| v.pick_source(w, cx))),
                ),
        );
        if let Some(n) = self
            .draft
            .path
            .as_ref()
            .and_then(|p| p.metadata().ok())
            .map(|m| m.len())
        {
            file_row = file_row.child(note(bytes(n)));
        }
        body = body.child(file_row);
        if self.stdout.is_some() && mode != Mode::Archive {
            body = body.child(note("This window writes the result to standard output and closes after a successful write."));
        }
        if matches!(mode, Mode::Open | Mode::RawDecrypt) {
            let mut keys = h_flex().gap_2().flex_wrap();
            for (key, label) in [
                (KeySource::Device, "This device"),
                (KeySource::Paper, "Recovery words"),
                (KeySource::External, "Age identity file"),
            ] {
                if key == KeySource::External && mode != Mode::RawDecrypt {
                    continue;
                }
                keys = keys.child(
                    button(label, label)
                        .when(self.draft.key == key, |b| b.primary())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.draft.key = key;
                            v.fields.remove("words");
                            v.fields.remove("pass");
                            v.error = None;
                            cx.notify();
                        })),
                );
            }
            body = body.child(section().child(ink("Open with")).child(keys));
        }
        let needs_profile = matches!(mode, Mode::Protect | Mode::Share | Mode::Archive)
            || (matches!(mode, Mode::Open | Mode::RawDecrypt)
                && self.draft.key == KeySource::Device);
        if needs_profile && self.profile().is_none() {
            return body.child(self.require_identity(cx));
        }
        if mode == Mode::Share {
            if let Some(p) = self.profile() {
                body = body.child(note(format!("Signing as {}", p.card.state().name)));
            }
            let mut people = section().child(
                h_flex()
                    .justify_between()
                    .child(ink("Who can open this copy?"))
                    .child(button("add-contact", "Manage contacts…").ghost().on_click(
                        cx.listener(|v, _, _, cx| {
                            v.return_to = Some(Mode::Share);
                            v.screen = Screen::People;
                            v.refresh();
                            cx.notify();
                        }),
                    )),
            );
            if self.people.is_empty() {
                people = people.child(note("Add a colleague’s public contact card and verify their fingerprint to share with them."));
            }
            if self.people.len() > 1 {
                people = people.child(self.contact_search("recipient-search", w, cx));
            }
            let search = self.value("recipient-search", cx).trim().to_lowercase();
            let selected_names = self
                .people
                .iter()
                .filter(|p| self.draft.recipients.contains(&p.id))
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>();
            if !selected_names.is_empty() {
                people = people
                    .child(ink(format!("Selected · {}", selected_names.join(", "))).text_sm());
            }
            if !self.people.is_empty() && !self.people.iter().any(|p| p.matches(&search)) {
                people = people.child(note("No contacts match your search."));
            }
            for p in self.people.iter().filter(|p| p.matches(&search)) {
                let id = p.id.clone();
                let selected = self.draft.recipients.contains(&id);
                let row = div().debug_selector(|| format!("recipient-{}", p.id));
                people = people.child(
                    row.child(
                        Checkbox::new(SharedString::from(format!("to-{id}")))
                            .label(format!("{} · {}", p.name, p.status))
                            .checked(selected)
                            .disabled(!p.usable && !selected)
                            .on_click(cx.listener(move |v, checked, _, cx| {
                                if *checked {
                                    v.draft.recipients.insert(id.clone());
                                } else {
                                    v.draft.recipients.remove(&id);
                                }
                                cx.notify();
                            })),
                    ),
                );
            }
            body = body.child(
                people
                    .child(
                        Checkbox::new("include-me")
                            .label("Include me so I can open this copy later")
                            .checked(self.draft.retained)
                            .on_click(cx.listener(|v, checked, _, cx| {
                                v.draft.retained = *checked;
                                cx.notify();
                            })),
                    )
                    .child(note(
                        "Recipients can see who else the copy was prepared for.",
                    )),
            );
        } else if mode == Mode::Protect
            && let Some(p) = self.profile()
        {
            body = body.child(
                section()
                    .child(ink("Who can open this copy?"))
                    .child(note(format!("{} · Your identity", p.card.state().name))),
            );
        }
        if self.draft.key == KeySource::Paper && self.restored.is_none() {
            let input = self.input(
                "words",
                "24 English words in order, separated by spaces",
                true,
                w,
                cx,
            );
            body = body.child(
                section()
                    .child(field("Paper recovery words", &input))
                    .child(note("Enter the words from the owner’s paper backup.")),
            );
        }
        if self.draft.key == KeySource::External {
            body = body.child(
                section()
                    .child(ink("Age identity file"))
                    .child(note(
                        self.draft
                            .key_file
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| {
                                "Choose a text file containing one native age private key.".into()
                            }),
                    ))
                    .child(
                        button("choose-key", "Choose identity file…").on_click(cx.listener(
                            |v, _, w, cx| {
                                v.pick(false, "Choose age identity", w, cx, |v, p, _, cx| {
                                    v.draft.key_file = Some(p);
                                    cx.notify();
                                })
                            },
                        )),
                    ),
            );
        }
        if mode == Mode::RawEncrypt {
            let state = self
                .fields
                .entry("recipients")
                .or_insert_with(|| {
                    cx.new(|cx| {
                        gpui_component::input::InputState::new(w, cx)
                            .multi_line(true)
                            .rows(3)
                            .placeholder("One public age recipient per line")
                    })
                })
                .clone();
            body = body.child(
                section()
                    .child(field("Public age recipients", &state))
                    .child(note("Use all hybrid or all classic addresses in one file.")),
            );
        }
        if needs_profile || mode == Mode::Archive {
            body = body.children(self.vault_input(w, cx));
        }
        if matches!(mode, Mode::Protect | Mode::Share) {
            body = body.child(
                button(
                    "options",
                    if self.draft.details {
                        "Hide file options"
                    } else {
                        "File options"
                    },
                )
                .ghost()
                .icon(IconName::Settings2)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.draft.details = !v.draft.details;
                    cx.notify();
                })),
            );
            if self.draft.details {
                body = body.child(field(
                    "Name inside the protected file",
                    &self.input("display", "Use the original filename", false, w, cx),
                ));
            }
        }
        let label = match mode {
            Mode::Open | Mode::Archive => "Check file and sender",
            Mode::RawDecrypt => "Save unencrypted copy…",
            _ => "Save protected copy…",
        };
        body.child(
            actions()
                .child(self.nav_button(
                    "cancel-file",
                    if self.restored.is_some() {
                        "Finish without files"
                    } else {
                        "Cancel"
                    },
                    Screen::Home,
                    cx,
                ))
                .child(
                    div().debug_selector(|| "file-action".into()).child(
                        button("run-file", label)
                            .primary()
                            .on_click(cx.listener(|v, _, w, cx| v.file_action(w, cx))),
                    ),
                ),
        )
    }
    pub fn read_report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(checked) = &self.staged else { return };
        let r = checked.report();
        let name = r.trusted_name.as_deref().unwrap_or("Unverified identity");
        let finding = if r.warnings.is_empty() {
            format!("Verified sender · {name}")
        } else {
            r.warnings
                .iter()
                .map(|reason| sender_warning(reason))
                .collect::<Vec<_>>()
                .join("\n\n")
        };
        let detail = format!(
            "{} · {}\n{}\n\nSender fingerprint\n{}",
            r.name,
            bytes(r.length),
            finding,
            grouped(&r.fingerprint)
        );
        let level = if r.warnings.is_empty() {
            PromptLevel::Info
        } else {
            PromptLevel::Warning
        };
        let archive = self.mode == Mode::Archive;
        let save = if archive {
            "Save protected copy once…"
        } else {
            "Save unencrypted copy once…"
        };
        let destination = if self.stdout.is_some() && !archive {
            "Output goes to standard output."
        } else {
            "Choose a new destination to save this copy."
        };
        let detail = format!("{detail}\n\n{destination}");
        let answer = w.prompt(
            level,
            "Sender report",
            Some(&detail),
            &[PromptButton::cancel("Go back"), PromptButton::new(save)],
            cx,
        );
        self.busy = Some("Review the sender report.");
        cx.notify();
        cx.spawn_in(w, async move |view, cx| {
            let approved = matches!(answer.await, Ok(1));
            let _ = view.update_in(cx, |v, w, cx| {
                v.busy = None;
                if approved {
                    v.export_review(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn review_view(&self, cx: &Context<Self>) -> Div {
        let mut body = v_flex().gap_4().child(heading(
            "Review this file",
            if self.stdout.is_some() && self.mode != Mode::Archive {
                "Review the sender before sending the unencrypted file to standard output."
            } else {
                "Choose where to save a copy after reviewing its sender."
            },
        ));
        let Some(file) = &self.staged else {
            return body;
        };
        let r = file.report();
        let warnings = !r.warnings.is_empty();
        let mut panel = section()
            .child(ink(r.name.clone()).text_xl())
            .child(note(bytes(r.length)))
            .child(
                h_flex()
                    .gap_2()
                    .child(symbol(
                        if warnings {
                            IconName::TriangleAlert
                        } else {
                            IconName::CircleCheck
                        },
                        if warnings { ORANGE } else { GREEN },
                    ))
                    .child(ink(if warnings {
                        "Sender review required".into()
                    } else {
                        format!(
                            "Verified sender · {}",
                            r.trusted_name.as_deref().unwrap_or("Your identity")
                        )
                    })),
            );
        if warnings {
            for warning in &r.warnings {
                panel = panel.child(note(sender_warning(warning).to_owned()));
            }
            if let Some(name) = &r.trusted_name {
                panel = panel.child(note(format!("Known identity · {name}")));
            }
            panel = panel.child(note(format!(
                "Sender fingerprint · {}",
                grouped(&r.fingerprint)
            )));
        }
        if r.retained_copy {
            panel = panel.child(note("Your retained copy"));
        }
        let report_actions = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                div().debug_selector(|| "read-report".into()).child(
                    button("read-report", "Read sender report…")
                        .on_click(cx.listener(|v, _, w, cx| v.read_report(w, cx))),
                ),
            )
            .child(
                button("report-details", "Signature details")
                    .ghost()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.public_details = !v.public_details;
                        cx.notify();
                    })),
            );
        panel = panel.child(report_actions);
        if self.public_details {
            panel = panel
                .child(self.public_value("Sender fingerprint", &r.fingerprint, cx))
                .child(self.public_value("Signing device", &r.signing_device, cx))
                .child(self.public_value("Device record", &r.head, cx));
        }
        body = body.child(panel);
        let archive = self.mode == Mode::Archive;
        body.child(note(if archive {
            "This saves a protected copy for your restored device."
        } else if self.stdout.is_some() {
            "The program receiving standard output will be able to read the unencrypted file."
        } else {
            "Anyone with access to the saved location can read the unencrypted copy."
        }))
        .child(
            actions()
                .child(self.nav_button("decline", "Go back", Screen::Home, cx))
                .child(
                    div().debug_selector(|| "review-save".into()).child(
                        button(
                            "approve",
                            match (warnings, archive) {
                                (true, true) => "Save protected copy once…",
                                (true, false) => "Save unencrypted copy once…",
                                (false, true) => "Save recovered copy…",
                                _ => "Save unencrypted copy…",
                            },
                        )
                        .primary()
                        .on_click(cx.listener(|v, _, w, cx| v.export_review(w, cx))),
                    ),
                ),
        )
    }
}
