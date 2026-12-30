//! Two independent messages, available only while the published receipt is open.
use crate::{desktop::Desktop, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{
    ActiveTheme, h_flex,
    input::{IndentInline, OutdentInline, Textarea, TextareaState},
    v_flex,
};
use mooseoft_app::guest::GuestKey;

// The public sample cannot read attachments. Change this together with the
// reader guidance only after the actual HTTPS origin has been approved.
const READER: &str = "http://127.0.0.1:8765/";
const INSTRUCTIONS: &str = "Save the attached .mguest file. Open the Mooseoft guest reader and choose the saved file. I’ll send the key separately in our usual private chat. No account or app needed.";

#[derive(Clone, Copy, PartialEq)]
pub enum GuestDisplay {
    Text,
    Qr,
}

#[derive(Clone, Copy, PartialEq)]
enum CopyAction {
    Instructions,
    Message,
    Key,
    Caption,
    #[cfg(any(target_os = "macos", windows))]
    Image,
}

pub struct GuestReceipt {
    pub key: GuestKey,
    pub reference: String,
    pub revealed: Option<GuestDisplay>,
    instructions: Entity<TextareaState>,
    copied: Option<CopyAction>,
    scroll_to_feedback: std::cell::Cell<bool>,
}

// Neither the secret nor either filename is an argument to this operation.
// Block accidentally pasting a key or a competing link into the editable copy.
fn allowed_edit(text: &str) -> bool {
    text.len() <= 1024
        && !text.contains("://")
        && !text
            .as_bytes()
            .windows(4)
            .any(|s| s.eq_ignore_ascii_case(b"MG1-"))
}

fn attachment_message(reference: &str, body: &str) -> Option<String> {
    let text = body.trim();
    if text.is_empty() || !allowed_edit(text) {
        return None;
    }
    Some(format!(
        "Mooseoft · {reference}\n{text}\n\nLocal test reader on your computer\n{READER}"
    ))
}

impl GuestReceipt {
    pub fn new(key: GuestKey, reference: String, w: &mut Window, cx: &mut App) -> Self {
        Self {
            key,
            reference,
            revealed: None,
            instructions: cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(4)
                    .default_value(INSTRUCTIONS)
            }),
            copied: None,
            scroll_to_feedback: false.into(),
        }
    }

    fn private_note(&self) -> String {
        format!(
            "Mooseoft · {}\nCheck the reader address independently before entering the key. For this local test use {READER}",
            self.reference
        )
    }

    fn copy(&mut self, action: CopyAction, cx: &mut App) -> anyhow::Result<()> {
        self.copied = None;
        let item = match action {
            CopyAction::Instructions => {
                let body = self.instructions.read(cx).value();
                let text = attachment_message(&self.reference, &body).ok_or_else(||
                    anyhow::anyhow!("Nothing copied. Use a short message without keys or links. Check your clipboard before pasting."))?;
                ClipboardItem::new_string(text)
            }
            CopyAction::Message => ClipboardItem::new_string(format!(
                "{}\n\nKeep this key private.\n{}",
                self.private_note(),
                self.key.text().as_str()
            )),
            CopyAction::Caption => ClipboardItem::new_string(format!(
                "{}\n\nKeep this QR private. Choose Scan QR and show the code to your computer’s camera.",
                self.private_note()
            )),
            CopyAction::Key => ClipboardItem::new_string(self.key.text().as_str().to_owned()),
            #[cfg(any(target_os = "macos", windows))]
            CopyAction::Image => crate::guest_qr::clipboard(&self.key)
                .map_err(|_| anyhow::anyhow!("Could not copy QR. Use Copy key."))?,
        };
        cx.write_to_clipboard(item);
        self.copied = Some(action);
        self.scroll_to_feedback.set(true);
        Ok(())
    }

    pub fn controls(&self, cx: &Context<Desktop>) -> Div {
        use CopyAction::*;
        let copy = |id, label, action| {
            button(id, label).on_click(cx.listener(move |v, _, _, cx| {
                if let Some(guest) = v.receipt.as_mut().and_then(|r| r.guest.as_mut()) {
                    if let Err(error) = guest.copy(action, cx) {
                        return v.set_error(error, cx);
                    }
                    v.error = None;
                    cx.notify();
                }
            }))
        };
        let toggle = |id, show, hide, mode| {
            let label = if self.revealed == Some(mode) {
                hide
            } else {
                show
            };
            button(id, label).on_click(cx.listener(move |v, _, _, cx| {
                if let Some(guest) = v.receipt.as_mut().and_then(|r| r.guest.as_mut()) {
                    guest.revealed = (guest.revealed != Some(mode)).then_some(mode);
                    guest.copied = None;
                    guest.scroll_to_feedback.set(guest.revealed.is_some());
                    cx.notify();
                }
            }))
        };
        let feedback = |id, message: &'static str| {
            note(message)
                .text_color(rgb(GREEN))
                .id(id)
                .role(Role::Status)
                .aria_label(message)
                .test_support()
        };
        let scroll = self.scroll_to_feedback.replace(false);
        let copied_instructions = self.copied == Some(Instructions);
        let attachment = v_flex()
            .gap_2()
            .child(copy(
                "guest-copy-instructions",
                "Copy instructions",
                Instructions,
            ))
            .when(copied_instructions, |panel| {
                panel.child(feedback(
                    "guest-instructions-status",
                    "Instructions copied without the key.",
                ))
            })
            .when(scroll && copied_instructions, reveal_feedback);
        let mut messages = v_flex().gap_2()
            .child(ink("Attachment instructions"))
            .child(note(format!("Edit the message below. We’ll include reference {} and the local test address {READER}", self.reference)))
            .child(div().id("guest-instructions").test_support()
                .capture_action(|_: &IndentInline, w, cx| {
                    w.focus_next(cx);
                    cx.stop_propagation();
                })
                .capture_action(|_: &OutdentInline, w, cx| {
                    w.focus_prev(cx);
                    cx.stop_propagation();
                })
                .child(
                Textarea::new(&self.instructions).aria_label("Attachment instructions")
                    .on_paste(|item, _, _| item.text().is_none_or(|s| !allowed_edit(&s)))
            ))
            .child(attachment)
            .child(ink(format!("Send the key separately · {}", self.reference)).mt_3())
            .child(note("Use a different private conversation. The key and QR both grant access with the file. Clipboard history and synced devices may keep a copy."))
            .child(note(self.private_note()));

        let buttons = h_flex()
            .flex_wrap()
            .gap_2()
            .child(copy("guest-copy-message", "Copy key message", Message))
            .child(toggle(
                "guest-reveal",
                "Reveal key",
                "Hide key",
                GuestDisplay::Text,
            ))
            .child(copy("guest-clipboard", "Copy key", Key))
            .child(toggle("guest-qr", "Show QR", "Hide QR", GuestDisplay::Qr))
            .when(self.revealed == Some(GuestDisplay::Qr), |row| {
                let row = row.child(copy("guest-copy-caption", "Copy QR caption", Caption));
                #[cfg(any(target_os = "macos", windows))]
                let row = row.child(copy("guest-qr-copy", "Copy QR", Image));
                row
            });
        let notice = match self.copied {
            None | Some(Instructions) => None,
            Some(Message) => Some("Message with secret key copied. Send it privately."),
            Some(Key) => Some("Key copied. Send it over a separate trusted channel."),
            Some(Caption) => Some("Caption copied. Send it with the secret QR."),
            #[cfg(any(target_os = "macos", windows))]
            Some(Image) => Some("Secret QR copied. Send it separately from the attachment."),
        };
        let mut controls = v_flex()
            .gap_2()
            .child(buttons)
            .when_some(notice, |panel, message| {
                panel.child(feedback("guest-copied", message))
            });
        if self.revealed == Some(GuestDisplay::Qr) {
            controls = controls.child(match crate::guest_qr::symbol(&self.key) {
                Ok(symbol) => qr_symbol(symbol, "guest-symbol"),
                Err(_) => note("QR unavailable. Use Copy key instead."),
            });
        } else if self.revealed == Some(GuestDisplay::Text) {
            let text = self.key.text();
            controls = controls.child(
                h_flex()
                    .flex_wrap()
                    .id("guest-text")
                    .font_family(cx.theme().mono_font_family.clone())
                    .children(
                        text.as_str()
                            .split_inclusive('-')
                            .map(|group| ink(group.to_owned())),
                    ),
            );
        }
        messages = messages.child(controls.when(scroll && !copied_instructions, reveal_feedback));
        messages.child(note("Closing this receipt clears the key. If you lose it, create a fresh pair from the original. Existing pairs still work."))
    }
}

// Keep the action and its new feedback together in a compact window.
fn reveal_feedback(group: Div) -> Div {
    group.on_children_prepainted(|bounds, w, _| {
        if let [buttons, feedback, ..] = &bounds[..] {
            w.request_autoscroll(buttons.union(feedback).dilate(px(6.)));
        }
    })
}
