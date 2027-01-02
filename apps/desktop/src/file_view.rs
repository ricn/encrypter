use crate::{
    desktop::*,
    files::{PRACTICE_NAME, PRACTICE_TEXT},
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, IconName,
    checkbox::Checkbox,
    h_flex,
    input::{InputEvent, InputState},
    tooltip::Tooltip,
    v_flex,
};

fn source_path(id: impl Into<ElementId>, path: String) -> Stateful<Div> {
    note(path.clone())
        .min_w_0()
        .truncate()
        .id(id)
        .tooltip(move |w, cx| {
            Tooltip::new(path.clone())
                .max_w(px(520.).min(w.viewport_size().width - px(32.)))
                .build(w, cx)
        })
}

fn sender_warning(reason: &str) -> &str {
    match reason {
        mooseoft_app::WARN_UNVERIFIED => {
            "The signature is valid. You haven’t verified the sender. To recognize their signature, import their card in Contacts, confirm their current device code over a separate trusted channel and check this file again."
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
        let testing = self.draft.testing_recovery();
        let compact = w.viewport_size().width < px(790.);

        let company = self.profile().and_then(|p| p.company_policy()).cloned();
        let company_required = company.is_some() || self.management.managed;
        let (illustration, tint) = match mode {
            Mode::Protect => (art::PROTECT_ART, 0xf3ddc4),
            Mode::Share => (art::SHARE_ART, 0xdbe7d7),
            Mode::Open => (art::OPEN_ART, 0xdae6ec),
            Mode::Archive => (art::RECOVERY_ART, 0xebe2cb),
        };
        let header = illustrated_header(
            if testing { "Test my recovery copy" } else { mode.title() },
            match mode {
                Mode::Protect if company_required => "You and the company recovery contact can open the copy. The original stays readable.",
                Mode::Protect => "Save a signed, encrypted copy for yourself. The original stays readable.",
                Mode::Share if company_required => "Choose who else can decrypt this copy.",
                Mode::Share => "Choose who can decrypt the copy you’ll deliver.",
                Mode::Open if testing => "Enter all 24 words from your paper in private. This checks the saved archive without changing your identity or saving an unencrypted copy.",
                Mode::Open if self.profile().is_none() => "Use an identity the sender included or its recovery words. A new identity with the same name can’t open an existing copy.",
                Mode::Open => "Check the file and its sender before saving an unencrypted copy.",
                Mode::Archive => {
                    "Prepare an existing signed archive for decryption with this device’s daily credentials."
                }
            },
            illustration,
            tint,
        ).when(compact, |h| h.px_3().py_0());
        let mut body = v_flex().gap_4();
        let collecting = matches!(mode, Mode::Protect | Mode::Share) && !self.draft.guest_share();
        let collection = self.draft.collection.as_deref();
        let is_collection = collection.is_some();
        let path = self.draft.paths.first();
        let practice = self.draft.is_practice();
        let piped = path.is_none() && !practice && self.has_piped_input();
        let filename = collection
            .map(|plan| format!("{} files", plan.file_count()))
            .or_else(|| {
                path.and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| {
                if practice {
                    PRACTICE_NAME.into()
                } else if piped {
                    "Standard input".into()
                } else if collecting {
                    "Drop files or folders here".into()
                } else {
                    "Drop a file here".into()
                }
            });
        let detail = match path {
            _ if collection.is_some() => "One encrypted copy".into(),
            Some(p) => p.display().to_string(),
            None if practice => PRACTICE_TEXT.trim_end().into(),
            None if piped => "Read from the calling program.".into(),
            None => "Or choose a document from your computer.".into(),
        };
        let length = collection
            .map(|c| bytes(c.byte_length()))
            .or_else(|| self.draft.file.as_ref()?.byte_length().map(bytes));
        let row = h_flex()
            .gap_3()
            .flex_wrap()
            .child(tile(
                if piped {
                    IconName::SquareTerminal
                } else if is_collection {
                    IconName::Folder
                } else {
                    IconName::File
                },
                MUTED,
                CREAM,
            ))
            .child(
                v_flex()
                    .min_w(px(145.))
                    .flex_1()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                ink(filename)
                                    .min_w_0()
                                    .truncate()
                                    .id("source-name")
                                    .test_support(),
                            )
                            .when_some(length, |r, n| r.child(note(n).text_xs())),
                    )
                    .child(if path.is_some() && !is_collection {
                        source_path("source-path", detail)
                            .test_support()
                            .into_any_element()
                    } else {
                        note(detail).into_any_element()
                    }),
            );
        let row =
            if testing {
                row
            } else {
                let choose = button(
                    "choose-file",
                    if practice {
                        "Change…"
                    } else if compact && collecting && cx.can_select_mixed_files_and_dirs() {
                        "Add…"
                    } else if collecting && cx.can_select_mixed_files_and_dirs() {
                        "Add items…"
                    } else if collecting {
                        "Add files…"
                    } else if path.is_some() || piped {
                        "Change…"
                    } else {
                        "Choose file…"
                    },
                )
                .icon(if collecting && !practice {
                    IconName::Plus
                } else {
                    IconName::FolderOpen
                })
                .on_click(cx.listener(|v, _, w, cx| v.pick_source(w, cx)));
                #[cfg(feature = "guest-candidate")]
                let choose = choose.when(self.draft.guest_share(), |b| {
                    b.focus_target(&self.guest_focus.choose)
                });
                row.child(
                    h_flex()
                        .gap_1()
                        .flex_wrap()
                        .when(collecting && self.draft.file.is_some(), |r| {
                            r.child(button("clear-file", "Remove").ghost().on_click(
                                cx.listener(|v, _, w, cx| v.set_inputs(Vec::new(), w, cx)),
                            ))
                        })
                        .child(choose)
                        .when(collecting && !cx.can_select_mixed_files_and_dirs(), |r| {
                            r.child(
                                button(
                                    "add-folder",
                                    if practice {
                                        "Choose folders…"
                                    } else {
                                        "Add folders…"
                                    },
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.pick_inputs(true, w, cx))),
                            )
                        }),
                )
            };
        let mut source = v_flex()
            .w_full()
            .gap_2()
            .px_4()
            .py_3()
            .when(path.is_none() && !piped && !practice, |zone| {
                zone.w_auto()
                    .mx_3()
                    .my_2()
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(0x9aaa9e))
                    .rounded_lg()
            })
            .child(row);
        if collecting && is_collection {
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
                        .child(
                            source_path(("input-path", i), path.display().to_string())
                                .flex_1()
                                .test_support(),
                        )
                        .child(
                            button(("remove-input", i), "Remove")
                                .flex_none()
                                .ghost()
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    let mut paths = v.draft.paths.clone();
                                    paths.remove(i);
                                    v.set_inputs(paths, w, cx);
                                })),
                        ),
                );
            }
            if self.draft.paths.len() > PAGE {
                source =
                    source.child(self.page_controls(self.draft.paths.len().div_ceil(PAGE), cx));
            }
        }
        let mut document = sheet()
            .id("file-drop")
            .test_support()
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(ORANGE)).bg(rgb(PEACH)))
            .child(header)
            .child(source);
        if matches!(mode, Mode::Protect | Mode::Share) {
            let mut audience = segmented_control();
            for (to, id, label) in [
                (
                    Mode::Protect,
                    "personal-copy",
                    if company_required {
                        "For me and company"
                    } else {
                        "Only me"
                    },
                ),
                (Mode::Share, "shared-copy", "Colleagues"),
            ] {
                audience = audience.child(div().child(
                    segment(id, label, mode == to && !self.draft.guest_share()).on_click(
                        cx.listener(move |v, _, _, cx| {
                            #[cfg(feature = "guest-candidate")]
                            {
                                v.draft.guest = false;
                            }
                            v.mode = to;
                            v.screen = Screen::File(to);
                            v.error = None;
                            cx.notify();
                        }),
                    ),
                ));
            }
            #[cfg(feature = "guest-candidate")]
            if self.stdout.is_none() {
                let label = if compact {
                    "Guest"
                } else {
                    "Guest · No app needed"
                };
                audience = audience.child(
                    segment("guest-copy", label, self.draft.guest)
                        .tooltip("Guest · No app needed")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.mode = Mode::Share;
                            v.screen = Screen::File(Mode::Share);
                            v.draft.guest = true;
                            v.error = None;
                            cx.notify();
                        })),
                );
            }
            document = document.child(
                sheet_footer()
                    .justify_start()
                    .py_2()
                    .gap_3()
                    .when(!compact || !cfg!(feature = "guest-candidate"), |row| {
                        row.child(ink("Copy for").text_sm())
                    })
                    .child(audience),
            );
        }
        if mode == Mode::Open && !testing {
            let mut keys = segmented_control();
            for (key, label) in [
                (KeySource::Device, "This device"),
                (KeySource::Paper, "Recovery words"),
            ] {
                keys = keys.child(segment(label, label, self.draft.key == key).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if v.draft.key == key {
                            return;
                        }
                        v.draft.key = key.clone();
                        v.paper = None;
                        v.fields.remove("pass");
                        v.error = None;
                        cx.notify();
                    }),
                ));
            }
            document = document.child(
                sheet_footer()
                    .justify_start()
                    .py_2()
                    .gap_3()
                    .child(ink("Decrypt with").text_sm())
                    .child(keys),
            );
        }
        body = body.child(document);
        if self.stdout.is_some() && mode != Mode::Archive {
            body = body.child(note("This window writes the result to standard output and closes after a successful write."));
        }
        if matches!(mode, Mode::Open | Mode::Archive) && !self.file_write_paused() {
            body = body.child(self.staging_options(piped, w, cx));
        }
        let needs_profile = self.file_needs_profile();
        if needs_profile && self.profile().is_none() {
            return body.child(self.require_identity(cx));
        }
        if mode == Mode::Share && self.draft.guest_share() {
            let sender_is_custodian = company.as_ref().is_some_and(|policy| {
                self.profile()
                    .is_some_and(|p| p.card.fingerprint() == policy.recipient)
            });
            let retention = Checkbox::new("include-me")
                .label("Include me so I can decrypt this copy later")
                .checked(self.draft.retained)
                .on_click(cx.listener(|v, checked, _, cx| {
                    v.draft.retained = *checked;
                    cx.notify();
                }));
            let guest = section()
                .when(compact, |box_| box_.child(ink("Guest · No app needed")))
                .child(ink("Who can decrypt this copy?").text_lg())
                .child(note("Anyone with the attachment and key can open or forward this copy. You can’t revoke access. Send the key over a separate trusted channel."))
                .child(retention)
                .when(!self.draft.retained, |panel| {
                    panel.child(note(if sender_is_custodian {
                        "You still have access as the required company custodian."
                    } else {
                        "Your device and recovery words will have no access to this attachment."
                    }))
                })
                .child(note("Beta · Pre-freeze format, independent review pending. One non-executable file up to 32 MiB; opens at https://open.mooseoft.com/ on desktop browsers."));
            body = body.child(guest);
        } else if mode == Mode::Share {
            let mut people = v_flex().gap_2().px_4().py_3().child(
                h_flex()
                    .justify_between()
                    .child(ink("Who can decrypt this copy?").text_lg())
                    .child(
                        self.nav_button("add-contact", "Manage contacts…", Screen::People, cx)
                            .ghost()
                            .icon(art::CONTACTS),
                    ),
            );
            if let Some(custodian) = &self.management.custodian {
                people = people.child(
                    Checkbox::new("managed-recipient")
                        .label(format!(
                            "{custodian} · Required by IT · Contact IT to renew"
                        ))
                        .checked(true)
                        .disabled(true),
                );
            }
            let is_required = |id: &str| {
                company
                    .as_ref()
                    .is_some_and(|policy| policy.recipient == id)
            };
            if !self.people.iter().any(|p| p.usable && !is_required(&p.id)) {
                people = people
                    .child(note("Ask the recipient to open Contacts → Receive a file and send you their public card. Import it here, then confirm their full current device code in person or over a separate channel you already trust."))
                    .child(h_flex().child(
                        self.nav_button("import-recipient", "Import recipient card…", Screen::ImportCard, cx)
                            .icon(art::IMPORT),
                    ));
            }
            if self.people.len() > 1 {
                people = people.child(self.contact_search("recipient-search", w, cx));
            }
            let search = self.value("recipient-search", cx).trim().to_lowercase();
            let selected_names = self
                .people
                .iter()
                .filter(|p| self.draft.recipients.contains(&p.id))
                .map(|p| p.label())
                .collect::<Vec<_>>();
            if !self.people.is_empty() && !self.people.iter().any(|p| p.matches(&search)) {
                people = people.child(note("No contacts match your search."));
            }
            let mut list = v_flex().px_2().pb_2().gap_px();
            for p in self.people.iter().filter(|p| p.matches(&search)) {
                let id = p.id.clone();
                let required = is_required(&id);
                let selected = required || self.draft.recipients.contains(&id);
                let row = div();
                list = list.child(
                    row.child(
                        Checkbox::new(SharedString::from(format!("to-{id}")))
                            .w_full()
                            .items_center()
                            .px_2()
                            .py_1p5()
                            .rounded_md()
                            .when(selected, |c| c.bg(rgb(SAGE)))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(identicon(&p.id))
                                    .child(ink(p.label()).text_sm().flex_1().min_w_0())
                                    .child(p.status_badge()),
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
                    )
                    .child(p.share_guidance(cx)),
                );
            }
            let mut summary = v_flex()
                .gap_2()
                .px_4()
                .py_3()
                .rounded_b(px(11.))
                .border_t_1()
                .border_color(rgb(LINE))
                .bg(rgb(CANVAS));
            if !selected_names.is_empty() {
                summary = summary
                    .child(ink(format!("Selected · {}", selected_names.join(", "))).text_sm());
            }
            body = body.child(
                sheet().child(people).child(list).child(
                    summary
                        .child(
                            Checkbox::new("include-me")
                                .label("Include me so I can decrypt this copy later")
                                .checked(self.draft.retained)
                                .on_click(cx.listener(|v, checked, _, cx| {
                                    v.draft.retained = *checked;
                                    cx.notify();
                                })),
                        )
                        .child(
                            note("Recipients can see who else the copy was prepared for.")
                                .text_xs(),
                        ),
                ),
            );
        }
        if mode == Mode::Protect
            || (matches!(mode, Mode::Share | Mode::Archive) && company.is_some())
        {
            let mut audience = section();
            if mode == Mode::Protect
                && let Some(p) = self.profile()
            {
                audience = audience
                    .child(ink("Who can decrypt this copy?").text_lg())
                    .child(
                        h_flex()
                            .gap_3()
                            .child(identicon(p.card.fingerprint()).size(px(44.)))
                            .child(ink(p.card.state().name.clone()).min_w_0().flex_1())
                            .child(note("Your identity").text_sm()),
                    );
            }
            if let Some(p) = &company {
                audience = audience
                    .child(
                        ink(format!("Required company recovery · {}", p.name))
                            .id("company-audience")
                            .test_support(),
                    )
                    .child(self.fingerprint_value("Recovery identity", &p.recipient, cx));
            }
            body = body.child(audience);
        }
        if self.file_write_paused() {
            return body;
        }
        if testing || (self.draft.key == KeySource::Paper && self.restored.is_none()) {
            body = body.child(section().child(self.recovery_words(w, cx)));
        }
        if needs_profile || mode == Mode::Archive {
            body = body.children(self.vault_input(w, cx));
        }
        if collecting || self.draft.guest_share() {
            body = body.child(h_flex().child(self.file_options_toggle(cx)));
            if self.draft.details {
                body = body.child(field(
                    if is_collection {
                        "Suggested folder name"
                    } else {
                        "Name inside the encrypted file"
                    },
                    &self.input("display", "Use the suggested name", false, w, cx),
                ));
            }
        }
        body
    }

    fn file_options_toggle(&self, cx: &Context<Self>) -> ActionButton {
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
        }))
    }

    fn staging_options(&mut self, piped: bool, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let header = h_flex()
            .flex_wrap()
            .gap_2()
            .child(self.file_options_toggle(cx));
        if !self.draft.details {
            let summary = match self.draft.staging_limit_bytes(cx) {
                Ok(None) => return header,
                Ok(Some(bytes)) => format!("Staging limit (bytes) · {bytes}"),
                Err(_) => "Check staging limit".to_owned(),
            };
            return header.child(
                ink(summary.clone())
                    .text_sm()
                    .id("limit-summary")
                    .aria_label(summary)
                    .test_support(),
            );
        }

        let limit = self.draft.staging_limit.get_or_insert_with(|| {
            let input = cx.new(|cx| InputState::new(w, cx).placeholder("Optional byte limit"));
            cx.subscribe(&input, |v, _, event, cx| {
                if matches!(event, InputEvent::Change)
                    && v.draft.staging_correction.take().is_some()
                {
                    v.error = None;
                    cx.notify();
                }
            })
            .detach();
            input
        });
        if std::mem::take(&mut self.draft.focus_staging_limit) {
            limit.read(cx).focus_handle(cx).focus(w, cx);
        }
        let counts = if self.mode == Mode::Archive {
            "Recovery counts the content or collection stream plus the original framing and signatures."
        } else {
            "Decryption counts the file contents or the complete collection stream."
        };
        let help = "Desktop uses temporary space to verify the archive before saving. Leave the limit blank to use only automatic free-space checks.";
        v_flex()
            .gap_2()
            .child(header)
            .child(note(help))
            .when_some(self.draft.staging_correction, |body, message| {
                body.child(
                    note(message)
                        .text_color(rgb(RED))
                        .id("limit-correction")
                        .aria_label(message)
                        .test_support(),
                )
            })
            .child(
                field("Staging limit (bytes)", limit)
                    .id("staging-limit")
                    .test_support(),
            )
            .child(note(counts).text_xs())
            .when(piped, |body| {
                body.child(
                    note("If the archive exceeds the limit, you’ll need to restart the pipeline.")
                        .text_xs()
                        .id("pipe-limit-warning")
                        .test_support(),
                )
            })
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

    pub(crate) fn file_write_paused(&self) -> bool {
        self.mode != Mode::Open && self.management.blocked.is_some()
    }

    pub(crate) fn file_needs_profile(&self) -> bool {
        matches!(self.mode, Mode::Protect | Mode::Share | Mode::Archive)
            || (self.mode == Mode::Open && self.draft.key == KeySource::Device)
    }

    pub(crate) fn file_actions(&self, cx: &Context<Self>) -> Div {
        let (label, icon) = match self.mode {
            Mode::Open | Mode::Archive => ("Check file and sender", art::OPEN_LETTER),
            Mode::Share if self.draft.guest_share() => ("Save guest attachment…", art::LOCK),
            _ => ("Save encrypted copy…", art::LOCK),
        };
        h_flex()
            .flex_wrap()
            .gap_2()
            .justify_end()
            .when_some(
                self.profile()
                    .filter(|_| matches!(self.mode, Mode::Share | Mode::Protect)),
                |row, p| {
                    row.child(
                        v_flex()
                            .flex_1()
                            .min_w(px(125.))
                            .child(note("Signing as").text_xs().whitespace_nowrap())
                            .child(ink(p.card.state().name.clone()).text_sm().truncate()),
                    )
                },
            )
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
            .when_else(
                self.file_write_paused(),
                |row| row.child(note("Encryption paused · Contact IT")),
                |row| {
                    let run = button("run-file", label)
                        .icon(icon)
                        .primary()
                        .on_click(cx.listener(|v, _, w, cx| v.file_action(w, cx)));
                    #[cfg(feature = "guest-candidate")]
                    let run = run.when(self.draft.guest_share(), |b| {
                        b.focus_target(&self.guest_focus.save)
                    });
                    row.child(div().child(run))
                },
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
        let mut buttons = vec![PromptButton::cancel("Go back")];
        let destination = if self.file_write_paused() {
            "Encrypted copies are paused. Contact IT."
        } else {
            buttons.push(PromptButton::new(if archive {
                "Save encrypted copy once…"
            } else if folder {
                "Save unencrypted folder once…"
            } else {
                "Save unencrypted copy once…"
            }));
            if self.stdout.is_some() && !archive {
                "Output goes to standard output."
            } else {
                "Choose a new destination to save this copy."
            }
        };
        let detail = format!("{detail}\n\n{destination}");
        let answer = w.prompt(level, "Sender report", Some(&detail), &buttons, cx);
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
        let header = illustrated_header(
            "Encrypt a personal copy",
            "Choose the fresh identity that will sign and decrypt this copy.",
            art::PROTECT_ART,
            0xf3ddc4,
        );
        let mut form = v_flex().p_4().gap_3()
            .child(note("The new personal archive contains the reviewed file or folder. Keep the original separately if you need its sender signature."));
        let Some(file) = &self.staged else {
            return sheet().child(header).child(form);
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
            let choice = h_flex()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(rgb(if selected { SAGE } else { CANVAS }))
                .child(identicon(&id).size(px(34.)))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(ink(p.card.state().name.clone()))
                        .child(note(grouped(&id)).text_xs()),
                )
                .child(
                    button(
                        SharedString::from(format!("target-{id}")),
                        if selected { "Selected" } else { "Choose" },
                    )
                    .when(selected, |b| b.icon(IconName::Check))
                    .disabled(selected)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.copy_target = Some(id.clone());
                        v.fields.remove("copy-pass");
                        v.fields.remove("replacement-authority");
                        cx.notify();
                    })),
                );
            form = form.child(choice);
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
        sheet().child(header).child(form).child(
            sheet_footer()
                .child(
                    button("back-review", "Back to sender review").on_click(cx.listener(
                        |v, _, _, cx| {
                            v.cancel_personal_copy();
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button("save-personal", "Sign and save personal copy…")
                        .icon(art::LOCK)
                        .primary()
                        .disabled(self.copy_target.is_none())
                        .on_click(cx.listener(|v, _, w, cx| {
                            if !v.can_save_encrypted_copy(cx) {
                                return;
                            }
                            v.save_as("personal.moose", w, cx, |v, path, w, cx| {
                                v.write_personal(path, w, cx)
                            })
                        })),
                ),
        )
    }

    pub fn review_view(&self, cx: &Context<Self>) -> Div {
        let mut body = v_flex().gap_4();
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
        let testing = self.draft.testing_recovery();
        if testing {
            body = body.child(section()
                .id("recovery-checked")
                .test_support()
                .child(ink("Your recovery words opened this archive").text_lg())
                .child(note("The complete archive passed its integrity checks and you have permission to read it. Keep a separate backup of the encrypted file."))
            );
        }
        let r = file.report();
        let warnings = !r.warnings.is_empty();
        let collection = file.collection();
        let folder = collection.is_some() && self.mode != Mode::Archive;
        let details = collection.map_or_else(
            || bytes(r.length),
            |c| format!("{} files · {}", c.file_count(), bytes(c.byte_length())),
        );
        let header = h_flex()
            .gap_3()
            .px_5()
            .py_2()
            .rounded_t(px(11.))
            .bg(rgb(0xe4eceb))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(note("Sender review").text_sm())
                    .child(ink(r.name.clone()).text_size(px(27.)).line_height(px(32.)))
                    .child(note(details).text_sm()),
            )
            .child(illustration_image(art::INSPECT_ART, 100.));
        let finding = if r.warnings.contains(&mooseoft_app::WARN_CONFLICT) {
            "Identity records disagree"
        } else if r.warnings.contains(&mooseoft_app::WARN_UNVERIFIED) {
            "Sender unverified"
        } else if r.warnings.contains(&mooseoft_app::WARN_HISTORICAL) {
            "Signing device needs review"
        } else if warnings {
            "Sender review required"
        } else {
            "Verified sender"
        };
        let mut verdict = v_flex()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(rgb(if warnings { 0xffefd7 } else { SAGE }))
            .child(
                h_flex()
                    .gap_3()
                    .child(identicon(&r.fingerprint).size(px(44.)))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .child(
                                        symbol(
                                            if warnings {
                                                IconName::TriangleAlert
                                            } else {
                                                IconName::CircleCheck
                                            },
                                            if warnings { ORANGE } else { GREEN },
                                        )
                                        .size(px(16.)),
                                    )
                                    .child(ink(finding).text_sm()),
                            )
                            .when(!warnings, |v| {
                                v.child(
                                    ink(r
                                        .trusted_name
                                        .as_deref()
                                        .unwrap_or("Your identity")
                                        .to_owned())
                                    .text_xl(),
                                )
                            }),
                    ),
            );
        for warning in &r.warnings {
            verdict = verdict.child(note(sender_warning(warning).to_owned()).text_color(rgb(INK)));
        }
        if warnings {
            if let Some(name) = &r.trusted_name {
                verdict = verdict.child(ink(format!("Known identity · {name}")).text_sm());
            }
            verdict = verdict
                .child(note(format!("Sender fingerprint · {}", grouped(&r.fingerprint))).text_xs());
        }
        if r.retained_copy {
            verdict = verdict.child(note("Your retained copy"));
        } else {
            verdict = verdict.child(
                note("A valid signature doesn’t guarantee the contents are safe to open.")
                    .text_xs(),
            );
        }
        let mut panel = v_flex().px_4().py_3().gap_2().child(verdict);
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
        let report_actions = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                div().child(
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
                .child(note(format!("File encryption · {}", r.envelope.label())))
                .child(self.public_value("Sender fingerprint", &r.fingerprint, cx))
                .child(self.public_value("Signing device", &r.signing_device, cx))
                .child(self.public_value("Device record", &r.head, cx));
        }
        body = body.child(sheet().child(header).child(panel));
        if self.file_write_paused() {
            return body.child(self.nav_button("decline", "Go back", Screen::Home, cx));
        }
        if self.mode == Mode::Open
            && !testing
            && self.management.blocked.is_none()
            && self.stdout.is_none()
            && self
                .profiles
                .available
                .iter()
                .any(|p| p.card.fingerprint() != file.reader_fingerprint())
        {
            body = body.child(
                button("protect-copy", "Encrypt for a fresh identity…")
                    .icon(art::LOCK)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.screen = Screen::ProtectCopy;
                        cx.notify();
                    })),
            );
        }
        let archive = self.mode == Mode::Archive;
        let finish = if testing {
            self.nav_button("decline", "Finish without saving", Screen::Home, cx)
                .primary()
        } else {
            self.nav_button("decline", "Go back", Screen::Home, cx)
        };
        let decision = section()
            .rounded_xl()
            .gap_3()
            .child(
                ink(if testing {
                    "Save a copy for comparison?"
                } else if archive {
                    "Save a recovered copy"
                } else {
                    "Export unencrypted contents"
                })
                .text_lg(),
            )
            .child(note(if archive {
                "This saves an encrypted copy for your restored device."
            } else if testing {
                "To compare with the original, save to a new location. Anyone with access to it can read the unencrypted copy."
            } else if self.stdout.is_some() {
                "The program receiving standard output will be able to read the unencrypted file."
            } else {
                "Anyone with access to the saved location can read the unencrypted copy."
            }))
            .child(
                actions()
                    .child(finish)
                    .child(
                        div().child(
                            button(
                                "approve",
                                match (r.requires_review(), archive) {
                                    (true, false) if folder => "Save unencrypted folder once…",
                                    (false, false) if folder => "Save unencrypted folder…",
                                    (true, true) => "Save encrypted copy once…",
                                    (true, false) => "Save unencrypted copy once…",
                                    (false, true) => "Save recovered copy…",
                                    _ => "Save unencrypted copy…",
                                },
                            )
                            .when(!testing, |button| button.primary())
                            .icon(if archive { art::LOCK } else { art::EXPORT })
                            .on_click(cx.listener(|v, _, w, cx| v.export_review(w, cx))),
                        ),
                    ),
            );
        body.child(decision)
    }
}
