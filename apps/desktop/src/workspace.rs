use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, IconName, button::*, h_flex, v_flex};

pub(crate) fn sidebar_width(compact: bool) -> Pixels {
    px(if compact { 76. } else { 196. })
}

impl Desktop {
    pub(crate) fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let sidebar_button = |selected| {
            ButtonCustomVariant::new(cx)
                .color(rgb(if selected { 0x3b584b } else { PINE }).into())
                .foreground(rgb(if selected { 0xfff9ec } else { 0xd4e1d7 }).into())
                .hover(rgb(0x355044).into())
                .active(rgb(0x496453).into())
        };
        let mut sidebar = v_flex()
            .flex_none()
            .h_full()
            .w(sidebar_width(compact))
            .px_2()
            .py_3()
            .bg(rgb(PINE));
        let brand = h_flex()
            .gap_2()
            .h(px(49.))
            .px_1()
            .when(compact, |b| b.justify_center())
            .child(embedded_art("moose.webp").flex_none().w(px(39.)).h(px(36.)))
            .when(!compact, |b| {
                b.child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xfff5df))
                        .child("Mooseoft"),
                )
            });
        sidebar = sidebar.child(brand);
        let mut library = v_flex().pt_5().gap_1();
        for (id, label, icon, to, selected) in [
            (
                "nav-home",
                "File desk",
                IconName::Inbox,
                Screen::Home,
                matches!(
                    self.screen,
                    Screen::Home | Screen::File(_) | Screen::Review | Screen::Done
                ),
            ),
            (
                "nav-people",
                "Contacts",
                IconName::BookOpen,
                Screen::People,
                matches!(
                    self.screen,
                    Screen::People | Screen::Verify | Screen::ImportCard | Screen::ExportCard
                ),
            ),
            (
                "nav-advanced",
                "Advanced",
                IconName::Settings2,
                Screen::Advanced,
                matches!(
                    self.screen,
                    Screen::Advanced | Screen::CompanyPolicy | Screen::IssuePolicy
                ),
            ),
        ] {
            let item = Button::new(id)
                .icon(icon)
                .custom(sidebar_button(selected))
                .w_full()
                .h(px(37.))
                .when(!compact, |b| b.justify_start().px_3().label(label))
                .tooltip(label)
                .disabled(self.busy.is_some())
                .on_click(cx.listener(move |v, _, w, cx| v.navigate(to, w, cx)));
            library = library.child(item);
        }
        let profile = self.profile();
        let name = profile.map(|p| p.card.state().name.as_str()).unwrap_or(
            if self.profiles.available.is_empty() {
                "Your identity"
            } else {
                "Choose identity"
            },
        );
        let identity_selected = matches!(
            self.screen,
            Screen::Identity
                | Screen::Create
                | Screen::Restore
                | Screen::Upgrade
                | Screen::Backup
                | Screen::Confirm
        );
        // Keep the full identity and recovery tools reachable even on a new installation.
        let account = Button::new("sidebar-identity")
            .w_full()
            .h(px(51.))
            .custom(sidebar_button(identity_selected))
            .tooltip("Identities and recovery")
            .when(!compact, |b| b.justify_start().px_2())
            .child(if let Some(p) = profile {
                identicon(p.card.fingerprint())
            } else {
                div()
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(symbol(IconName::CircleUser, 0xd4e1d7))
            })
            .when(!compact, |b| {
                b.child(
                    v_flex()
                        .items_start()
                        .min_w_0()
                        .child(
                            div()
                                .max_w(px(117.))
                                .truncate()
                                .text_color(rgb(0xfff9ec))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name.to_owned()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0xb9cbbf))
                                .child("Identities & recovery"),
                        ),
                )
            })
            .disabled(self.busy.is_some())
            .on_click(cx.listener(|v, _, w, cx| v.navigate(Screen::Identity, w, cx)));
        let rail = sidebar.child(library).child(div().flex_1());
        rail.child(
            Button::new("sidebar-about")
                .debug_selector(|| "about-entry".into())
                .icon(IconName::Info)
                .custom(sidebar_button(false))
                .w_full()
                .h(px(37.))
                .mb_2()
                .when(!compact, |b| b.justify_start().px_3().label("About"))
                .tooltip("About Mooseoft Encrypter")
                .on_click(|_, w, cx| crate::about::open(w, cx)),
        )
        .child(div().h_px().mx_2().mb_2().bg(rgb(0x476052)))
        .child(account)
    }

    pub(crate) fn home_view(&self, cx: &Context<Self>) -> Div {
        let piped = self.has_piped_input();
        let well = v_flex()
            .id("desk-drop")
            .relative()
            .overflow_hidden()
            .justify_center()
            .h(px(180.))
            .px_6()
            .gap_2()
            .rounded_lg()
            .bg(rgb(0x264137))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_2().border_color(rgb(0xf3b171)))
            .child(
                embedded_art("forest.png")
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(81.))
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                v_flex()
                    .relative()
                    .items_start()
                    .gap_2()
                    .mb_5()
                    .child(
                        div()
                            .text_size(px(23.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xfff7e9))
                            .child(if piped {
                                "Standard input is ready"
                            } else {
                                "Drop files or folders here"
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                button(
                                    "choose-desk-file",
                                    if piped {
                                        "Use standard input"
                                    } else if cx.can_select_mixed_files_and_dirs() {
                                        "Choose files or folders…"
                                    } else {
                                        "Choose files…"
                                    },
                                )
                                .icon(if piped {
                                    IconName::SquareTerminal
                                } else {
                                    IconName::FolderOpen
                                })
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        if piped {
                                            v.navigate(Screen::File(Mode::Open), w, cx);
                                        } else {
                                            v.pick_inputs(false, w, cx);
                                        }
                                    },
                                )),
                            )
                            .when(!piped && !cx.can_select_mixed_files_and_dirs(), |row| {
                                row.child(button("choose-desk-folder", "Choose folders…").on_click(
                                    cx.listener(|v, _, w, cx| v.pick_inputs(true, w, cx)),
                                ))
                            }),
                    ),
            );
        let mut rows = v_flex()
            .w_full()
            .rounded_lg()
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PAPER))
            .overflow_hidden();
        let mac = cfg!(target_os = "macos");
        for (id, title, detail, key, icon, fg, bg, mode) in [
            (
                "protect",
                "Protect files and folders",
                "Save an encrypted copy for yourself.",
                if mac { "⌘N" } else { "Ctrl+N" },
                IconName::File,
                ORANGE,
                PEACH,
                Mode::Protect,
            ),
            (
                "share",
                "Share with colleagues",
                "Choose the people who can open your copy.",
                if mac { "⇧⌘N" } else { "Ctrl+Shift+N" },
                IconName::BookOpen,
                PINE,
                SAGE,
                Mode::Share,
            ),
            (
                "open",
                "Open a protected file",
                "Check who signed it before saving a copy.",
                if mac { "⌘O" } else { "Ctrl+O" },
                IconName::FolderOpen,
                0x405978,
                0xe6edf5,
                Mode::Open,
            ),
        ] {
            let action = Button::new(id)
                .ghost()
                .w_full()
                .h(px(64.))
                .px_4()
                .justify_start()
                .child(tile(icon, fg, bg))
                .child(
                    v_flex()
                        .min_w_0()
                        .items_start()
                        .pl_1()
                        .child(ink(title).text_base())
                        .child(note(detail)),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.navigate(Screen::File(mode), w, cx);
                    if mode == Mode::Open && !v.has_piped_input() {
                        v.pick_source(w, cx);
                    }
                }));
            rows = rows.child(
                div()
                    .relative()
                    .when(mode != Mode::Protect, |d| {
                        d.border_t_1().border_color(rgb(LINE))
                    })
                    .child(action)
                    .child(
                        div()
                            .absolute()
                            .right_3()
                            .top(px(23.))
                            .child(note(key).text_xs()),
                    ),
            );
        }
        let mut home = v_flex()
            .gap_4()
            .child(heading(
                "File desk",
                "Protect a document, prepare a copy to share, or open a delivery.",
            ))
            .child(well)
            .child(rows);
        if self.profile().is_none() {
            let has_profiles =
                !self.profiles.available.is_empty() || !self.profiles.unavailable.is_empty();
            if self.profiles.available.is_empty() && !self.profiles.unavailable.is_empty() {
                home = home.child(note("This folder contains identities this version couldn’t open. See Identities for details and recovery options."));
            }
            home = home.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        self.nav_button(
                            "desk-identity",
                            if has_profiles {
                                "Choose an identity…"
                            } else {
                                "Create identity"
                            },
                            if has_profiles {
                                Screen::Identity
                            } else {
                                Screen::Create
                            },
                            cx,
                        )
                        .icon(IconName::CircleUser),
                    )
                    .when(!has_profiles, |r| {
                        r.child(
                            self.nav_button(
                                "lost-devices",
                                "Restore from paper…",
                                Screen::Restore,
                                cx,
                            )
                            .ghost(),
                        )
                    }),
            );
        }
        home
    }
}
