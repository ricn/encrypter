use crate::{desktop::*, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, IconName,
    button::*,
    h_flex,
    input::{Input, InputEvent},
    v_flex,
};

const STORAGE_UNITS: [(&str, u64); 9] = [
    ("TiB", 1 << 40),
    ("TB", 1_000_000_000_000),
    ("GiB", 1 << 30),
    ("GB", 1_000_000_000),
    ("MiB", 1 << 20),
    ("MB", 1_000_000),
    ("KiB", 1 << 10),
    ("kB", 1_000),
    ("B", 1),
];

fn storage_quantity(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    let (unit, multiplier) = STORAGE_UNITS
        .iter()
        .find(|(_, n)| bytes.is_multiple_of(*n))
        .unwrap();
    format!("{} {unit}", bytes / multiplier)
}

fn parse_quantity(value: &str) -> Option<u64> {
    let value = value.trim();
    let (number, unit) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(value.len()),
    );
    let number: u64 = number.parse().ok()?;
    let unit = unit.trim();
    if unit.is_empty() {
        return Some(number);
    }
    let (_, multiplier) = STORAGE_UNITS
        .iter()
        .find(|(name, _)| unit.eq_ignore_ascii_case(name))?;
    number.checked_mul(*multiplier)
}

impl Desktop {
    pub(crate) fn advanced_view(
        &mut self,
        narrow: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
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
                "File recovery, age tools and local settings.",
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
            .child(self.storage_setting(w, cx))
    }

    fn storage_setting(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let new = !self.fields.contains_key("limit");
        let input = self.input("limit", "e.g. 2 GiB", false, w, cx);
        if new {
            cx.subscribe_in(&input, w, |v, _, event, w, cx| match event {
                InputEvent::PressEnter { .. } => v.apply_storage_limit(w, cx),
                InputEvent::Change => cx.notify(),
                _ => (),
            })
            .detach();
        }
        let value = input.read(cx).value();
        let limit = parse_quantity(&value);
        let invalid = !value.trim().is_empty() && limit.is_none();
        let current = storage_quantity(self.limit);
        section()
            .rounded_xl()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(tile(IconName::Settings2, PINE, CREAM))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(ink("Temporary storage").text_lg())
                            .child(note(format!(
                                "This window can use up to {current} to check one file."
                            ))),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(ink("New limit").text_sm())
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(div().w(px(200.)).child(Input::new(&input)))
                            .child(
                                button("apply-limit", "Apply limit")
                                    .debug_selector(|| "apply-storage-limit".into())
                                    .h(px(34.))
                                    .rounded(px(8.))
                                    .disabled(limit.is_none() || limit == Some(self.limit))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.apply_storage_limit(w, cx)),
                                    ),
                            ),
                    )
                    .child(
                        note(if invalid {
                            "Enter a valid whole amount, such as 512 MB or 2 GiB."
                        } else {
                            "Use MB or GiB, or enter an exact number of bytes."
                        })
                        .text_xs()
                        .when(invalid, |text| text.text_color(rgb(RED))),
                    ),
            )
    }

    fn apply_storage_limit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(limit) = parse_quantity(&self.value("limit", cx)) {
            self.limit = limit;
            if let Some(input) = self.fields.get("limit") {
                input.update(cx, |input, cx| input.set_value("", w, cx));
            }
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_quantity, storage_quantity};
    #[test]
    fn storage_limits_preserve_exact_byte_counts() {
        for bytes in [0, 1, 1500, 1 << 20, 1 << 30, u64::MAX] {
            assert_eq!(parse_quantity(&storage_quantity(bytes)), Some(bytes));
        }
        assert_eq!(parse_quantity(" 512 mib "), Some(512 << 20));
        assert_eq!(parse_quantity("2 GB"), Some(2_000_000_000));
        assert_eq!(storage_quantity(2_000_000_000), "2 GB");
        assert_eq!(parse_quantity("2GiB"), Some(2 << 30));
        assert_eq!(parse_quantity("1073741824"), Some(1 << 30));
        for input in ["", "-1", "3.5 GiB", "1 XB", "18446744073709551615 KiB"] {
            assert_eq!(parse_quantity(input), None);
        }
    }
}
