use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, IconName, checkbox::Checkbox, h_flex, v_flex};

fn sender_warning(reason: &str) -> &str {
    match reason {
        mooseoft_app::WARN_UNVERIFIED => {
            "The signature is valid. You haven’t verified who it belongs to. Confirm the sender’s current device code on a channel you already trust."
        }
        mooseoft_app::WARN_HISTORICAL => {
            "The signature is valid, but the available records can’t confirm whether the signing device is still current."
        }
        mooseoft_app::WARN_CONFLICT => {
            "Identity records disagree. Confirm the current device code with the owner before relying on this file."
        }
        other => other,
    }
}
impl Desktop {
    pub fn file_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mode = self.mode;
        let company = self.profile().and_then(|p| p.company_policy()).cloned();
        let mut body = v_flex().gap_4().child(heading(
            mode.title(),
            match mode {
                Mode::Protect => "Save a signed, encrypted copy for your own identity.",
                Mode::Share => "Choose who can open the copy you’ll deliver.",
                Mode::Open => "Check the file and its sender before saving an unencrypted copy.",
                Mode::Archive => "Prepare an existing signed archive to open with this device’s daily credentials.",
                Mode::RawEncrypt | Mode::RawDecrypt => "Plain age files use the specified age keys. Company recovery policy applies to signed Mooseoft archives.",
            },
        ));
        let collecting = matches!(mode, Mode::Protect | Mode::Share);
        let collection = self.draft.collection.as_deref();
        let is_collection = collection.is_some();
        let path = self.draft.paths.first();
        let piped = path.is_none() && self.has_piped_input();
        let filename = collection
            .map(|plan| format!("{} files", plan.file_count()))
            .or_else(|| {
                path.and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| {
                if piped {
                    "Standard input".into()
                } else if collecting {
                    "Drop files or folders here".into()
                } else {
                    "Drop a file here".into()
                }
            });
        let detail = match path {
            _ if collection.is_some() => "One protected copy".into(),
            Some(p) => p.display().to_string(),
            None if piped => "Read from the calling program.".into(),
            None => "Or choose a document from your computer.".into(),
        };
        let length = collection
            .map(|c| bytes(c.byte_length()))
            .or_else(|| path.and_then(|p| p.metadata().ok()).map(|m| bytes(m.len())));
        let row = h_flex()
            .gap_3()
            .child(tile(
                if piped {
                    IconName::SquareTerminal
                } else {
                    IconName::File
                },
                ORANGE,
                PEACH,
            ))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(ink(filename))
                            .when_some(length, |r, n| r.child(note(n).text_xs())),
                    )
                    .child(note(detail).when(path.is_some(), |text| text.truncate())),
            )
            .child(
                button(
                    "choose-file",
                    if collecting && cx.can_select_mixed_files_and_dirs() {
                        "Add items…"
                    } else if collecting {
                        "Add files…"
                    } else if path.is_some() || piped {
                        "Change…"
                    } else {
                        "Choose file…"
                    },
                )
                .icon(if collecting {
                    IconName::Plus
                } else {
                    IconName::FolderOpen
                })
                .on_click(cx.listener(|v, _, w, cx| v.pick_source(w, cx))),
            );
        let mut source = section()
            .id("file-drop")
            .when(path.is_none() && !piped, |d| d.border_dashed())
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(ORANGE)).bg(rgb(PEACH)))
            .child(row);
        if collecting {
            if !cx.can_select_mixed_files_and_dirs() || (collection.is_none() && path.is_some()) {
                source =
                    source.child(
                        h_flex()
                            .gap_2()
                            .when(!cx.can_select_mixed_files_and_dirs(), |row| {
                                row.child(button("add-folder", "Add folders…").on_click(
                                    cx.listener(|v, _, w, cx| v.pick_inputs(true, w, cx)),
                                ))
                            })
                            .when(collection.is_none() && path.is_some(), |row| {
                                row.child(button("clear-file", "Remove").ghost().on_click(
                                    cx.listener(|v, _, w, cx| v.set_inputs(Vec::new(), w, cx)),
                                ))
                            }),
                    );
            }
            if collection.is_some() {
                const PAGE: usize = 8;
                for (i, path) in self
                    .draft
                    .paths
                    .iter()
                    .enumerate()
                    .skip(self.draft.page * PAGE)
                    .take(PAGE)
                {
                    source = source.child(
                        h_flex()
                            .gap_2()
                            .justify_between()
                            .child(note(path.display().to_string()))
                            .child(button(("remove-input", i), "Remove").ghost().on_click(
                                cx.listener(move |v, _, w, cx| {
                                    let mut paths = v.draft.paths.clone();
                                    paths.remove(i);
                                    v.set_inputs(paths, w, cx);
                                }),
                            )),
                    );
                }
                if self.draft.paths.len() > PAGE {
                    source =
                        source.child(self.page_controls(self.draft.paths.len().div_ceil(PAGE), cx));
                }
            }
        }
        body = body.child(source);
        if matches!(mode, Mode::Protect | Mode::Share) {
            let mut audience = segmented_control();
            for (to, id, label) in [
                (
                    Mode::Protect,
                    "personal-copy",
                    if company.is_some() {
                        "For me and company"
                    } else {
                        "Only me"
                    },
                ),
                (Mode::Share, "shared-copy", "Colleagues"),
            ] {
                audience = audience.child(div().debug_selector(move || id.into()).child(
                    segment(id, label, mode == to).on_click(cx.listener(move |v, _, _, cx| {
                        v.mode = to;
                        v.screen = Screen::File(to);
                        v.error = None;
                        cx.notify();
                    })),
                ));
            }
            body = body.child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .child(ink("Copy for").text_sm())
                    .child(audience)
                    .when_some(self.profile().filter(|_| mode == Mode::Share), |r, p| {
                        r.child(note(format!("Signing as {}", p.card.state().name)).text_xs())
                    }),
            );
        }
        if self.stdout.is_some() && mode != Mode::Archive {
            body = body.child(note("This window writes the result to standard output and closes after a successful write."));
        }
        if matches!(mode, Mode::Open | Mode::RawDecrypt) {
            let mut keys = segmented_control();
            for (key, label) in [
                (KeySource::Device, "This device"),
                (KeySource::Paper, "Recovery words"),
                (KeySource::External, "Age identity file"),
            ] {
                if key == KeySource::External && mode != Mode::RawDecrypt {
                    continue;
                }
                keys = keys.child(segment(label, label, self.draft.key == key).on_click(
                    cx.listener(move |v, _, _, cx| {
                        v.draft.key = key;
                        v.fields.remove("words");
                        v.fields.remove("pass");
                        v.error = None;
                        cx.notify();
                    }),
                ));
            }
            body = body.child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .child(ink("Open with").text_sm())
                    .child(keys),
            );
        }
        let needs_profile = self.file_needs_profile();
        if needs_profile && self.profile().is_none() {
            return body.child(self.require_identity(cx));
        }
        if mode == Mode::Share {
            let mut people = section().child(
                h_flex()
                    .justify_between()
                    .child(ink("Who can open this copy?"))
                    .child(
                        button("add-contact", "Manage contacts…")
                            .ghost()
                            .icon(art::CONTACTS)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.return_to = Some(Mode::Share);
                                v.screen = Screen::People;
                                v.refresh();
                                cx.notify();
                            })),
                    ),
            );
            if self.people.is_empty() {
                people = people.child(note("Add a colleague’s public contact card and confirm their device code to share with them."));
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
            let mut list = v_flex().gap_px();
            for p in self.people.iter().filter(|p| p.matches(&search)) {
                let id = p.id.clone();
                let required = company
                    .as_ref()
                    .is_some_and(|policy| policy.recipient == id);
                let selected = required || self.draft.recipients.contains(&id);
                let row = div().debug_selector(|| format!("recipient-{}", p.id));
                list = list.child(
                    row.child(
                        Checkbox::new(SharedString::from(format!("to-{id}")))
                            .w_full()
                            .items_center()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .when(selected, |c| c.bg(rgb(SAGE)))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(identicon(&p.id))
                                    .child(ink(p.name.clone()).text_sm().flex_1())
                                    .child(note(p.status).text_xs()),
                            )
                            .checked(selected)
                            .disabled(required || (!p.usable && !selected))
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
                    .child(list)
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
                    .child(ink("Who can open this copy?").text_sm())
                    .child(
                        h_flex()
                            .gap_2()
                            .child(identicon(p.card.fingerprint()))
                            .child(ink(p.card.state().name.clone()))
                            .child(note("Your identity")),
                    ),
            );
        }
        if matches!(mode, Mode::Protect | Mode::Share | Mode::Archive)
            && let Some(p) = &company
        {
            body = body.child(
                section()
                    .child(ink(format!("Required company recovery · {}", p.name)))
                    .child(self.fingerprint_value("Recovery identity", &p.recipient, cx)),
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
                    .child(secret_field("Paper recovery words", &input))
                    .child(note("Enter the paper words. If a version is printed, prefix the words with that version and a colon, for example v1:.")),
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
                        button("choose-key", "Choose identity file…")
                            .icon(IconName::FolderOpen)
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.pick(false, "Choose age identity", w, cx, |v, p, _, cx| {
                                    v.draft.key_file = Some(p);
                                    cx.notify();
                                })
                            })),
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
                    .child(note(
                        "Use post-quantum age addresses starting with age1pq1.",
                    )),
            );
        }
        if needs_profile || mode == Mode::Archive {
            body = body.children(self.vault_input(w, cx));
        }
        if matches!(mode, Mode::Protect | Mode::Share) {
            body = body.child(
                h_flex().child(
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
                ),
            );
            if self.draft.details {
                body = body.child(field(
                    if is_collection {
                        "Suggested folder name"
                    } else {
                        "Name inside the protected file"
                    },
                    &self.input("display", "Use the suggested name", false, w, cx),
                ));
            }
        }
        body
    }

    fn page_controls(&self, pages: usize, cx: &Context<Self>) -> Div {
        let page = self.draft.page;
        h_flex()
            .gap_2()
            .child(
                button("prev-entries", "Previous")
                    .disabled(page == 0)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.draft.page = page.saturating_sub(1);
                        cx.notify();
                    })),
            )
            .child(note(format!("{} / {}", page + 1, pages)))
            .child(
                button("next-entries", "Next")
                    .disabled(page + 1 >= pages)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.draft.page = (page + 1).min(pages - 1);
                        cx.notify();
                    })),
            )
    }

    pub(crate) fn file_needs_profile(&self) -> bool {
        matches!(self.mode, Mode::Protect | Mode::Share | Mode::Archive)
            || (matches!(self.mode, Mode::Open | Mode::RawDecrypt)
                && self.draft.key == KeySource::Device)
    }

    pub(crate) fn file_actions(&self, cx: &Context<Self>) -> Div {
        let (label, icon) = match self.mode {
            Mode::Open | Mode::Archive => ("Check file and sender", art::OPEN_LETTER),
            Mode::RawDecrypt => ("Save unencrypted copy…", art::EXPORT),
            _ => ("Save protected copy…", art::LOCK),
        };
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
                        .icon(icon)
                        .primary()
                        .on_click(cx.listener(|v, _, w, cx| v.file_action(w, cx))),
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
        let size = checked.collection().map_or_else(
            || bytes(r.length),
            |c| format!("{} files · {}", c.file_count(), bytes(c.byte_length())),
        );
        let detail = format!(
            "{} · {}\n{}\nFile encryption · {}\n\nSender fingerprint\n{}",
            r.name,
            size,
            finding,
            r.envelope.label(),
            grouped(&r.fingerprint)
        );
        let level = if r.requires_review() {
            PromptLevel::Warning
        } else {
            PromptLevel::Info
        };
        let archive = self.mode == Mode::Archive;
        let folder = checked.collection().is_some() && !archive;
        let save = if archive {
            "Save protected copy once…"
        } else if folder {
            "Save unencrypted folder once…"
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
    pub fn protect_copy_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut form = section().child(ink("Choose the fresh identity that will sign and open this copy."))
            .child(note("The new personal archive contains the reviewed file or folder. Keep the original separately if you need its sender signature."));
        let Some(file) = &self.staged else {
            return form;
        };
        form = form.child(note(format!(
            "Original file encryption · {}",
            file.report().envelope.label()
        )));
        for warning in &file.report().warnings {
            form = form.child(note(sender_warning(warning).to_owned()));
        }
        let reader = file.reader_fingerprint();
        let reader_is_authority = self.profiles.available.iter().any(|p| {
            p.card.fingerprint() == reader
                && p.company_policy()
                    .is_some_and(|policy| policy.issuer == reader)
        });
        let mut confirm_new_authority = false;
        let mut vault = false;
        for p in &self.profiles.available {
            let id = p.card.fingerprint().to_owned();
            if id == file.reader_fingerprint() {
                continue;
            }
            let selected = self.copy_target.as_deref() == Some(&id);
            if selected {
                vault = p.is_vault();
                if let Some(policy) = p.company_policy() {
                    confirm_new_authority = reader_is_authority && policy.issuer != reader;
                    form = form
                        .child(ink(format!("Required company recovery · {}", policy.name)))
                        .child(self.fingerprint_value("Recovery identity", &policy.recipient, cx));
                }
            }
            form = form.child(
                button(
                    SharedString::from(format!("target-{id}")),
                    SharedString::from(format!("{} · {}", p.card.state().name, grouped(&id))),
                )
                .disabled(selected)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.copy_target = Some(id.clone());
                    v.fields.remove("copy-pass");
                    v.fields.remove("replacement-authority");
                    cx.notify();
                })),
            );
        }
        if confirm_new_authority {
            let input = self.input(
                "replacement-authority",
                "Full fingerprint from your company administrator",
                false,
                w,
                cx,
            );
            form = form.child(field("Confirm replacement policy authority", &input))
                .child(note("After retiring the exposed signing identity, confirm the new authority through an independent channel."));
        }
        if vault {
            form = form.child(secret_field(
                "Fresh identity vault passphrase",
                &self.input("copy-pass", "Unlock the new identity", true, w, cx),
            ));
        }
        form.child(
            actions()
                .child(
                    button("back-review", "Back to sender review").on_click(cx.listener(
                        |v, _, _, cx| {
                            v.screen = Screen::Review;
                            v.fields.remove("copy-pass");
                            v.fields.remove("replacement-authority");
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button("save-personal", "Sign and save personal copy…")
                        .icon(art::LOCK)
                        .debug_selector(|| "save-personal".into())
                        .primary()
                        .disabled(self.copy_target.is_none())
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.save_as("personal.moose", w, cx, |v, path, w, cx| {
                                v.write_personal(path, w, cx)
                            })
                        })),
                ),
        )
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
        if let Some(policy) = file.archive_policy() {
            body = body.child(
                section()
                    .child(ink(format!("Required company recovery · {}", policy.name)))
                    .child(self.fingerprint_value("Recovery identity", &policy.recipient, cx)),
            );
        }
        let r = file.report();
        let warnings = !r.warnings.is_empty();
        let collection = file.collection();
        let folder = collection.is_some() && self.mode != Mode::Archive;
        let mut panel = section()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(tile(
                        if collection.is_some() {
                            IconName::FolderOpen
                        } else {
                            IconName::File
                        },
                        ORANGE,
                        PEACH,
                    ))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(ink(r.name.clone()).text_lg())
                            .child(note(collection.map_or_else(
                                || bytes(r.length),
                                |c| {
                                    format!("{} files · {}", c.file_count(), bytes(c.byte_length()))
                                },
                            ))),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .px_3()
                    .py_3()
                    .rounded_md()
                    .bg(rgb(if warnings { 0xffefd7 } else { SAGE }))
                    .child(identicon(&r.fingerprint).size(px(45.)))
                    .child(
                        symbol(
                            if warnings {
                                IconName::TriangleAlert
                            } else {
                                IconName::CircleCheck
                            },
                            if warnings { ORANGE } else { GREEN },
                        )
                        .size(px(23.)),
                    )
                    .child(
                        v_flex()
                            .child(
                                ink(if warnings {
                                    "Sender review required"
                                } else {
                                    "Verified sender"
                                })
                                .text_sm(),
                            )
                            .when(!warnings, |v| {
                                v.child(
                                    ink(r
                                        .trusted_name
                                        .as_deref()
                                        .unwrap_or("Your identity")
                                        .to_owned())
                                    .text_lg(),
                                )
                            }),
                    ),
            );
        panel = panel.child(note(format!("File encryption · {}", r.envelope.label())));
        if let Some(index) = collection {
            let page = self.draft.page;
            panel = panel.child(
                h_flex().child(
                    button(
                        "show-contents",
                        if self.draft.show_contents {
                            "Hide contents"
                        } else {
                            "Show contents"
                        },
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.draft.show_contents = !v.draft.show_contents;
                        cx.notify();
                    })),
                ),
            );
            if self.draft.show_contents {
                const PAGE: usize = 25;
                let entries = index.entries();
                if entries.is_empty() {
                    panel = panel.child(note("Empty folder"));
                }
                for entry in entries.iter().skip(page * PAGE).take(PAGE) {
                    panel = panel.child(note(format!(
                        "{}{}",
                        entry.path(),
                        if entry.is_dir() { "/" } else { "" }
                    )));
                }
                if entries.len() > PAGE {
                    panel = panel.child(self.page_controls(entries.len().div_ceil(PAGE), cx));
                }
            }
        }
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
                    .icon(if self.public_details {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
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
        if self.mode == Mode::Open
            && self.stdout.is_none()
            && self
                .profiles
                .available
                .iter()
                .any(|p| p.card.fingerprint() != file.reader_fingerprint())
        {
            body = body.child(
                button("protect-copy", "Protect for a fresh identity…")
                    .icon(art::LOCK)
                    .debug_selector(|| "protect-copy".into())
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.screen = Screen::ProtectCopy;
                        cx.notify();
                    })),
            );
        }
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
                            match (r.requires_review(), archive) {
                                (true, false) if folder => "Save unencrypted folder once…",
                                (false, false) if folder => "Save unencrypted folder…",
                                (true, true) => "Save protected copy once…",
                                (true, false) => "Save unencrypted copy once…",
                                (false, true) => "Save recovered copy…",
                                _ => "Save unencrypted copy…",
                            },
                        )
                        .primary()
                        .icon(if archive { art::LOCK } else { art::EXPORT })
                        .on_click(cx.listener(|v, _, w, cx| v.export_review(w, cx))),
                    ),
                ),
        )
    }
}
