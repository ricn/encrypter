use crate::{desktop::Desktop, ui::*};
use anyhow::{Result, bail};
use bip39::{Language, Mnemonic};
use gpui::{prelude::*, *};
use gpui_component::{
    h_flex,
    input::{Input, InputEvent, InputState, Paste},
    v_flex,
};
use zeroize::Zeroizing;

const WORDS: usize = 24;

struct EntryIssue {
    position: Option<usize>,
    message: String,
}

pub(crate) struct RecoveryWords {
    pub(crate) inputs: [Entity<InputState>; WORDS],
    revealed: bool,
    issue: Option<EntryIssue>,
}

impl Desktop {
    pub(crate) fn recovery_words(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<RecoveryWords> {
        self.paper
            .get_or_insert_with(|| cx.new(|cx| RecoveryWords::new(w, cx)))
            .clone()
    }
}

impl RecoveryWords {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let inputs = std::array::from_fn(|i| {
            let input = cx.new(|cx| InputState::new(w, cx).masked(true));
            cx.subscribe(&input, move |entry, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    if entry
                        .issue
                        .as_ref()
                        .is_some_and(|issue| issue.position.is_none_or(|index| index == i))
                    {
                        entry.issue = None;
                    }
                    cx.notify();
                }
            })
            .detach();
            input
        });
        Self {
            inputs,
            revealed: false,
            issue: None,
        }
    }

    fn problem(
        &mut self,
        i: Option<usize>,
        message: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.issue = Some(EntryIssue {
            position: i,
            message,
        });
        if let Some(i) = i {
            self.inputs[i].read(cx).focus_handle(cx).focus(w, cx);
        }
        cx.notify();
    }

    /// Keep a bad paste from overwriting any of the existing entries.
    fn distribute(
        &mut self,
        i: usize,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let text = text.trim();
        let text = match text.split_once(':') {
            Some(("v1", words)) if i == 0 => words,
            Some(("v1", _)) => bail!("Paste a versioned backup into word 1."),
            Some(_) => bail!("Check the version on your paper. This form accepts v1 backups."),
            None => text,
        };
        let words = text.split_whitespace();
        let count = words.clone().count();
        if count == 0 {
            bail!("There are no words to paste.");
        }
        if count > WORDS {
            bail!("The pasted text contains {count} words. A recovery backup has 24.");
        }
        if count > WORDS - i {
            bail!("Those words won’t fit here. Paste a 24-word backup into word 1.");
        }
        for (input, word) in self.inputs[i..].iter().zip(words) {
            input.update(cx, |s, cx| s.set_value(word.to_owned(), w, cx));
        }
        self.issue = None;
        self.inputs[(i + count).min(WORDS - 1)]
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        cx.notify();
        Ok(())
    }

    pub(crate) fn phrase(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<Mnemonic> {
        // A rejected paste must be corrected before an older entry can be submitted.
        if let Some(issue) = &self.issue {
            if let Some(i) = issue.position {
                self.inputs[i].read(cx).focus_handle(cx).focus(w, cx);
            }
            return None;
        }
        let mut phrase = Zeroizing::new(String::with_capacity(WORDS * 9));
        for i in 0..WORDS {
            let mut word = Zeroizing::new(self.inputs[i].read(cx).text().to_string());
            word.make_ascii_lowercase();
            let issue = if word.is_empty() {
                Some(format!("Enter word {} from your paper backup.", i + 1))
            } else if Language::English.find_word(&word).is_none() {
                Some(format!(
                    "Check the spelling of word {} on your paper backup.",
                    i + 1
                ))
            } else {
                None
            };
            if let Some(message) = issue {
                self.problem(Some(i), message, w, cx);
                return None;
            }
            if i > 0 {
                phrase.push(' ');
            }
            phrase.push_str(&word);
        }
        match mooseoft_app::parse_phrase(&phrase) {
            Ok(words) => Some(words),
            Err(_) => {
                self.problem(None, "These 24 words don’t form a valid backup. Check each word and its position against your paper.".into(), w, cx);
                None
            }
        }
    }
}

impl Render for RecoveryWords {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = if w.viewport_size().width < px(740.) {
            3
        } else {
            4
        };
        let filled = self
            .inputs
            .iter()
            .filter(|s| s.read(cx).text().len() > 0)
            .count();
        let mut grid = div().grid().grid_cols(columns).gap_2();
        for (i, input) in self.inputs.iter().enumerate() {
            let invalid = self
                .issue
                .as_ref()
                .is_some_and(|issue| issue.position == Some(i));
            let number = note(format!("{:02}", i + 1))
                .text_xs()
                .text_color(rgb(if invalid { RED } else { MUTED }));
            let slot = div()
                .min_w_0()
                .debug_selector(move || format!("recovery-word-{}", i + 1))
                .capture_action(cx.listener(move |entry, _: &Paste, w, cx| {
                    let Some(text) = cx
                        .read_from_clipboard()
                        .and_then(|item| item.text())
                        .map(Zeroizing::new)
                    else {
                        return;
                    };
                    // Preserve native selection and caret behavior for a single word.
                    if !text.contains(char::is_whitespace) && !text.contains(':') {
                        cx.propagate();
                        return;
                    }
                    cx.stop_propagation();
                    if let Err(e) = entry.distribute(i, &text, w, cx) {
                        entry.problem(Some(i), e.to_string(), w, cx);
                    }
                }))
                .child(
                    Input::new(input)
                        .prefix(number)
                        .when(invalid, |s| s.border_color(rgb(RED))),
                );
            grid = grid.child(slot);
        }
        let visibility = if self.revealed {
            "Hide words"
        } else {
            "Show words"
        };
        let header = h_flex()
            .gap_2()
            .child(ink("Recovery words"))
            .child(note(format!("{filled} of {WORDS} entered")).text_xs())
            .child(div().flex_1())
            .child(
                button("word-visibility", visibility)
                    .ghost()
                    .debug_selector(|| "toggle-recovery-words".into())
                    .on_click(cx.listener(|entry, _, w, cx| {
                        entry.revealed = !entry.revealed;
                        for input in &entry.inputs {
                            input.update(cx, |s, cx| s.set_masked(!entry.revealed, w, cx));
                        }
                        cx.notify();
                    })),
            );
        let instructions = note(
            "Type one word per box in the order on your paper. Use Tab to move ahead. You can also paste all 24 into box 1, separated by spaces or line breaks.",
        );
        private_inputs(
            v_flex()
                .gap_2()
                .child(header)
                .child(instructions)
                .child(grid)
                .when_some(self.issue.as_ref(), |v, issue| {
                    v.child(
                        note(issue.message.clone())
                            .text_color(rgb(RED))
                            .debug_selector(|| "recovery-word-error".into()),
                    )
                }),
        )
    }
}
