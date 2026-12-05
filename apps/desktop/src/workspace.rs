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
        let name = v_flex()
            .when(compact, |name| name.items_center())
            .child(
                div()
                    .text_size(px(if compact { 12.5 } else { 22. }))
                    .line_height(px(if compact { 15. } else { 24. }))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xfff5df))
                    .child("Mooseoft"),
            )
            .child(
                div()
                    .text_size(px(if compact { 12. } else { 15. }))
                    .line_height(px(if compact { 14. } else { 18. }))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(0xd4e1d7))
                    .child("Encrypter"),
            );
        let brand = h_flex()
            .flex_none()
            .gap_2()
            .px_2()
            .h(px(52.))
            .when(compact, |b| {
                b.flex_col().justify_center().gap_0().px_0().h(px(62.))
            })
            .child(mooseoft_mark(if compact { 30. } else { 40. }, MARK_ON_PINE))
            .child(name);
        sidebar = sidebar.child(brand);
        let mut library = v_flex().pt_5().when(compact, |v| v.pt_3()).gap_1();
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
                    Screen::People
                        | Screen::Verify
                        | Screen::RetireContact
                        | Screen::ImportCard
                        | Screen::ExportCard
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

    pub(crate) fn home_view(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let piped = self.has_piped_input();
        let mut desk = v_flex().gap_4().when(narrow, |d| d.gap_3()).child(heading(
            "File desk",
            if piped {
                "Choose how to use the incoming data."
            } else {
                "Choose a task, or drop files directly onto one."
            },
        ));
        desk = desk
            .child(self.desk_tasks(narrow, cx))
            .child(self.desk_input(narrow, cx));
        if self.profile().is_none() {
            let (message, action) = if self.empty_profile_folder() {
                (
                    "Create or recover an identity to protect and share files.",
                    "Set up identity",
                )
            } else if self.profiles.available.is_empty() {
                (
                    "Review your local profiles to choose a usable identity.",
                    "Review profiles",
                )
            } else {
                (
                    "Choose the identity you want to use for these files.",
                    "Choose identity",
                )
            };
            desk = desk.child(
                section()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(symbol(IconName::CircleUser, GREEN))
                    .child(note(message).min_w_0().flex_1())
                    .child(
                        self.nav_button("desk-identity", action, Screen::Identity, cx)
                            .rounded(px(8.)),
                    ),
            );
        }
        desk
    }

    fn desk_tasks(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let mut tasks = div().flex().gap_3().when(narrow, |d| d.flex_col().gap_2());
        for (id, mode, title, summary, keys, icon, accent, tint) in [
            (
                "desk-protect",
                Mode::Protect,
                "Protect",
                "Save an encrypted copy for yourself.",
                if cfg!(target_os = "macos") {
                    "⌘N"
                } else {
                    "Ctrl+N"
                },
                IconName::File,
                ORANGE,
                PEACH,
            ),
            (
                "desk-share",
                Mode::Share,
                "Share",
                "Choose which contacts can open a copy.",
                if cfg!(target_os = "macos") {
                    "⇧⌘N"
                } else {
                    "Ctrl+Shift+N"
                },
                IconName::BookOpen,
                GREEN,
                SAGE,
            ),
            (
                "desk-open",
                Mode::Open,
                "Open",
                "Check the sender before saving a copy.",
                if cfg!(target_os = "macos") {
                    "⌘O"
                } else {
                    "Ctrl+O"
                },
                IconName::FolderOpen,
                0x405978,
                0xe6edf5,
            ),
        ] {
            let shortcut = note(keys)
                .text_xs()
                .px_1p5()
                .py_0p5()
                .rounded_md()
                .bg(rgb(CANVAS))
                .border_1()
                .border_color(rgb(LINE));
            let icon = tile(icon, accent, tint);
            let name = ink(title)
                .text_size(px(if narrow { 17. } else { 23. }))
                .when(narrow, |d| d.line_height(px(20.)));
            let copy = v_flex()
                .min_w_0()
                .gap_1()
                .child(name)
                .child(note(summary).when(narrow, |d| d.line_height(px(18.))));
            let card = div()
                .id(id)
                .debug_selector(move || id.into())
                .focusable()
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .min_w_0()
                .gap_3()
                .rounded_xl()
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(PAPER))
                .shadow_xs()
                .hover(move |d| d.border_color(rgb(accent)).bg(rgb(0xfafaf5)))
                .active(move |d| d.bg(rgb(tint)))
                .focus(|d| d.border_color(rgb(0x1b64b0)).border_2())
                .drag_over::<ExternalPaths>(move |d, _, _, _| {
                    d.bg(rgb(tint)).border_color(rgb(accent)).border_2()
                })
                .on_click(cx.listener(move |v, _, w, cx| v.start_file_task(mode, w, cx)))
                .on_drop(cx.listener(move |v, paths: &ExternalPaths, w, cx| {
                    v.start_desk_selection(mode, paths.paths(), w, cx);
                }));
            tasks = tasks.child(if narrow {
                card.items_center()
                    .px_4()
                    .py_2()
                    .child(icon)
                    .child(copy.flex_1())
                    .child(shortcut)
            } else {
                card.flex_1()
                    .flex_col()
                    .justify_between()
                    .p_4()
                    .min_h(px(155.))
                    .child(h_flex().justify_between().child(icon).child(shortcut))
                    .child(copy)
            });
        }
        tasks
    }

    fn desk_input(&self, narrow: bool, cx: &Context<Self>) -> Stateful<Div> {
        let piped = self.has_piped_input();
        let (icon, title, detail) = if piped {
            (
                IconName::SquareTerminal,
                "Standard input is ready",
                "Open the protected file supplied by the calling program.",
            )
        } else {
            (
                IconName::Inbox,
                "Drop files or folders here",
                "A protected file opens for review. Other files start a personal copy.",
            )
        };
        let choose = button(
            "choose-desk-file",
            if piped && narrow {
                "Open input"
            } else if piped {
                "Open standard input"
            } else if narrow && cx.can_select_mixed_files_and_dirs() {
                "Browse…"
            } else if cx.can_select_mixed_files_and_dirs() {
                "Browse files and folders…"
            } else {
                "Browse files…"
            },
        )
        .debug_selector(|| "desk-browse".into())
        .icon(if piped {
            IconName::ArrowRight
        } else {
            IconName::FolderOpen
        })
        .primary()
        .h(px(36.))
        .rounded(px(8.))
        .px_4()
        .on_click(cx.listener(move |v, _, w, cx| {
            if piped {
                v.start_file_task(Mode::Open, w, cx);
            } else {
                v.pick_inputs(false, w, cx);
            }
        }));
        let browse = h_flex()
            .gap_2()
            .flex_wrap()
            .justify_center()
            .child(choose)
            .when(!piped && !cx.can_select_mixed_files_and_dirs(), |row| {
                row.child(
                    button("choose-desk-folder", "Browse folders…")
                        .h(px(36.))
                        .rounded(px(8.))
                        .on_click(cx.listener(|v, _, w, cx| v.pick_inputs(true, w, cx))),
                )
            });
        let text = v_flex()
            .min_w_0()
            .gap_1()
            .child(
                ink(title)
                    .text_lg()
                    .when(narrow, |d| d.line_height(px(22.))),
            )
            .child(note(detail).when(narrow, |d| d.line_height(px(18.))));
        let drop = div()
            .id("desk-drop")
            .debug_selector(|| "desk-drop".into())
            .flex()
            .items_center()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_dashed()
            .border_color(rgb(0x9aaa9e))
            .bg(rgb(0xf1f5ef))
            .drag_over::<ExternalPaths>(|d, _, _, _| {
                d.bg(rgb(SAGE)).border_color(rgb(GREEN)).border_2()
            });
        let drop_icon = symbol(icon, GREEN).size(px(26.));
        if narrow {
            drop.p_3()
                .flex_wrap()
                .child(drop_icon)
                .child(text.flex_1().min_w(px(190.)))
                .child(browse)
        } else {
            drop.flex_col()
                .justify_center()
                .px_4()
                .py_5()
                .child(drop_icon)
                .child(text.items_center().text_center())
                .child(browse)
        }
    }
}
