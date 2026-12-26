use super::{call, reader};
use crate::{desktop::Desktop, ui::*};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};
use qr_code::{Color, QrCode};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Default)]
enum ShareMode {
    #[default]
    Digits,
    Qr,
    Call(usize),
}

#[derive(Default)]
struct Sharing {
    mode: ShareMode,
    reveal: Cell<bool>,
}

pub(crate) fn owner_code(
    code: &str,
    details: Option<ActionButton>,
    w: &mut Window,
    cx: &mut Context<Desktop>,
) -> Div {
    use ShareMode::*;
    let state = w.use_keyed_state(SharedString::from(format!("share-{code}")), cx, |_, _| {
        Sharing::default()
    });
    let mode = state.read(cx).mode;
    let action = |id, label, target| {
        button(id, label).on_click(w.listener_for(&state, move |sharing, _, _, cx| {
            sharing.mode = target;
            sharing.reveal.set(true);
            cx.notify();
        }))
    };
    let controls = h_flex()
        .flex_wrap()
        .gap_2()
        .child(if mode == Qr {
            action("show-device-qr", "Hide QR", Digits)
        } else {
            action("show-device-qr", "Show QR", Qr)
        })
        .child(if matches!(mode, Call(_)) {
            action("read-aloud", "Stop reading", Digits)
        } else {
            action("read-aloud", "Read aloud", Call(0))
        })
        .children(details);
    let extra = v_flex().gap_2().child(controls);
    let extra = match mode {
        Digits => extra,
        Qr => extra.child(display(code)).child(note(
            "Ask your contact to choose Scan QR in person. The QR contains only your public device code.",
        )),
        Call(set) => {
            let navigation = actions()
                .when(set > 0, |row| row.child(action("previous-set", "Previous set", Call(set - 1))))
                .child(if set + 1 == call::SETS {
                    action("next-set", "Done", Digits)
                } else {
                    action("next-set", "Next set", Call(set + 1))
                });
            extra.child(ink(call::heading(set)))
                .child(note("Read all four groups. Repeat this set if needed. Wait for the other person to confirm each set."))
                .child(call::groups(code, set, None, cx))
                .child(navigation)
        }
    };
    v_flex()
        .px_5()
        .pb_2()
        .gap_1()
        .when(state.read(cx).reveal.replace(false), |panel| {
            panel.on_children_prepainted(|bounds, w, _| {
                w.request_autoscroll(bounds[1].dilate(px(6.)))
            })
        })
        .child(reader("Device code", code, None, w, cx))
        .child(extra)
}

/// Only the active identity's public membership code goes into the QR.
fn display(code: &str) -> Div {
    let Ok(symbol) = QrCode::new(code) else {
        return crate::ui::note("QR unavailable. Read or copy the device code instead.");
    };
    // Leave the standard four-module quiet zone on every side.
    let width = symbol.width();
    let unit = px(6.);
    h_flex().justify_center().child(
        div()
            .flex_none()
            .size(unit * (width + 8) as f32)
            .bg(white())
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), w, _| {
                        for y in 0..width {
                            for x in 0..width {
                                if symbol[(x, y)] == Color::Dark {
                                    let origin = bounds.origin
                                        + point(unit * (x + 4) as f32, unit * (y + 4) as f32);
                                    w.paint_quad(fill(
                                        Bounds::new(origin, size(unit, unit)),
                                        black(),
                                    ));
                                }
                            }
                        }
                    },
                )
                .size_full(),
            )
            .id("device-qr")
            .test_support(),
    )
}
