use gpui::{prelude::*, *};
use gpui_component::{
    Icon, IconName, Theme, ThemeMode,
    button::*,
    h_flex,
    input::{Input, InputState},
    v_flex,
};
use gpui_component_assets::Assets;
use std::borrow::Cow;

pub const PAPER: u32 = 0xfffefd;
pub const INK: u32 = 0x291e18;
pub const MUTED: u32 = 0x6a5a50;
pub const LINE: u32 = 0xe7d9ca;
pub const CREAM: u32 = 0xf8f3ec;
pub const ORANGE: u32 = 0xb6400b;
pub const PEACH: u32 = 0xffead4;
pub const GREEN: u32 = 0x345b41;
pub const RED: u32 = 0x962d20;

pub struct Art;
impl AssetSource for Art {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        match path {
            "moose.webp" => Ok(Some(Cow::Borrowed(include_bytes!("../assets/moose.webp")))),
            "forest.png" => Ok(Some(Cow::Borrowed(include_bytes!("../assets/forest.png")))),
            _ => Assets.load(path),
        }
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Assets.list(path)
    }
}

pub fn theme(cx: &mut App) {
    gpui_component::init(cx);
    let _ = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(include_bytes!("../assets/dm-sans.ttf"))]);
    Theme::change(ThemeMode::Light, None, cx);
    let theme = Theme::global_mut(cx);
    theme.font_family = "DM Sans".into();
    theme.background = rgb(PAPER).into();
    theme.foreground = rgb(INK).into();
    theme.primary = rgb(ORANGE).into();
    theme.primary_hover = rgb(0xa73505).into();
    theme.primary_active = rgb(0x932e00).into();
    theme.primary_foreground = white();
    theme.secondary = rgb(PAPER).into();
    theme.secondary_hover = rgb(CREAM).into();
    theme.secondary_foreground = rgb(INK).into();
    theme.border = rgb(LINE).into();
    theme.input = rgb(0xa59280).into();
    theme.ring = rgb(0x1b64b0).into();
    theme.radius = px(7.);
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
        .gap_3()
        .p_5()
        .bg(rgb(PAPER))
        .border_1()
        .border_color(rgb(LINE))
        .rounded_xl()
}
pub fn actions() -> Div {
    h_flex().gap_2().flex_wrap().justify_end()
}
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).h(px(36.)).px_3()
}
pub fn symbol(icon: IconName, color: u32) -> Icon {
    Icon::new(icon).text_color(rgb(color))
}
pub fn field(label: impl Into<SharedString>, state: &Entity<InputState>) -> Div {
    v_flex()
        .gap_1()
        .w_full()
        .child(ink(label).text_sm())
        .child(Input::new(state))
}
pub fn heading(title: impl Into<SharedString>, subtitle: impl Into<SharedString>) -> Div {
    let band = div()
        .px_5()
        .py_2()
        .bg(linear_gradient(
            110.,
            linear_color_stop(rgb(0xab4000), 0.),
            linear_color_stop(rgb(0xbe5100), 1.),
        ))
        .child(ink(title).text_size(px(23.)).text_color(white()));
    v_flex()
        .rounded_xl()
        .overflow_hidden()
        .border_1()
        .border_color(rgb(LINE))
        .child(band)
        .child(note(subtitle).px_5().py_3().bg(rgb(PAPER)))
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
