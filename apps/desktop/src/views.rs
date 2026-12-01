use crate::{
    CheckSelected, OpenProtected, PrepareShare, ProtectFile, SenderReport, desktop::*, ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, IconName, button::*, h_flex, spinner::Spinner, v_flex};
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
    fn header(&self, cx: &Context<Self>) -> Div {
        let mut nav = h_flex().gap_1().flex_wrap();
        for (id, label, dest, selected) in [
            (
                "nav-home",
                "File desk",
                Screen::Home,
                matches!(
                    self.screen,
                    Screen::Home | Screen::File(_) | Screen::Review | Screen::Done
                ),
            ),
            (
                "nav-people",
                "Contacts",
                Screen::People,
                matches!(self.screen, Screen::People | Screen::Verify),
            ),
            (
                "nav-id",
                "Identity",
                Screen::Identity,
                matches!(
                    self.screen,
                    Screen::Identity
                        | Screen::Create
                        | Screen::Restore
                        | Screen::Backup
                        | Screen::Confirm
                ),
            ),
            (
                "nav-advanced",
                "Advanced",
                Screen::Advanced,
                self.screen == Screen::Advanced,
            ),
        ] {
            nav = nav.child(
                self.nav_button(id, label, dest, cx)
                    .ghost()
                    .when(selected, |b| b.bg(rgb(PEACH)).text_color(rgb(ORANGE)))
                    .disabled(self.busy.is_some()),
            );
        }
        h_flex()
            .flex_none()
            .w_full()
            .justify_between()
            .flex_wrap()
            .gap_2()
            .px_5()
            .py_2()
            .bg(rgb(PAPER))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        img("moose.webp")
                            .w(px(42.))
                            .h(px(36.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(ink("Mooseoft").text_size(px(20.))),
            )
            .child(nav)
    }
    fn home_view(&self, cx: &Context<Self>) -> Div {
        let mut hero = v_flex()
            .relative()
            .overflow_hidden()
            .w_full()
            .rounded_xl()
            .border_1()
            .border_color(rgb(0xe4cbb2))
            .bg(linear_gradient(
                110.,
                linear_color_stop(rgb(0xfff9ef), 0.),
                linear_color_stop(rgb(0xffe6c6), 1.),
            ))
            .child(
                img("forest.png")
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .w_full()
                    .h(px(104.))
                    .object_fit(ObjectFit::Fill),
            );
        let identity = self.profile().map(|p| p.card.state().name.as_str());
        hero = hero.child(
            v_flex()
                .relative()
                .items_start()
                .gap_2()
                .px_6()
                .pt_5()
                .pb(px(50.))
                .child(ink("Your file desk").text_size(px(33.)))
                .child(note("Protect a document, prepare a copy for a colleague, or open a file you’ve received.").max_w(px(455.))),
        );
        let mut body = v_flex().gap_4().child(hero);
        if identity.is_none() {
            let multiple = !self.profiles.is_empty();
            let (title, help, action, destination) = if multiple {
                (
                    "Choose your identity",
                    "Select the profile you want to use on this computer.",
                    "Choose identity",
                    Screen::Identity,
                )
            } else {
                (
                    "Set up your identity",
                    "One setup lets you protect files and sign the copies you share.",
                    "Set up Mooseoft",
                    Screen::Create,
                )
            };
            let account = h_flex()
                .justify_between()
                .gap_3()
                .flex_wrap()
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1()
                        .child(ink(title))
                        .child(note(help)),
                )
                .child(self.nav_button("set-up", action, destination, cx).primary());
            let mut panel = section().child(account);
            if !multiple {
                panel = panel.child(
                    self.nav_button(
                        "lost-devices",
                        "Lost all your devices?",
                        Screen::Restore,
                        cx,
                    )
                    .link(),
                );
            }
            body = body.child(panel);
        } else if let Some(name) = identity {
            body = body.child(
                h_flex()
                    .gap_2()
                    .child(symbol(IconName::CircleUser, MUTED))
                    .child(note(format!("Working as {name}"))),
            );
        }
        let task = |id, label, description, icon, mode, primary| {
            section()
                .flex_1()
                .min_w(px(210.))
                .items_start()
                .gap_2()
                .child(
                    div()
                        .p_2()
                        .bg(rgb(PEACH))
                        .rounded_lg()
                        .child(symbol(icon, ORANGE)),
                )
                .child(ink(label).text_lg())
                .child(note(description).flex_1())
                .child(
                    self.nav_button(
                        id,
                        if primary {
                            "Protect a file…"
                        } else {
                            "Prepare a copy…"
                        },
                        Screen::File(mode),
                        cx,
                    )
                    .when(primary, |b| b.primary()),
                )
        };
        body.child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .child(task(
                    "protect",
                    "Personal copy",
                    "Save an encrypted copy that you can open with your identity.",
                    IconName::File,
                    Mode::Protect,
                    true,
                ))
                .child(task(
                    "share",
                    "Copy for colleagues",
                    "Choose verified colleagues and save a protected copy for them.",
                    IconName::User,
                    Mode::Share,
                    false,
                )),
        )
        .child(
            h_flex()
                .justify_between()
                .gap_2()
                .flex_wrap()
                .px_2()
                .child(note("Already have a protected file?"))
                .child(
                    button("open", "Open protected file…")
                        .icon(IconName::FolderOpen)
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.navigate(Screen::File(Mode::Open), w, cx);
                            if !v.stdin {
                                v.pick_source(w, cx);
                            }
                        })),
                ),
        )
    }
    pub fn require_identity(&self, cx: &Context<Self>) -> Div {
        let mut panel = section().child(ink("Choose an identity to continue"));
        if self.profiles.is_empty() {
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
                            self.flow_setup("need-create", "Set up Mooseoft", Screen::Create, cx)
                                .primary(),
                        ),
                );
        } else {
            for p in &self.profiles {
                let id = p.card.fingerprint().to_string();
                panel = panel.child(
                    button(
                        SharedString::from(format!("choose-{id}")),
                        format!("{} · {}", p.card.state().name, &id[..12]),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.active = Some(id.clone());
                        v.expected_paper_identity = None;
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
    pub fn public_value(&self, label: &'static str, value: &str, cx: &Context<Self>) -> Div {
        let raw = value.to_owned();
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .child(ink(label).text_sm())
                    .child(button(label, "Copy").ghost().icon(IconName::Copy).on_click(
                        cx.listener(move |v, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()));
                            v.info = Some(format!("{label} copied."));
                            cx.notify();
                        }),
                    )),
            )
            .child(note(if value.len() <= 128 {
                grouped(value)
            } else {
                // Give long public age addresses wrapping opportunities while copying the canonical string.
                value
                    .as_bytes()
                    .chunks(48)
                    .map(String::from_utf8_lossy)
                    .collect::<Vec<_>>()
                    .join(" ")
            }))
    }
    fn advanced_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let recover = button("paper-export", "Recover unencrypted copy…").on_click(cx.listener(
            |v, _, w, cx| {
                v.navigate(Screen::File(Mode::Open), w, cx);
                v.draft.key = KeySource::Paper;
            },
        ));
        let recovery = section()
            .child(ink("Recover a file from paper"))
            .child(note("Open a surviving file with your 24 words, or prepare a protected copy for a restored device."))
            .child(actions().child(recover).child(self.nav_button("archive", "Recover protected copy…", Screen::File(Mode::Archive), cx)));
        let age = section()
            .child(ink("Plain age files"))
            .child(note("Work with native age recipients and identity files. These files provide encryption without sender verification."))
            .child(
                actions()
                    .child(self.nav_button("raw-open", "Open age file…", Screen::File(Mode::RawDecrypt), cx))
                    .child(self.nav_button("raw-protect", "Encrypt age file…", Screen::File(Mode::RawEncrypt), cx)),
            );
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
        let storage = section()
            .child(ink("Temporary storage"))
            .child(note("Limit for checking one file in this window. Archive recovery also counts its signature and framing."))
            .child(field("Staging limit in bytes", &state))
            .child(actions().child(apply));
        v_flex()
            .gap_4()
            .child(heading(
                "Advanced",
                "Recovery tools, age compatibility and local storage limits.",
            ))
            .child(recovery)
            .child(age)
            .child(storage)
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
    fn drop_paths(&mut self, paths: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || !matches!(self.screen, Screen::Home | Screen::File(_)) {
            return;
        }
        let [path] = paths else {
            self.error = Some("Choose one file at a time.".into());
            cx.notify();
            return;
        };
        if self.screen == Screen::Home {
            let mode = if path.extension().is_some_and(|s| s == "age") {
                Mode::Open
            } else {
                Mode::Protect
            };
            self.navigate(Screen::File(mode), w, cx);
        }
        self.selected_file(path.clone(), cx);
    }
}
impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = if let Some(status) = self.busy {
            section().child(h_flex().gap_3().child(Spinner::new()).child(ink(status)))
        } else {
            match self.screen {
                Screen::Home => self.home_view(cx),
                Screen::File(_) => self.file_view(w, cx),
                Screen::Review => self.review_view(cx),
                Screen::Done => self.done_view(cx),
                Screen::People | Screen::Verify => self.people_view(w, cx),
                Screen::Identity => self.identity_view(cx),
                Screen::Advanced => self.advanced_view(w, cx),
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
        let mut page = v_flex().w_full().max_w(px(802.)).mx_auto().p_5().gap_3();
        if let Some(error) = &self.error {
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
        let mut shell = v_flex()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(0xfaf7f3))
            .text_color(rgb(INK))
            .font_family("DM Sans")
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
            .on_action(cx.listener(|v, _: &OpenProtected, w, cx| {
                if v.busy.is_none() {
                    v.navigate(Screen::File(Mode::Open), w, cx);
                    v.pick_source(w, cx);
                }
            }))
            .on_action(cx.listener(|v, _: &ProtectFile, w, cx| {
                v.navigate(Screen::File(Mode::Protect), w, cx)
            }))
            .on_action(cx.listener(|v, _: &PrepareShare, w, cx| {
                v.navigate(Screen::File(Mode::Share), w, cx)
            }))
            .child(self.header(cx));
        shell = shell.child(div().flex_none().h(px(4.)).bg(linear_gradient(
            90.,
            linear_color_stop(rgb(0xae3b06), 0.),
            linear_color_stop(rgb(0xf7a14d), 1.),
        )));
        shell.child(
            div()
                .id(("page", self.screen_id()))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(page.child(content)),
        )
    }
}
impl Desktop {
    fn screen_id(&self) -> usize {
        match self.screen {
            Screen::Home => 0,
            Screen::People => 1,
            Screen::Verify => 2,
            Screen::Identity => 3,
            Screen::Advanced => 4,
            Screen::Create => 5,
            Screen::Restore => 6,
            Screen::Backup => 7,
            Screen::Confirm => 8,
            Screen::File(mode) => 10 + mode as usize,
            Screen::Review => 20,
            Screen::Done => 21,
        }
    }
}
