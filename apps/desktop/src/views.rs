use crate::{
    CheckSelected, OpenProtected, PrepareShare, ProtectFile, SenderReport, ShowAbout, desktop::*,
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{ActiveTheme, scroll::ScrollableElement};
use gpui_component::{IconName, h_flex, spinner::Spinner, v_flex};
use std::path::PathBuf;

pub(crate) fn notification(id: impl Into<ElementId>, message: &str, role: Role) -> Div {
    let (icon, color, background) = if role == Role::Alert {
        (IconName::TriangleAlert, RED, 0xffeee8)
    } else {
        (IconName::Info, GREEN, 0xedf5ed)
    };
    h_flex()
        .gap_2()
        .p_3()
        .rounded_lg()
        .bg(rgb(background))
        .child(symbol(icon, color))
        .child(
            note(message.to_owned())
                .min_w_0()
                .flex_1()
                .text_color(rgb(color))
                .id(id)
                .role(role)
                .aria_label(message.to_owned())
                .test_support(),
        )
}

impl Desktop {
    pub fn nav_button(
        &self,
        id: &'static str,
        label: &'static str,
        to: Screen,
        cx: &Context<Self>,
    ) -> ActionButton {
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
                        .child(div().child(self.flow_setup(
                            "need-restore",
                            "Recover identity",
                            Screen::Restore,
                            cx,
                        )))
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
                    .leading(identicon(&id).size(px(22.)))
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
    ) -> ActionButton {
        button(id, label).on_click(cx.listener(move |v, _, _, cx| {
            // Setup in Contacts can already be part of a sharing draft.
            if matches!(v.screen, Screen::File(_) | Screen::ExportCard) {
                v.return_to.get_or_insert(v.screen);
            }
            v.clear_fields();
            v.error = None;
            v.screen = to;
            cx.notify();
        }))
    }
    pub(crate) fn fingerprint_reader(
        &self,
        label: &'static str,
        fingerprint: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        crate::device_code::reader(label, fingerprint, Some(identicon(fingerprint)), w, cx)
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
        let display = grouped(value);
        h_flex()
            .gap_2()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(CANVAS))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(ink(label).text_sm())
                    .child(
                        note(display)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs(),
                    ),
            )
            .child(Self::copy_public_value(label, "Copy", value, cx))
    }
    pub(crate) fn copy_public_value(
        label: &'static str,
        action: &'static str,
        value: &str,
        cx: &Context<Self>,
    ) -> ActionButton {
        let raw = value.to_owned();
        button(label, action)
            .ghost()
            .icon(IconName::Copy)
            .on_click(cx.listener(move |v, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()));
                v.info = Some(if label == "Device code" {
                    "Device code copied. Send it separately over a channel you already trust."
                        .into()
                } else {
                    format!("{label} copied.")
                });
                cx.notify();
            }))
    }
    fn done_view(&self, cx: &Context<Self>) -> Div {
        let Some(r) = &self.receipt else {
            return v_flex();
        };
        let mut outcome = v_flex().gap_2().px_5().py_3();
        let mut footer = sheet_footer();
        if let Some(path) = &r.path {
            let path = path.clone();
            outcome = outcome
                .child(ink("Saved location").text_sm())
                .child(note(path.display().to_string()));
            if r.recovery_identity.is_some() {
                footer = footer.child(
                    button("test-recovery", "Test my recovery copy")
                        .icon(IconName::BookOpen)
                        .on_click(cx.listener(|v, _, w, cx| v.start_recovery_test(w, cx))),
                );
            }
            let reveal = button("reveal", "Show in folder")
                .icon(IconName::FolderOpen)
                .on_click(move |_, _, cx| cx.reveal_path(&path));
            #[cfg(feature = "guest-candidate")]
            if r.guest.is_some() {
                outcome = outcome.child(reveal.focus_target(&self.guest_focus.attachment));
            } else {
                footer = footer.child(reveal);
            }
            #[cfg(not(feature = "guest-candidate"))]
            {
                footer = footer.child(reveal);
            }
        } else {
            outcome = outcome.child(note("Output written to standard output."));
        }
        #[cfg(feature = "guest-candidate")]
        if let Some(guest) = &r.guest {
            outcome = outcome.child(guest.controls(cx));
        }
        let card = sheet()
            .child(
                h_flex()
                    .gap_3()
                    .px_5()
                    .py_4()
                    .rounded_t(px(11.))
                    .bg(rgb(SAGE))
                    .child(tile(IconName::CircleCheck, GREEN, PAPER))
                    .child(
                        heading(r.title.clone(), r.message.clone())
                            .flex_1()
                            .min_w_0(),
                    ),
            )
            .child(outcome);
        #[cfg(feature = "guest-candidate")]
        if r.guest.is_some() {
            return card;
        }
        card.child(footer.child(self.nav_button("done", "Done", Screen::Home, cx).primary()))
    }
    pub(crate) fn drop_paths(&mut self, paths: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || !matches!(self.screen, Screen::Home | Screen::File(_)) {
            return;
        }
        if paths.is_empty() || self.draft.testing_recovery() {
            return;
        }
        if self.screen == Screen::Home {
            let open = matches!(paths, [p] if p.is_file() && p.extension().is_some_and(|s| {
                s.eq_ignore_ascii_case("moose")
                    || (cfg!(feature = "guest-candidate") && s.eq_ignore_ascii_case("mguest"))
            }));
            self.navigate(
                Screen::File(if open { Mode::Open } else { Mode::Protect }),
                w,
                cx,
            );
        }
        if self.draft.guest_share() {
            if let [file] = paths {
                self.selected_file(file.clone(), cx);
            } else {
                self.error = Some("Choose one file for a guest attachment.".into());
                cx.notify();
            }
        } else if matches!(self.mode, Mode::Protect | Mode::Share) {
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
            self.error = Some("Choose one encrypted file to decrypt.".into());
            cx.notify();
        }
    }
}
impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = w.viewport_size().width < px(790.);
        let narrow_workspace =
            w.viewport_size().width - crate::workspace::sidebar_width(compact) < px(710.);
        let content = if let Some(status) = self.busy {
            section().child(h_flex().gap_3().child(Spinner::new()).child(ink(status)))
        } else {
            match self.screen {
                Screen::Home => self.home_view(narrow_workspace, cx),
                Screen::File(_) => self.file_view(w, cx),
                Screen::Review => self.review_view(cx),
                Screen::ProtectCopy => self.protect_copy_view(w, cx),
                Screen::Done => self.done_view(cx),
                screen if screen.is_contacts() => self.people_view(w, cx),
                Screen::Identity | Screen::Exposed => self.identity_view(w, cx),
                Screen::Advanced => self.advanced_view(narrow_workspace, cx),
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
        if self.management.managed {
            page = page.child(notification(
                "managed-installation",
                &self.management.summary(),
                if self.management.ready {
                    Role::Status
                } else {
                    Role::Alert
                },
            ));
        }
        for (i, error) in self.profile_error.iter().chain(&self.error).enumerate() {
            page = page.child(notification(("error-text", i), error, Role::Alert));
        }
        if let Some(message) = &self.info {
            page = page.child(notification("info-text", message, Role::Status));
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
                    && !self.file_write_paused()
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
        let page = page.child(content);
        let guest_page = cfg!(feature = "guest-candidate")
            && (matches!(self.screen, Screen::File(Mode::Protect | Mode::Share))
                || self.draft.guest_share());
        let scrollable = if guest_page
            || matches!(
                self.screen,
                Screen::Identity
                    | Screen::Exposed
                    | Screen::ExportCard
                    | Screen::Verify
                    | Screen::RetireContact
                    | Screen::Backup
                    | Screen::Confirm
                    | Screen::CompanyPolicy
                    | Screen::IssuePolicy
                    | Screen::File(Mode::Open | Mode::Archive)
            ) {
            self.page_with_focus_scroll(page, w, cx).into_any_element()
        } else {
            div()
                .size_full()
                .child(page)
                .overflow_y_scrollbar()
                .into_any_element()
        };
        let document = v_flex().h_full().min_w_0().flex_1().child(
            div()
                .id(("page", self.screen_id()))
                .flex_1()
                .min_h_0()
                .child(scrollable),
        );
        // A guest receipt has two delivery steps and can be taller than the window.
        #[cfg(feature = "guest-candidate")]
        let document = document.when(self.busy.is_none() && self.has_guest_receipt(), |d| {
            d.child(
                sheet_footer().flex_none().child(
                    self.nav_button("done", "Done", Screen::Home, cx)
                        .primary()
                        .focus_target(&self.guest_focus.done),
                ),
            )
        });
        let workspace = shell.child(document.when(
            self.busy.is_none()
                && matches!(self.screen, Screen::File(_))
                && (!self.file_needs_profile() || self.profile().is_some()),
            |d| {
                d.child(
                    v_flex()
                        .w_full()
                        .flex_none()
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(PAPER))
                        .child(
                            self.file_actions(cx)
                                .w_full()
                                .max_w(px(950.))
                                .mx_auto()
                                .px_5()
                                .py_3(),
                        ),
                )
            },
        ));
        let frame = v_flex().size_full();
        #[cfg(target_os = "linux")]
        let frame = frame.when(
            !w.is_fullscreen() && matches!(w.window_decorations(), Decorations::Client { .. }),
            |f| {
                f.child(
                    gpui_component::TitleBar::new()
                        .bg(rgb(CANVAS))
                        .border_color(rgb(LINE))
                        .child(ink(crate::WINDOW_TITLE).text_sm()),
                )
            },
        );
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
        frame.child(div().flex_1().min_h_0().child(workspace))
    }
}
impl Desktop {
    // The standard scroll wrapper leaves GPUI's focus reveal requests unhandled.
    fn page_with_focus_scroll(&self, page: Div, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let scroll = w
            .use_keyed_state(("focus-scroll", self.screen_id()), cx, |_, _| {
                ScrollHandle::new()
            })
            .read(cx)
            .clone();
        let handle = scroll.clone();
        let page = page.on_children_prepainted(move |_, w, _| {
            let Some(target) = w.take_autoscroll() else {
                return;
            };
            let viewport = handle.bounds();
            // Anchor the controlling button when its revealed content (e.g.
            // a QR or large text) cannot fit together with it.
            let dy = if target.top() < viewport.top() || target.size.height > viewport.size.height {
                viewport.top() - target.top()
            } else if target.bottom() > viewport.bottom() {
                viewport.bottom() - target.bottom()
            } else {
                return;
            };
            handle.set_offset(handle.offset() + point(px(0.), dy));
            w.request_animation_frame();
        });
        let area = div()
            .id("focus-area")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&scroll)
            .child(page);
        div()
            .size_full()
            .relative()
            .child(gpui_base::ScrollBounce::new("focus-bounce", &scroll, area))
            .vertical_scrollbar(&scroll)
    }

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
