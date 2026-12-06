use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{IconName, h_flex, v_flex};

impl Desktop {
    pub(crate) fn advanced_view(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let recovery = sheet()
            .min_w_0()
            .child(illustrated_header(
                "Paper recovery",
                "Use your 24 words to recover a file for a restored device or save an unencrypted copy.",
                art::RECOVERY_ART,
                0xeee0bf,
            ))
            .child(h_flex().flex_wrap().gap_2().p_4()
                .child(div().debug_selector(|| "archive".into()).child(
                    self.nav_button(
                        "archive",
                        if narrow { "Protected copy…" } else { "Recover protected copy…" },
                        Screen::File(Mode::Archive),
                        cx,
                    )
                    .primary()
                    .icon(art::LOCK)
                    .h(px(36.)),
                ))
                .child(div().debug_selector(|| "paper-export".into()).child(
                    button("paper-export", if narrow { "Unencrypted copy…" } else { "Recover unencrypted copy…" })
                        .icon(art::EXPORT)
                        .h(px(36.))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.navigate(Screen::File(Mode::Open), w, cx);
                            v.draft.key = KeySource::Paper;
                        })),
                )),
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
                "Paper recovery, company policy and disk space.",
            ))
            .child(recovery)
            .child(sheet().child(policy).child(disk))
    }
}
