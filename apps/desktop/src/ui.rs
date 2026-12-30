pub(crate) use crate::{
    art,
    controls::{ActionButton, button, segment, segmented_control},
    identicon::identicon,
};
use gpui::{prelude::*, *};
pub(crate) use gpui_base::TestSupportExt;
use gpui_component::{
    Icon, Theme, ThemeMode, h_flex,
    input::{Input, InputState},
    v_flex,
};
use std::borrow::Cow;

pub const PAPER: u32 = 0xfffefd;
pub const INK: u32 = 0x242b28;
pub const MUTED: u32 = 0x56625b;
pub const LINE: u32 = 0xdcded6;
pub const CREAM: u32 = 0xf1f1e9;
pub const ORANGE: u32 = 0xa94316;
pub const PEACH: u32 = 0xffead4;
pub const GREEN: u32 = 0x345b41;
pub const CANVAS: u32 = 0xf9f8f4;
pub const PINE: u32 = 0x223a32;
pub const SAGE: u32 = 0xe4ede5;
pub const RED: u32 = 0x962d20;
pub const MARK_ON_PINE: u32 = 0xffab73;
pub const MARK_ON_PAPER: u32 = 0xbd471b;
pub fn theme(cx: &mut App) {
    gpui_component::init(cx);
    let _ = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(include_bytes!("../assets/dm-sans.ttf"))]);
    Theme::change(ThemeMode::Light, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = "DM Sans".into();
        theme.background = rgb(PAPER).into();
        theme.foreground = rgb(INK).into();
        theme.primary = rgb(ORANGE).into();
        theme.primary_hover = rgb(0xa73505).into();
        theme.primary_active = rgb(0x932e00).into();
        theme.primary_foreground = white();
        theme.secondary = rgb(0xf0f0ea).into();
        theme.secondary_hover = rgb(0xe4e7df).into();
        theme.secondary_foreground = rgb(INK).into();
        theme.border = rgb(LINE).into();
        theme.input = rgb(0xa59280).into();
        theme.ring = rgb(0x1b64b0).into();
        theme.radius = px(6.);
    });
}

pub fn ink(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(INK))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
pub fn note(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(MUTED)).child(text.into())
}
pub fn section() -> Div {
    v_flex()
        .w_full()
        .gap_2()
        .px_4()
        .py_3()
        .bg(rgb(PAPER))
        .border_1()
        .border_color(rgb(LINE))
        .rounded_lg()
}
pub fn sheet() -> Div {
    section().p_0().gap_0().rounded_xl().shadow_xs()
}

/// The same paper-and-ink illustrations lead from a File desk task into its document.
pub fn illustrated_header(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    illustration: art::Artwork,
    tint: u32,
) -> Div {
    h_flex()
        .w_full()
        .gap_3()
        .px_5()
        .py_2()
        .rounded_t(px(11.))
        .border_b_1()
        .border_color(rgb(LINE))
        .bg(linear_gradient(
            110.,
            linear_color_stop(rgb(tint).blend(rgba(0xffffff85)), 0.),
            linear_color_stop(rgb(tint), 1.),
        ))
        .child(heading(title, description).min_w_0().flex_1().py_2())
        .child(illustration_image(illustration, 94.))
}

pub fn illustration_image(illustration: art::Artwork, width: f32) -> Img {
    img(illustration.path)
        .flex_none()
        .w(px(width))
        .h(px(width * 82. / 104.))
}

pub fn sheet_footer() -> Div {
    actions()
        .w_full()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(rgb(LINE))
        .rounded_b(px(11.))
        .bg(rgb(CANVAS))
}

pub fn actions() -> Div {
    h_flex().gap_2().flex_wrap().justify_end()
}
pub fn symbol(icon: impl Into<Icon>, color: u32) -> Icon {
    Icon::new(icon).text_color(rgb(color))
}
pub fn secret_field(label: impl Into<SharedString>, state: &Entity<InputState>) -> Div {
    private_inputs(field(label, state))
}

pub fn private_inputs(container: Div) -> Div {
    container
        .capture_action(|_: &gpui_component::input::Copy, _, cx| cx.stop_propagation())
        .capture_action(|_: &gpui_component::input::Cut, _, cx| cx.stop_propagation())
}

pub fn field(label: impl Into<SharedString>, state: &Entity<InputState>) -> Div {
    h_flex()
        .w_full()
        .gap_2()
        .flex_wrap()
        .child(ink(label).text_sm().w(px(150.)).flex_none())
        .child(div().flex_1().min_w(px(165.)).child(Input::new(state)))
}
pub fn heading(title: impl Into<SharedString>, subtitle: impl Into<SharedString>) -> Div {
    v_flex()
        .gap_1()
        .pb_1()
        .child(ink(title).text_size(px(29.)).line_height(px(35.)))
        .child(note(subtitle))
}

pub fn tile(icon: impl Into<Icon>, foreground: u32, background: u32) -> Div {
    div()
        .flex_none()
        .size(px(38.))
        .rounded_lg()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(background))
        .child(symbol(icon, foreground).size(px(20.)))
}

pub fn mooseoft_mark(size: f32, color: u32) -> Svg {
    svg()
        .path(art::MARK.path)
        .flex_none()
        .size(px(size))
        .text_color(rgb(color))
}

pub fn grouped(id: &str) -> String {
    id.as_bytes()
        .chunks(4)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB"] {
        value /= 1024.;
        if value < 1024. || unit == "TiB" {
            return format!("{value:.1} {unit}");
        }
    }
    unreachable!()
}

pub(crate) fn qr_symbol(symbol: qr_code::QrCode, id: &'static str) -> Div {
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
                                if symbol[(x, y)] == qr_code::Color::Dark {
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
            .id(id)
            .test_support(),
    )
}
