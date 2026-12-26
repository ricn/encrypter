use crate::{contacts::Person, desktop::Desktop, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{
    ActiveTheme, Disableable, IconName, Selectable,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Backspace, Input, InputEvent, InputState, Paste},
    v_flex,
};
use std::cell::Cell;

mod call;
pub(crate) mod camera;
mod owner;

pub(crate) use owner::owner_code;

const GROUPS: usize = 16;
const WIDTH: usize = 4;
const DIGITS: usize = GROUPS * WIDTH;

fn group_grid(w: &Window) -> Div {
    let columns = if w.viewport_size().width < px(980.) {
        4
    } else {
        8
    };
    div().grid().grid_cols(columns).gap_2()
}

fn group_number(i: usize, invalid: bool, cx: &App) -> Div {
    note(format!("{:02}", i + 1))
        .font_family(cx.theme().font_family.clone())
        .text_size(px(11.))
        .line_height(px(18.))
        .w(px(19.))
        .text_center()
        .rounded(px(4.))
        .bg(rgb(if invalid { 0xfbe0d8 } else { CREAM }))
        .text_color(rgb(if invalid { RED } else { MUTED }))
}

#[derive(Clone, Copy, PartialEq)]
enum ReadingTarget {
    Copy,
    Group(usize),
}

struct ReadingPosition {
    // Keep a single tab stop even when the owner clears the highlight.
    group: usize,
    highlighted: bool,
    header: FocusHandle,
    focus: [FocusHandle; GROUPS],
    revealed: Cell<Option<(ReadingTarget, Size<Pixels>)>>,
}

impl ReadingPosition {
    // Reveal once per focus change or resize, so manual scrolling still works.
    fn reveal_target(&self, w: &Window, cx: &App) -> Option<ReadingTarget> {
        let focused = if self.focus[self.group].is_focused(w) {
            Some(ReadingTarget::Group(self.group))
        } else if self.header.contains_focused(w, cx) {
            Some(ReadingTarget::Copy)
        } else {
            None
        };
        let target = focused.map(|control| (control, w.viewport_size()));
        if self.revealed.replace(target) == target {
            return None;
        }
        focused
    }

    fn focus_group(&mut self, group: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.group = group;
        self.focus[group].focus(w, cx);
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "left" => self.group.saturating_sub(1),
            "right" => (self.group + 1).min(GROUPS - 1),
            _ => return,
        };
        cx.stop_propagation();
        self.highlighted = true;
        self.focus_group(next, w, cx);
    }
}

/// Display a full public fingerprint or device code without touching verification input.
pub(crate) fn reader(
    label: &'static str,
    code: &str,
    icon: Option<Div>,
    w: &mut Window,
    cx: &mut Context<Desktop>,
) -> Div {
    // Each value keeps its own reading position until it changes or leaves the screen.
    let position = w.use_keyed_state(
        SharedString::from(format!("reader-{label}-{code}")),
        cx,
        |_, cx| ReadingPosition {
            group: 0,
            highlighted: false,
            header: cx.focus_handle(),
            focus: std::array::from_fn(|_| cx.focus_handle()),
            revealed: Cell::default(),
        },
    );
    let state = position.read(cx);
    let current = state.highlighted.then_some(state.group);
    let mut groups = group_grid(w)
        .gap_y_1()
        .on_key_down(w.listener_for(&position, ReadingPosition::on_key_down));
    let reveal = state.reveal_target(w, cx);
    if let Some(ReadingTarget::Group(i)) = reveal {
        groups = groups.on_children_prepainted(move |bounds, w, _| {
            w.request_autoscroll(bounds[i].dilate(px(8.)));
        });
    }
    for (i, digits) in grouped(code).split_ascii_whitespace().enumerate() {
        let highlighted = current == Some(i);
        let content = h_flex()
            .w_full()
            .gap_1()
            .child(
                group_number(i, false, cx)
                    .when(highlighted, |n| n.bg(rgb(PEACH)).text_color(rgb(PINE))),
            )
            .child(
                div()
                    .flex_1()
                    .text_center()
                    .text_size(px(16.))
                    .text_color(rgb(if highlighted { PAPER } else { INK }))
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(digits.to_owned()),
            );
        groups = groups.child(
            Button::new((label, i + 1))
                .track_focus(&state.focus[i])
                .tab_stop(i == state.group)
                .ghost()
                .w_full()
                .px_1()
                .selected(highlighted)
                .toggled(highlighted)
                .accessibility_label(format!("{label} group {} of {GROUPS}, {digits}", i + 1))
                .when(highlighted, |b| b.bg(rgb(PINE)))
                .focus(|style| crate::controls::focus_outline(style, 0x1b64b0))
                .child(content)
                .on_click(w.listener_for(&position, move |state, _, w, cx| {
                    state.highlighted = !highlighted;
                    state.focus_group(i, w, cx);
                })),
        );
    }
    let action = if label == "Device code" {
        "Copy device code"
    } else {
        "Copy fingerprint"
    };
    let help = match (label, current) {
        (_, Some(i)) => format!("{} of {GROUPS} · ← →", i + 1),
        ("Device code", _) if w.viewport_size().width >= px(980.) => {
            "Share separately over a trusted channel.".into()
        }
        ("Device code", _) => "Share separately".into(),
        ("Public fingerprint", _) if icon.is_none() && w.viewport_size().width >= px(980.) => {
            "Stays the same when you restore from paper.".into()
        }
        ("Public fingerprint", _) if icon.is_none() => "Paper restore".into(),
        _ if w.viewport_size().width >= px(740.) => "Click to mark a group.".into(),
        _ => String::new(),
    };
    v_flex()
        .gap_1()
        .when(reveal == Some(ReadingTarget::Copy), |reader| {
            reader.on_children_prepainted(|bounds, w, _| {
                w.request_autoscroll(bounds[0].dilate(px(8.)));
            })
        })
        .child(
            h_flex()
                .track_focus(&state.header)
                .gap_2()
                .children(icon)
                .child(ink(label).text_sm().flex_none())
                .child(note(help).text_xs().min_w_0().flex_1())
                .child(Desktop::copy_public_value(label, action, code, cx).tooltip(label)),
        )
        .child(groups)
}

enum Method {
    Entry,
    Call(call::Call),
    Scanning(camera::Scan),
}

pub(crate) struct DeviceCode {
    pub(crate) contact: String,
    method: Method,
    inputs: [Entity<InputState>; GROUPS],
    input_error: Option<&'static str>,
    reveal_feedback: bool,
}

impl DeviceCode {
    pub(crate) fn new(contact: &str, w: &mut Window, cx: &mut Context<Desktop>) -> Self {
        let inputs = std::array::from_fn(|i| {
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .autocorrect(false)
                    .placeholder("····")
                    .validate(|s, _| s.chars().count() <= WIDTH && !s.contains(char::is_whitespace))
            });
            cx.subscribe_in(&input, w, move |v, input, event, w, cx| {
                if let InputEvent::Change = event
                    && let Some(entry) = &mut v.device_code
                {
                    entry.input_error = None;
                    entry.reveal_feedback = true;
                    let group = input.read(cx);
                    if group.focus_handle(cx).is_focused(w)
                        && group.text().len() == WIDTH
                        && group.value().bytes().all(|b| b.is_ascii_hexdigit())
                        && let Some(next) = entry.inputs.get(i + 1)
                        && next.read(cx).text().len() == 0
                    {
                        next.read(cx).focus_handle(cx).focus(w, cx);
                    }
                    cx.notify();
                }
            })
            .detach();
            input
        });
        inputs[0].read(cx).focus_handle(cx).focus(w, cx);
        Self {
            contact: contact.to_owned(),
            method: Method::Entry,
            inputs,
            input_error: None,
            reveal_feedback: false,
        }
    }

    pub(crate) fn comparing(&self) -> bool {
        !matches!(self.method, Method::Entry)
    }

    fn check(&self, person: &Person, cx: &App) -> CodeStatus {
        if matches!(self.method, Method::Scanning(_)) {
            return CodeStatus::Incomplete(0);
        }
        if self.contact != person.id || person.retired {
            return CodeStatus::Retired;
        }
        if let Method::Call(call) = &self.method {
            return match call.completed() {
                Some(code) => Self::compare(person, code.to_owned()),
                None => CodeStatus::Incomplete(0),
            };
        }
        // A rejected paste or scan must not leave an old match ready to submit.
        if let Some(error) = self.input_error {
            return CodeStatus::InputError(error);
        }
        let mut digits = String::with_capacity(DIGITS);
        for (i, input) in self.inputs.iter().enumerate() {
            let group = input.read(cx).value();
            if !group.bytes().all(|b| b.is_ascii_hexdigit()) {
                return CodeStatus::InvalidGroup(i);
            }
            digits.push_str(&group);
        }
        let Ok(code) = mooseoft_app::parse_fingerprint(&digits) else {
            return CodeStatus::Incomplete(digits.len());
        };
        Self::compare(person, code)
    }

    fn compare(person: &Person, code: String) -> CodeStatus {
        if let Some((_, _, retired)) = person.branches.iter().find(|(_, head, _)| *head == code) {
            return if *retired {
                CodeStatus::Retired
            } else {
                CodeStatus::Matches(code)
            };
        }
        if code == person.id {
            return CodeStatus::Fingerprint;
        }
        CodeStatus::Different(differing_group(person, &code))
    }

    pub(crate) fn matching_code(&self, person: &Person, cx: &App) -> Option<String> {
        match self.check(person, cx) {
            CodeStatus::Matches(code) => Some(code),
            _ => None,
        }
    }

    // A whole-code paste or Clear replaces the entire entry. A shorter paste
    // into a specific box edits just those groups, e.g. one line of a code.
    fn fill(
        &mut self,
        slot: Option<usize>,
        digits: &str,
        w: &mut Window,
        cx: &mut Context<Desktop>,
    ) {
        let start = slot.unwrap_or(0);
        if digits.len() > (GROUPS - start) * WIDTH {
            self.input_error = Some(
                "Those digits won’t fit here. Paste the full code or choose an earlier group.",
            );
            cx.notify();
            return;
        }
        self.input_error = None;
        let mut last = start;
        for (offset, input) in self.inputs[start..].iter().enumerate() {
            let rest = digits.get(offset * WIDTH..).unwrap_or_default();
            if rest.is_empty() && slot.is_some() {
                break;
            }
            // Only validated ASCII hex reaches this point.
            let group = &rest[..rest.len().min(WIDTH)];
            input.update(cx, |s, cx| s.set_value(group.to_owned(), w, cx));
            if !group.is_empty() {
                last = start + offset;
            }
        }
        let focus = if !digits.is_empty()
            && digits.len().is_multiple_of(WIDTH)
            && let Some(next) = self.inputs.get(last + 1)
            && next.read(cx).text().len() == 0
        {
            next
        } else {
            &self.inputs[last]
        };
        focus.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }

    fn paste(&mut self, slot: Option<usize>, w: &mut Window, cx: &mut Context<Desktop>) {
        self.reveal_feedback = true;
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let digits: String = text
            .split_ascii_whitespace()
            .flat_map(str::chars)
            .take(DIGITS + 1)
            .collect();
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.input_error = Some("Paste the owner’s device code using only 0–9 and A–F.");
        } else if digits.len() > DIGITS {
            self.input_error = Some("That’s more than 64 digits. Copy just the device code.");
        } else {
            let slot = slot.filter(|_| digits.len() < DIGITS);
            return self.fill(slot, &digits, w, cx);
        }
        cx.notify();
    }

    fn group(&self, i: usize, invalid: bool, cx: &Context<Desktop>) -> impl IntoElement {
        let input = &self.inputs[i];
        let label = if invalid {
            "device-group-error"
        } else {
            "device-group-number"
        };
        div()
            .min_w_0()
            .id(("device-group", i + 1))
            .test_support()
            .when(invalid, |slot| {
                let input = input.clone();
                slot.on_click(move |_, w, cx| {
                    input.update(cx, |s, cx| s.select_all(w, cx));
                })
            })
            .capture_action(cx.listener(move |v, _: &Paste, w, cx| {
                cx.stop_propagation();
                if let Some(entry) = &mut v.device_code {
                    entry.paste(Some(i), w, cx);
                }
            }))
            .capture_action(cx.listener(move |v, _: &Backspace, w, cx| {
                if let Some(entry) = &v.device_code
                    && i > 0
                    && entry.inputs[i].read(cx).selected_range() == (0..0)
                {
                    cx.stop_propagation();
                    entry.inputs[i - 1].update(cx, |s, cx| {
                        s.focus(w, cx);
                        let text = s.value();
                        if let Some((start, _)) = text.char_indices().next_back() {
                            s.set_selected_range(start..text.len(), cx);
                            s.replace("", w, cx);
                        }
                    });
                }
            }))
            .child(
                Input::new(input)
                    .aria_label(format!("Device code group {} of {GROUPS}", i + 1))
                    .prefix(
                        group_number(i, invalid, cx)
                            .id((label, i + 1))
                            .test_support(),
                    )
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(16.))
                    .text_center()
                    .gap_1()
                    .px_1()
                    .when(invalid, |s| s.bg(rgb(0xfff3ef)).border_color(rgb(RED))),
            )
    }

    pub(crate) fn form(&mut self, person: &Person, w: &Window, cx: &Context<Desktop>) -> Div {
        let status = self.check(person, cx);
        let content = sheet().when(std::mem::take(&mut self.reveal_feedback), |form| {
            form.on_children_prepainted(|bounds, w, _| {
                if let Some(target) = bounds.iter().copied().reduce(|a, b| a.union(&b)) {
                    w.request_autoscroll(target);
                }
            })
        });
        if matches!(self.method, Method::Scanning(_)) {
            let cancel =
                button("cancel-scan", "Cancel scan").on_click(cx.listener(|v, _, _, cx| {
                    v.device_code = None;
                    cx.notify();
                }));
            return content.child(v_flex().p_4().gap_3()
                .child(ink("Scanning for a device code…"))
                .child(note("Point your camera at the QR on the owner’s screen. Scanning stops after 30 seconds. Review the match before confirming."))
                .child(actions().child(cancel)));
        }
        let content = if let Method::Call(call) = &self.method {
            let form = content.child(call.view(cx).p_4());
            if call.completed().is_none() {
                return form;
            }
            form
        } else {
            content.child(self.entry(person, &status, w, cx))
        };
        let label = if person.previously_confirmed && !person.conflict {
            "Reconfirm device"
        } else {
            "Verify contact"
        };
        content.child(
            sheet_footer()
                .child(div().min_w_0().flex_1().child(status.feedback()))
                .child(
                    button("verify", label)
                        .primary()
                        .icon(IconName::Check)
                        .disabled(!matches!(status, CodeStatus::Matches(_)))
                        .on_click(cx.listener(|v, event: &ClickEvent, w, cx| {
                            if event.click_count() == 1 {
                                v.verify(w, cx);
                            }
                        })),
                ),
        )
    }

    fn entry(
        &self,
        person: &Person,
        status: &CodeStatus,
        w: &Window,
        cx: &Context<Desktop>,
    ) -> Div {
        let invalid = match status {
            CodeStatus::InvalidGroup(i) | CodeStatus::Different(Some(i)) => Some(*i),
            _ => None,
        };
        let mut grid = group_grid(w);
        for i in 0..GROUPS {
            grid = grid.child(self.group(i, invalid == Some(i), cx));
        }
        let controls = h_flex()
            .gap_2()
            .flex_wrap()
            .child(ink("Device code").text_lg().flex_1())
            .child(
                button("clear-device-code", "Clear")
                    .ghost()
                    .disabled(matches!(status, CodeStatus::Incomplete(0)))
                    .on_click(cx.listener(|v, _, w, cx| {
                        if let Some(entry) = &mut v.device_code {
                            entry.fill(None, "", w, cx);
                        }
                    })),
            )
            .child(
                button("paste-device-code", "Paste code").on_click(cx.listener(|v, _, w, cx| {
                    if let Some(entry) = &mut v.device_code {
                        entry.paste(None, w, cx);
                    }
                })),
            );
        let mut methods = actions().justify_start().child(
            button("scan-qr", "Scan QR")
                .on_click(cx.listener(|v, _, w, cx| camera::start(v, w, cx))),
        );
        let eligible = person.branches.iter().filter(|(_, _, retired)| !retired);
        let multiple = eligible.clone().nth(1).is_some();
        for (i, (_, head, _)) in eligible.enumerate() {
            let head = head.clone();
            let label = if multiple {
                format!("Compare {}… on a call", grouped(&head[..12]))
            } else {
                "Compare on a call".into()
            };
            let id = if i == 0 {
                ElementId::from("compare-call")
            } else {
                ("compare-call", i).into()
            };
            methods = methods.child(button(id, label).on_click(cx.listener(move |v, _, w, cx| {
                if let Some(entry) = &mut v.device_code {
                    v.public_details = false;
                    entry.method = Method::Call(call::Call::new(head.clone(), w, cx));
                    entry.reveal_feedback = true;
                    cx.notify();
                }
            })));
        }
        v_flex().p_4().gap_2()
            .child(controls)
            .child(note("Get the device code from the owner’s active identity over a separate, trusted channel. Enter it below or use Paste code."))
            .child(methods)
            .child(grid)
    }
}

// Highlight one likely transcription error only for a complete code and a single
// eligible device. Never suggest digits or combine groups from different records.
fn differing_group(person: &Person, code: &str) -> Option<usize> {
    let mut eligible = person.branches.iter().filter(|(_, _, retired)| !retired);
    let (_, head, _) = eligible.next()?;
    if eligible.next().is_some() {
        return None;
    }
    let mut differing = code
        .as_bytes()
        .chunks(WIDTH)
        .zip(head.as_bytes().chunks(WIDTH))
        .enumerate()
        .filter(|(_, (a, b))| a != b);
    let (i, _) = differing.next()?;
    differing.next().is_none().then_some(i)
}

enum CodeStatus {
    Incomplete(usize),
    InputError(&'static str),
    InvalidGroup(usize),
    Fingerprint,
    Retired,
    Different(Option<usize>),
    Matches(String),
}

impl CodeStatus {
    fn feedback(&self) -> AnyElement {
        match self {
            Self::Incomplete(0) => note("Enter four digits per box (0–9, A–F).")
                .id("device-code-empty")
                .test_support()
                .into_any_element(),
            Self::Incomplete(count) => {
                note(format!("{count} of {DIGITS} digits · Use 0–9 and A–F")).into_any_element()
            }
            Self::InputError(error) => warning("device-code-error", *error),
            Self::InvalidGroup(i) => warning(
                "device-code-error",
                format!("Use only 0–9 and A–F in group {}.", i + 1),
            ),
            Self::Fingerprint => warning(
                "device-code-is-fingerprint",
                "That’s the public fingerprint. Ask for the device code in Identities.",
            ),
            Self::Retired => warning(
                "device-code-retired",
                "This device was retired. Ask the owner for a new card.",
            ),
            Self::Different(Some(i)) => warning(
                "fingerprints-differ",
                format!("Group {} differs. Check it with the owner.", i + 1),
            ),
            Self::Different(None) => warning(
                "fingerprints-differ",
                "Code differs. Ask for the owner’s current card.",
            ),
            Self::Matches(_) => h_flex()
                .gap_2()
                .id("fingerprints-match")
                .test_support()
                .child(symbol(IconName::CircleCheck, GREEN))
                .child(ink("Device code matches.").text_sm().text_color(rgb(GREEN)))
                .into_any_element(),
        }
    }
}

fn warning(id: &'static str, message: impl Into<SharedString>) -> AnyElement {
    h_flex()
        .id(id)
        .test_support()
        .gap_2()
        .child(symbol(IconName::TriangleAlert, RED))
        .child(note(message).min_w_0().flex_1().text_color(rgb(RED)))
        .into_any_element()
}
