use super::*;

const SET_SIZE: usize = 4;
pub(super) const SETS: usize = GROUPS / SET_SIZE;

pub(super) fn heading(set: usize) -> String {
    let start = set * SET_SIZE;
    format!(
        "Groups {}–{}  ·  Set {} of {SETS}",
        start + 1,
        start + SET_SIZE,
        set + 1
    )
}

pub(super) fn groups(code: &str, set: usize, answer: Option<&Entity<InputState>>, cx: &App) -> Div {
    let mut row = div().grid().grid_cols(SET_SIZE as u16).gap_2();
    for offset in 0..SET_SIZE {
        let i = set * SET_SIZE + offset;
        if offset == SET_SIZE - 1
            && let Some(input) = answer
        {
            row = row.child(
                Input::new(input)
                    .aria_label(format!("Enter group {} from the owner", i + 1))
                    .prefix(group_number(i, false, cx))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(16.))
                    .text_center()
                    .gap_1()
                    .px_1(),
            );
        } else {
            let digits = &code[i * WIDTH..(i + 1) * WIDTH];
            row = row.child(
                h_flex()
                    .gap_1()
                    .px_1()
                    .h(px(32.))
                    .rounded_md()
                    .bg(rgb(CREAM))
                    .id(("call-group", i + 1))
                    .test_support()
                    .aria_label(format!("Group {}, {digits}", i + 1))
                    .child(group_number(i, false, cx))
                    .child(
                        ink(digits.to_owned())
                            .font_family(cx.theme().mono_font_family.clone())
                            .mx_auto(),
                    ),
            );
        }
    }
    row
}

/// Comparison is bound to one complete membership. Never put digits from the
/// imported card in the entry fields or switch branches between sets.
pub(super) struct Call {
    head: String,
    set: usize,
    answer: Entity<InputState>,
    mismatch: bool,
}

impl Call {
    pub(super) fn new(head: String, w: &mut Window, cx: &mut Context<Desktop>) -> Self {
        let answer = cx.new(|cx| {
            InputState::new(w, cx)
                .autocorrect(false)
                .placeholder("····")
                .validate(|s, _| s.len() <= WIDTH && s.bytes().all(|b| b.is_ascii_hexdigit()))
        });
        cx.subscribe(&answer, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        answer.read(cx).focus_handle(cx).focus(w, cx);
        Self {
            head,
            set: 0,
            answer,
            mismatch: false,
        }
    }

    pub(super) fn completed(&self) -> Option<&str> {
        (self.set == SETS).then_some(&self.head)
    }

    fn advance(&mut self, confirm: bool, w: &mut Window, cx: &mut Context<Desktop>) {
        if self.set == SETS {
            return;
        }
        if confirm {
            let answer = self.answer.read(cx).value();
            if self.mismatch || answer.len() != WIDTH {
                return;
            }
            let end = (self.set + 1) * SET_SIZE * WIDTH;
            if !self.head[end - WIDTH..end].eq_ignore_ascii_case(&answer) {
                self.mismatch = true;
                cx.notify();
                return;
            }
            self.set += 1;
        }
        self.mismatch = false;
        self.answer.update(cx, |input, cx| {
            input.set_value("", w, cx);
            if self.set < SETS {
                input.focus(w, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn view(&self, cx: &Context<Desktop>) -> Div {
        let stop = button("stop-call", "Stop").on_click(cx.listener(|v, _, w, cx| {
            v.device_code = None;
            w.focus(&v.focus, cx);
            cx.notify();
        }));
        if self.set == SETS {
            return h_flex()
                .gap_2()
                .child(ink("Continue only if all 16 groups matched the owner’s code.").flex_1())
                .child(stop);
        }
        let action = |confirm| {
            cx.listener(move |v, _, w, cx| {
                if let Some(entry) = &mut v.device_code
                    && let Method::Call(call) = &mut entry.method
                {
                    call.advance(confirm, w, cx);
                    entry.reveal_feedback = true;
                }
            })
        };
        let last = (self.set + 1) * SET_SIZE;
        let directions = format!(
            "Ask the owner to read all four groups on a trusted call. Compare the first three and type group {last} as you hear it. Stop if anything differs."
        );
        let panel = v_flex()
            .gap_3()
            .child(ink(heading(self.set)).text_lg())
            .child(note(directions))
            .child(groups(&self.head, self.set, Some(&self.answer), cx));
        if self.mismatch {
            return panel
                .child(warning(
                    "call-mismatch",
                    "That group differs. Stop and check the owner’s current card.",
                ))
                .child(actions().child(stop));
        }
        // A second click on the last set must land away from the final
        // Verify button, even when scrolling keeps both footers at the bottom.
        let confirm = button("confirm-set", "All four match")
            .primary()
            .disabled(self.answer.read(cx).value().len() != WIDTH)
            .on_click(action(true));
        panel.child(
            actions().justify_between().child(confirm).child(
                actions()
                    .child(button("repeat-set", "Repeat set").on_click(action(false)))
                    .child(stop),
            ),
        )
    }
}
