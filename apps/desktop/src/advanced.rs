use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{IconName, h_flex, v_flex};

impl Desktop {
    pub(crate) fn advanced_view(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let tool = |illustration, tint, title: &'static str, description| {
            sheet()
                .min_w_0()
                .map(|card| {
                    if narrow {
                        card.w_full().flex_none()
                    } else {
                        card.w_auto().flex_1()
                    }
                })
                .child(
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .px_4()
                        .py_2()
                        .rounded_t(px(11.))
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .bg(linear_gradient(
                            110.,
                            linear_color_stop(rgb(tint).blend(rgba(0xffffff85)), 0.),
                            linear_color_stop(rgb(tint), 1.),
                        ))
                        .child(
                            ink(title)
                                .debug_selector(move || title.into())
                                .min_w_0()
                                .flex_1()
                                .text_xl(),
                        )
                        .child(illustration_image(
                            illustration,
                            if narrow { 64. } else { 96. },
                        )),
                )
                .child(
                    note(description)
                        .px_4()
                        .pt_3()
                        .when(!narrow, |v| v.flex_1()),
                )
        };
        let tool_actions = || {
            v_flex()
                .p_4()
                .gap_2()
                .when(narrow, |v| v.flex_row().flex_wrap())
        };
        let recovery = tool(
            art::RECOVERY_ART, 0xeee0bf,
            "Paper recovery",
            "Use your 24 words to recover a file for a restored device or save an unencrypted copy.",
        )
        .child(
            tool_actions()
                .child(
                    self.nav_button(
                        "archive",
                        if narrow { "Protected copy…" } else { "Recover protected copy…" },
                        Screen::File(Mode::Archive),
                        cx,
                    )
                    .primary()
                    .icon(art::LOCK)
                    .h(px(36.)),
                )
                .child(
                    button("paper-export", if narrow { "Unencrypted copy…" } else { "Recover unencrypted copy…" })
                        .icon(art::EXPORT)
                        .h(px(36.))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.navigate(Screen::File(Mode::Open), w, cx);
                            v.draft.key = KeySource::Paper;
                        })),
                ),
        );
        let age = tool(
            art::TERMINAL_ART,
            0xd8e5e9,
            "Plain age files",
            "Use age keys and recipients. The sender’s identity is unavailable.",
        )
        .child(
            tool_actions()
                .child(
                    self.nav_button(
                        "raw-open",
                        "Open age file…",
                        Screen::File(Mode::RawDecrypt),
                        cx,
                    )
                    .icon(IconName::FolderOpen)
                    .h(px(36.)),
                )
                .child(
                    self.nav_button(
                        "raw-protect",
                        "Encrypt age file…",
                        Screen::File(Mode::RawEncrypt),
                        cx,
                    )
                    .icon(art::LOCK)
                    .h(px(36.)),
                ),
        );
        let policy_detail = match self.profile() {
            Some(p) => match p.company_policy() {
                Some(policy) => format!(
                    "Required recovery recipient for new archives · {}",
                    policy.name
                ),
                None => "This identity has no company recovery policy installed.".into(),
            },
            None => "Choose an identity to view or install its recovery policy.".into(),
        };
        let policy = v_flex().p_4().child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .child(tile(IconName::Building2, GREEN, SAGE))
                .child(
                    v_flex()
                        .min_w(px(185.))
                        .flex_1()
                        .gap_1()
                        .child(ink("Company recovery").text_lg())
                        .child(note(policy_detail)),
                )
                .child(
                    self.nav_button(
                        "company-policy",
                        "Manage policy…",
                        Screen::CompanyPolicy,
                        cx,
                    )
                    .h(px(36.)),
                ),
        );
        let disk = h_flex().p_4().gap_3().border_t_1().border_color(rgb(LINE))
            .child(tile(IconName::Settings2, PINE, CREAM))
            .child(v_flex().min_w_0().flex_1().gap_1()
                .child(ink("Disk space").text_lg())
                .child(note("Mooseoft checks the temporary drive and your save location automatically before and during file operations.")));
        v_flex()
            .gap_4()
            .child(heading(
                "Advanced",
                "File recovery, age tools and disk space.",
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap_3()
                    .when(narrow, |v| v.flex_col())
                    .child(recovery)
                    .child(age),
            )
            .child(sheet().child(policy).child(disk))
    }
}
