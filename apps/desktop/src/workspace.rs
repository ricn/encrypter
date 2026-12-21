use crate::{controls::focus_outline, desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Icon, IconName, button::*, h_flex, v_flex};

pub(crate) fn sidebar_width(compact: bool) -> Pixels {
    px(if compact { 76. } else { 196. })
}

impl Desktop {
    pub(crate) fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let sidebar_button = |id, selected| {
            let face = rgb(if selected { 0x3b584b } else { PINE });
            Button::new(id)
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(face.into())
                        .foreground(rgb(if selected { 0xfff9ec } else { 0xd4e1d7 }).into())
                        .hover(rgb(if selected { 0x426151 } else { 0x304b3e }).into())
                        .active(rgb(0x496453).into()),
                )
                .bg(face)
                .border_1()
                .border_color(if selected {
                    rgb(0x637b69).into()
                } else {
                    transparent_black()
                })
                .focus(|style| focus_outline(style, 0xa2cfff))
                .w_full()
        };
        let nav_item = |id, label: &'static str, icon: Icon, selected| {
            let foreground = if selected { 0xfff9ec } else { 0xd4e1d7 };
            let content = h_flex()
                .gap(px(11.))
                .text_size(px(14.))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(foreground))
                .child(icon.size(px(18.)).text_color(rgb(if selected {
                    MARK_ON_PINE
                } else {
                    0xb9cbbf
                })))
                .when(!compact, |row| row.w_full().child(label));
            sidebar_button(id, selected)
                .accessibility_label(label)
                .h(px(38.))
                .rounded(px(8.))
                .when(!compact, |b| b.justify_start().px_3())
                .child(content)
                .tooltip(label)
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
        let mut library = v_flex().w_full().pt_5().when(compact, |v| v.pt_3()).gap_1();
        for (id, label, icon, to, selected) in [
            (
                "nav-home",
                "File desk",
                Icon::new(art::FILE_DESK),
                Screen::Home,
                matches!(
                    self.screen,
                    Screen::Home
                        | Screen::File(_)
                        | Screen::Review
                        | Screen::ProtectCopy
                        | Screen::Done
                ),
            ),
            (
                "nav-people",
                "Contacts",
                Icon::new(art::CONTACTS),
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
                Icon::new(IconName::Settings2),
                Screen::Advanced,
                matches!(
                    self.screen,
                    Screen::Advanced | Screen::CompanyPolicy | Screen::IssuePolicy
                ),
            ),
        ] {
            let item = nav_item(id, label, icon, selected)
                .when(self.busy.is_some(), |b| b.opacity(0.55))
                .disabled(self.busy.is_some())
                .on_click(cx.listener(move |v, _, w, cx| v.navigate(to, w, cx)));
            library = library.child(h_flex().w_full().relative().child(item.flex_1()).when(
                selected,
                |row| {
                    row.child(
                        div()
                            .absolute()
                            .left(px(1.))
                            .top(px(12.))
                            .w(px(3.))
                            .h(px(14.))
                            .rounded_full()
                            .bg(rgb(MARK_ON_PINE)),
                    )
                },
            ));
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
                | Screen::Exposed
                | Screen::Create
                | Screen::Restore
                | Screen::Backup
                | Screen::Confirm
        );
        // Keep the full identity and recovery tools reachable even on a new installation.
        let account = sidebar_button("sidebar-identity", identity_selected)
            .h(px(51.))
            .accessibility_label("Identities and recovery")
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
                        .flex_1()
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
            .when(self.busy.is_some(), |b| b.opacity(0.55))
            .disabled(self.busy.is_some())
            .on_click(cx.listener(|v, _, w, cx| v.navigate(Screen::Identity, w, cx)));
        let rail = sidebar.child(library).child(div().flex_1());
        rail.child(
            nav_item("sidebar-about", "About", Icon::new(IconName::Info), false)
                .tooltip("About Mooseoft Encrypter")
                .mb_2()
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
                    "Create or recover an identity to encrypt and share files.",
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
                    .child(self.nav_button("desk-identity", action, Screen::Identity, cx)),
            );
        }
        desk
    }

    fn desk_tasks(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let mut tasks = div().flex().gap_3().when(narrow, |d| d.flex_col().gap_2());
        for (id, mode, title, summary, keys, art, accent, tint) in [
            (
                "desk-protect",
                Mode::Protect,
                "Encrypt",
                if self.management.managed
                    || self.profile().and_then(|p| p.company_policy()).is_some()
                {
                    "Encrypt for you and company recovery."
                } else {
                    "Save an encrypted copy for yourself."
                },
                if cfg!(target_os = "macos") {
                    "⌘N"
                } else {
                    "Ctrl+N"
                },
                art::PROTECT_ART,
                0x92401d,
                0xf3ddc4,
            ),
            (
                "desk-share",
                Mode::Share,
                "Share",
                "Choose which contacts can decrypt a copy.",
                if cfg!(target_os = "macos") {
                    "⇧⌘N"
                } else {
                    "Ctrl+Shift+N"
                },
                art::SHARE_ART,
                GREEN,
                0xdbe7d7,
            ),
            (
                "desk-open",
                Mode::Open,
                "Decrypt",
                "Check the sender before saving a copy.",
                if cfg!(target_os = "macos") {
                    "⌘O"
                } else {
                    "Ctrl+O"
                },
                art::OPEN_ART,
                0x405978,
                0xdae6ec,
            ),
        ] {
            let shortcut = note(keys)
                .text_size(px(11.))
                .line_height(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .px_1p5()
                .rounded(px(5.))
                .text_color(rgb(accent))
                .border_1()
                .border_color(rgba(0x28392b26))
                .bg(rgba(0xfffefd9e));
            let picture = div()
                .flex()
                .relative()
                .items_center()
                .justify_center()
                .flex_none()
                .bg(linear_gradient(
                    120.,
                    linear_color_stop(rgb(tint), 0.),
                    linear_color_stop(rgb(tint).blend(rgba(0xffffff85)), 1.),
                ))
                .child(
                    img(art.path)
                        .w(px(if narrow { 49. } else { 106. }))
                        .h(px(if narrow { 39. } else { 84. })),
                );
            let title_row = h_flex()
                .justify_between()
                .child(
                    ink(title)
                        .text_size(px(if narrow { 17. } else { 22. }))
                        .line_height(px(if narrow { 20. } else { 27. })),
                )
                .when(!narrow, |r| {
                    r.child(symbol(IconName::ArrowRight, accent).size(px(16.)))
                });
            let copy = v_flex()
                .min_w_0()
                .gap_1()
                .child(title_row)
                .child(note(summary).line_height(px(if narrow { 18. } else { 20. })));
            let card = div()
                .id(id)
                .test_support()
                .focusable()
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .min_w_0()
                .rounded_xl()
                .overflow_hidden()
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(PAPER))
                .shadow_xs()
                .hover(move |d| d.border_color(rgb(accent)).shadow_sm())
                .active(move |d| d.bg(rgb(tint)).shadow_none())
                .focus(|style| focus_outline(style, 0x1b64b0))
                .drag_over::<ExternalPaths>(move |d, _, _, _| {
                    d.bg(rgb(tint)).border_color(rgb(accent)).border_2()
                })
                .on_click(cx.listener(move |v, _, w, cx| v.start_file_task(mode, w, cx)))
                .on_drop(cx.listener(move |v, paths: &ExternalPaths, w, cx| {
                    v.start_desk_selection(mode, paths.paths(), w, cx);
                }));
            tasks = tasks.child(if narrow {
                card.items_center()
                    .px_3()
                    .py_2()
                    .gap_3()
                    .child(picture.rounded(px(7.)).w(px(52.)).h(px(40.)))
                    .child(copy.flex_1())
                    .child(shortcut)
            } else {
                card.flex_1()
                    .flex_col()
                    .child(
                        picture
                            .rounded_t(px(11.))
                            .h(px(104.))
                            .border_b_1()
                            .border_color(rgba(0x35402d1c))
                            .child(div().absolute().top_2().right_2().child(shortcut)),
                    )
                    .child(copy.px_4().py_3())
            });
        }
        tasks
    }

    fn desk_input(&self, narrow: bool, cx: &Context<Self>) -> impl IntoElement {
        let piped = self.has_piped_input();
        let (icon, title, detail) = if piped {
            (
                Icon::new(IconName::SquareTerminal),
                "Standard input is ready",
                "Decrypt the file supplied by the calling program.",
            )
        } else {
            (
                Icon::new(art::IMPORT),
                "Drop files or folders here",
                "Drop a .moose file to decrypt it and review the sender. Other files start an encrypted copy.",
            )
        };
        let choose = button(
            "choose-desk-file",
            if piped && narrow {
                "Decrypt input"
            } else if piped {
                "Decrypt standard input"
            } else if narrow && cx.can_select_mixed_files_and_dirs() {
                "Browse…"
            } else if cx.can_select_mixed_files_and_dirs() {
                "Browse files and folders…"
            } else {
                "Browse files…"
            },
        )
        .icon(if piped {
            IconName::ArrowRight
        } else {
            IconName::FolderOpen
        })
        .primary()
        .h(px(36.))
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
                        .icon(IconName::Folder)
                        .h(px(36.))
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
            .test_support()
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
