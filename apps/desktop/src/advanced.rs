use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{IconName, button::*, h_flex, v_flex};

impl Desktop {
    pub(crate) fn advanced_view(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let tool = |icon, ink_color, tint, title, description| {
            section()
                .w_auto()
                .min_w_0()
                .flex_1()
                .rounded_xl()
                .p_4()
                .gap_3()
                .child(
                    h_flex()
                        .gap_3()
                        .child(tile(icon, ink_color, tint))
                        .child(ink(title).text_lg()),
                )
                .child(note(description).flex_1())
        };
        let tool_actions = || v_flex().gap_2().when(narrow, |v| v.flex_row().flex_wrap());
        let recovery = tool(
            IconName::BookOpen,
            GREEN,
            SAGE,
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
                    .h(px(36.))
                    .rounded(px(8.)),
                )
                .child(
                    button("paper-export", if narrow { "Unencrypted copy…" } else { "Recover unencrypted copy…" })
                        .h(px(36.))
                        .rounded(px(8.))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.navigate(Screen::File(Mode::Open), w, cx);
                            v.draft.key = KeySource::Paper;
                        })),
                ),
        );
        let age = tool(
            IconName::SquareTerminal,
            0x405978,
            0xe6edf5,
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
                    .h(px(36.))
                    .rounded(px(8.)),
                )
                .child(
                    self.nav_button(
                        "raw-protect",
                        "Encrypt age file…",
                        Screen::File(Mode::RawEncrypt),
                        cx,
                    )
                    .icon(IconName::File)
                    .h(px(36.))
                    .rounded(px(8.)),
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
        let policy = section().rounded_xl().p_4().child(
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
                    .h(px(36.))
                    .rounded(px(8.)),
                ),
        );
        v_flex()
            .gap_4()
            .child(heading(
                "Advanced",
                "File recovery, age tools and disk space.",
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .when(narrow, |v| v.flex_col())
                    .child(recovery)
                    .child(age),
            )
            .child(policy)
            .child(section().rounded_xl().p_4().child(h_flex().gap_3()
                .child(tile(IconName::Settings2, PINE, CREAM))
                .child(v_flex().min_w_0().flex_1().gap_1()
                    .child(ink("Disk space").text_lg())
                    .child(note("Mooseoft checks the temporary drive and your save location automatically before and during file operations.")))))
    }
}
