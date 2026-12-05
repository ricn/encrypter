use crate::{
    CheckSelected, OpenProtected, PrepareShare, ProtectFile, SenderReport, ShowAbout, desktop::*,
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{ActiveTheme, scroll::ScrollableElement};
use gpui_component::{IconName, button::*, h_flex, spinner::Spinner, v_flex};
use std::path::PathBuf;

impl Desktop {
    pub fn nav_button(
        &self,
        id: &'static str,
        label: &'static str,
        to: Screen,
        cx: &Context<Self>,
    ) -> Button {
        button(id, label).on_click(cx.listener(move |v, _, w, cx| v.navigate(to, w, cx)))
    }
    pub fn require_identity(&self, cx: &Context<Self>) -> Div {
        let mut panel = section().child(ink("Choose an identity to continue"));
        if self.profiles.available.is_empty() {
            panel = panel
                .child(note(
                    "Set up your name and paper backup, or restore an existing identity.",
                ))
                .child(
                    actions()
                        .child(div().debug_selector(|| "need-restore".into()).child(
                            self.flow_setup(
                                "need-restore",
                                "Recover identity",
                                Screen::Restore,
                                cx,
                            ),
                        ))
                        .child(
                            self.flow_setup("need-create", "Create identity", Screen::Create, cx)
                                .primary(),
                        ),
                );
        } else {
            for p in &self.profiles.available {
                let id = p.card.fingerprint().to_string();
                panel = panel.child(
                    button(
                        SharedString::from(format!("choose-{id}")),
                        format!("{} · {}", p.card.state().name, &id[..12]),
                    )
                    .child(identicon(&id))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.active = Some(id.clone());
                        v.expected_paper_identity = None;
                        v.error = None;
                        v.refresh();
                        cx.notify();
                    })),
                );
            }
        }
        panel
    }
    fn flow_setup(
        &self,
        id: &'static str,
        label: &'static str,
        to: Screen,
        cx: &Context<Self>,
    ) -> Button {
        button(id, label).on_click(cx.listener(move |v, _, _, cx| {
            v.return_to = if let Screen::File(m) = v.screen {
                Some(m)
            } else {
                None
            };
            v.fields.clear();
            v.error = None;
            v.screen = to;
            cx.notify();
        }))
    }
    pub(crate) fn fingerprint_value(
        &self,
        label: &'static str,
        fingerprint: &str,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .gap_3()
            .child(identicon(fingerprint).size(px(54.)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(self.public_value(label, fingerprint, cx)),
            )
    }
    pub fn public_value(&self, label: &'static str, value: &str, cx: &Context<Self>) -> Div {
        let raw = value.to_owned();
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .child(ink(label).text_sm())
                    .child(
                        button(label, "Copy")
                            .debug_selector(|| format!("copy-{label}"))
                            .ghost()
                            .icon(IconName::Copy)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()));
                                v.info = Some(format!("{label} copied."));
                                cx.notify();
                            })),
                    ),
            )
            .child(
                note(if value.len() <= 128 {
                    grouped(value)
                } else {
                    // Give long public age addresses wrapping opportunities while copying the canonical string.
                    value
                        .as_bytes()
                        .chunks(48)
                        .map(String::from_utf8_lossy)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .font_family(cx.theme().mono_font_family.clone())
                .text_xs(),
            )
    }
    fn advanced_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let recover = button("paper-export", "Recover unencrypted copy…").on_click(cx.listener(
            |v, _, w, cx| {
                v.navigate(Screen::File(Mode::Open), w, cx);
                v.draft.key = KeySource::Paper;
            },
        ));
        let setting = |icon, title: &'static str, detail: &'static str| {
            h_flex().gap_3().child(tile(icon, PINE, SAGE)).child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(ink(title))
                    .child(note(detail)),
            )
        };
        let recovery = v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .child(setting(
                IconName::BookOpen,
                "Paper recovery",
                "Use your 24 words to recover a file or prepare it for a restored device.",
            ))
            .child(actions().child(recover).child(self.nav_button(
                "archive",
                "Recover protected copy…",
                Screen::File(Mode::Archive),
                cx,
            )));
        let age = v_flex().gap_2().px_4().py_3().border_t_1().border_color(rgb(LINE))
            .child(setting(IconName::SquareTerminal, "Plain age files", "Use native age recipients and identity files. These files carry no sender signature."))
            .child(actions()
                .child(self.nav_button("raw-open", "Open age file…", Screen::File(Mode::RawDecrypt), cx))
                .child(self.nav_button("raw-protect", "Encrypt age file…", Screen::File(Mode::RawEncrypt), cx)));
        let limit = self.limit;
        let state = self
            .fields
            .entry("limit")
            .or_insert_with(|| {
                cx.new(|cx| {
                    gpui_component::input::InputState::new(w, cx).default_value(limit.to_string())
                })
            })
            .clone();
        let apply = button("apply-limit", "Apply limit").on_click(cx.listener(|v, _, _, cx| {
            match v.value("limit", cx).trim().parse::<u64>() {
                Ok(n) => {
                    v.limit = n;
                    v.error = None;
                    v.info = Some(format!("Temporary storage limit set to {}.", bytes(n)));
                }
                Err(_) => v.error = Some("Enter a whole number of bytes.".into()),
            }
            cx.notify();
        }));
        let storage = v_flex().px_4().py_3().gap_3().border_t_1().border_color(rgb(LINE))
            .child(setting(IconName::Settings2, "Temporary storage", "Limit the space this window uses to check one file, including its signature and framing."))
            .child(h_flex().gap_2().flex_wrap().child(div().min_w(px(230.)).flex_1().child(field("Limit in bytes", &state))).child(apply));
        v_flex()
            .gap_4()
            .child(heading(
                "Advanced",
                "Recovery tools, age compatibility and local storage limits.",
            ))
            .child(
                section()
                    .p_0()
                    .gap_0()
                    .child(recovery)
                    .child(div().px_4().py_2().child(self.nav_button(
                        "company-policy",
                        "Company recovery policy…",
                        Screen::CompanyPolicy,
                        cx,
                    )))
                    .child(age)
                    .child(storage),
            )
    }
    fn done_view(&self, cx: &Context<Self>) -> Div {
        let Some(r) = &self.receipt else {
            return v_flex();
        };
        let mut panel = section()
            .child(symbol(IconName::CircleCheck, GREEN))
            .child(heading(r.title.clone(), r.message.clone()));
        if let Some(path) = &r.path {
            let path = path.clone();
            panel = panel.child(note(path.display().to_string())).child(
                actions().child(
                    button("reveal", "Show in folder")
                        .icon(IconName::FolderOpen)
                        .on_click(move |_, _, cx| cx.reveal_path(&path)),
                ),
            );
        } else {
            panel = panel.child(note("Output written to standard output."));
        }
        v_flex()
            .gap_4()
            .child(panel)
            .child(actions().child(self.nav_button("done", "Done", Screen::Home, cx).primary()))
    }
    pub(crate) fn drop_paths(&mut self, paths: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || !matches!(self.screen, Screen::Home | Screen::File(_)) {
            return;
        }
        if paths.is_empty() {
            return;
        }
        if self.screen == Screen::Home {
            let open = matches!(paths, [p] if p.is_file() && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("moose") || s.eq_ignore_ascii_case("age")));
            self.navigate(
                Screen::File(if open { Mode::Open } else { Mode::Protect }),
                w,
                cx,
            );
        }
        if matches!(self.mode, Mode::Protect | Mode::Share) {
            let mut selected = self.draft.paths.clone();
            let mut seen: std::collections::HashSet<_> = self.draft.paths.iter().collect();
            for path in paths {
                if seen.insert(path) {
                    selected.push(path.clone());
                }
            }
            self.set_inputs(selected, w, cx);
        } else if let [path] = paths {
            self.selected_file(path.clone(), cx);
        } else {
            self.error = Some("Choose one protected file to open.".into());
            cx.notify();
        }
    }
}
impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = w.viewport_size().width < px(790.);
        let content = if let Some(status) = self.busy {
            section().child(h_flex().gap_3().child(Spinner::new()).child(ink(status)))
        } else {
            match self.screen {
                Screen::Home => self.home_view(
                    w.viewport_size().width - crate::workspace::sidebar_width(compact) < px(710.),
                    cx,
                ),
                Screen::File(_) => self.file_view(w, cx),
                Screen::Review => self.review_view(cx),
                Screen::ProtectCopy => self.protect_copy_view(w, cx),
                Screen::Done => self.done_view(cx),
                Screen::People
                | Screen::RetireContact
                | Screen::Verify
                | Screen::ImportCard
                | Screen::ExportCard => self.people_view(w, cx),
                Screen::Identity | Screen::Exposed => self.identity_view(cx),
                Screen::Advanced => self.advanced_view(w, cx),
                Screen::CompanyPolicy | Screen::IssuePolicy => self.policy_view(w, cx),
                _ => self.setup_view(w, cx),
            }
        };
        let mut content = content;
        if let Some(p) = &self.progress {
            let count = bytes(p.count());
            let description = p.total.map_or_else(
                || format!("{count} read"),
                |total| format!("{count} of {} read", bytes(total)),
            );
            content = content.child(note(description));
            if let Some(total) = p.total.filter(|&n| n > 0) {
                let fraction = (p.count() as f64 / total as f64).clamp(0., 1.) as f32;
                content = content.child(
                    div().w_full().h(px(5.)).rounded_md().bg(rgb(LINE)).child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_md()
                            .bg(rgb(ORANGE)),
                    ),
                );
            }
            if p.can_cancel {
                let progress = p.clone();
                content = content.child(
                    actions().child(
                        button("cancel-check", "Cancel check")
                            .on_click(move |_, _, _| progress.cancel()),
                    ),
                );
            }
        }
        let mut page = v_flex()
            .w_full()
            .max_w(px(950.))
            .mx_auto()
            .px_8()
            .py_6()
            .when(compact, |p| p.p_4())
            .gap_3();
        for error in self.profile_error.iter().chain(&self.error) {
            page = page.child(
                h_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(0xffeee8))
                    .child(symbol(IconName::TriangleAlert, RED))
                    .child(note(error.clone()).text_color(rgb(RED))),
            );
        }
        if let Some(message) = &self.info {
            page = page.child(
                h_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(0xedf5ed))
                    .child(symbol(IconName::Info, GREEN))
                    .child(note(message.clone()).text_color(rgb(GREEN))),
            );
        }
        let shell = h_flex()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(INK))
            .font_family("DM Sans")
            .on_action(|_: &ShowAbout, w, cx| crate::about::open(w, cx))
            .on_drop(
                cx.listener(|v, paths: &ExternalPaths, w, cx| v.drop_paths(paths.paths(), w, cx)),
            )
            .when(
                self.busy.is_none()
                    && matches!(self.screen, Screen::File(Mode::Open | Mode::Archive)),
                |shell| {
                    shell.on_action(cx.listener(|v, _: &CheckSelected, w, cx| v.file_action(w, cx)))
                },
            )
            .when(
                self.busy.is_none() && self.screen == Screen::Review,
                |shell| {
                    shell.on_action(cx.listener(|v, _: &SenderReport, w, cx| v.read_report(w, cx)))
                },
            )
            .on_action(
                cx.listener(|v, _: &OpenProtected, w, cx| v.start_file_task(Mode::Open, w, cx)),
            )
            .on_action(
                cx.listener(|v, _: &ProtectFile, w, cx| v.start_file_task(Mode::Protect, w, cx)),
            )
            .on_action(
                cx.listener(|v, _: &PrepareShare, w, cx| v.start_file_task(Mode::Share, w, cx)),
            )
            .child(self.sidebar(compact, cx));
        let document = v_flex().h_full().min_w_0().flex_1().child(
            div()
                .id(("page", self.screen_id()))
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .size_full()
                        .child(page.child(content))
                        .overflow_y_scrollbar(),
                ),
        );
        let workspace = shell.child(document.when(
            self.busy.is_none()
                && matches!(self.screen, Screen::File(_))
                && (!self.file_needs_profile() || self.profile().is_some()),
            |d| {
                d.child(
                    div()
                        .flex_none()
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(PAPER))
                        .child(
                            div()
                                .max_w(px(950.))
                                .mx_auto()
                                .px_5()
                                .py_3()
                                .child(self.file_actions(cx)),
                        ),
                )
            },
        ));
        let frame = v_flex().size_full();
        #[cfg(target_os = "macos")]
        let frame = frame.when(!w.is_fullscreen(), |f| {
            f.child(
                gpui_component::TitleBar::new()
                    .pl_0()
                    .border_0()
                    .bg(rgb(CANVAS))
                    .child(
                        div()
                            .h_full()
                            .w(crate::workspace::sidebar_width(compact))
                            .bg(rgb(PINE)),
                    ),
            )
        });
        frame
            .child(div().flex_1().min_h_0().child(workspace))
            .children(gpui_component::Root::render_dialog_layer(w, cx))
    }
}
impl Desktop {
    fn screen_id(&self) -> usize {
        match self.screen {
            Screen::Home => 0,
            Screen::People => 1,
            Screen::Verify => 2,
            Screen::ImportCard => 22,
            Screen::ExportCard => 23,
            Screen::Identity => 3,
            Screen::Advanced => 4,
            Screen::CompanyPolicy => 28,
            Screen::IssuePolicy => 29,
            Screen::Create => 5,
            Screen::Restore => 6,
            Screen::Upgrade => 27,
            Screen::Backup => 7,
            Screen::Confirm => 8,
            Screen::RetireContact => 24,
            Screen::Exposed => 25,
            Screen::File(mode) => 10 + mode as usize,
            Screen::Review => 20,
            Screen::ProtectCopy => 26,
            Screen::Done => 21,
        }
    }
}
