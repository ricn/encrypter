use crate::ui::{GREEN, INK, MUTED, ORANGE, PAPER, RED};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Icon, IconName, Selectable,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    h_flex,
};

#[derive(PartialEq, Eq)]
enum ButtonTone {
    Secondary,
    Primary,
    Quiet,
    Destructive,
    Selected,
}

// Returning from a native dialog replaces the busy page. Request one
// reveal after layout, then let the user scroll away from the button.
#[cfg(feature = "guest-candidate")]
pub struct ButtonFocus {
    handle: FocusHandle,
    reveal: std::cell::Cell<bool>,
}

#[cfg(feature = "guest-candidate")]
impl ButtonFocus {
    pub fn new(cx: &App) -> Self {
        Self {
            handle: cx.focus_handle(),
            reveal: false.into(),
        }
    }

    pub fn restore(&self, w: &mut Window, cx: &mut App) {
        self.reveal.set(true);
        w.focus(&self.handle, cx);
    }
}

#[derive(IntoElement)]
pub struct ActionButton {
    control: Button,
    label: SharedString,
    leading: Option<AnyElement>,
    tone: ButtonTone,
    disabled: bool,
    reveal: bool,
}

pub fn focus_outline(style: StyleRefinement, color: u32) -> StyleRefinement {
    style.border_color(rgb(color)).shadow(vec![BoxShadow {
        color: rgb(color).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    }])
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> ActionButton {
    ActionButton {
        control: Button::new(id).h(px(32.)).px_3().rounded(px(8.)),
        label: label.into(),
        leading: None,
        tone: ButtonTone::Secondary,
        disabled: false,
        reveal: false,
    }
}

impl ActionButton {
    #[cfg(feature = "guest-candidate")]
    pub fn focus_target(mut self, target: &ButtonFocus) -> Self {
        self.control = self.control.track_focus(&target.handle);
        self.reveal = target.reveal.replace(false);
        self
    }

    pub fn primary(mut self) -> Self {
        self.tone = ButtonTone::Primary;
        self
    }

    pub fn ghost(mut self) -> Self {
        self.tone = ButtonTone::Quiet;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.tone = ButtonTone::Destructive;
        self
    }

    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    pub fn icon(self, icon: impl Into<Icon>) -> Self {
        self.leading(Icon::new(icon).size(px(16.)))
    }

    pub fn tooltip(mut self, text: &'static str) -> Self {
        self.control = self.control.tooltip(text);
        self
    }

    pub fn on_click(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.control = self.control.on_click(listener);
        self
    }
}

impl Disableable for ActionButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Styled for ActionButton {
    fn style(&mut self) -> &mut StyleRefinement {
        self.control.style()
    }
}

impl InteractiveElement for ActionButton {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.control.interactivity()
    }
}

impl RenderOnce for ActionButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let selected = self.tone == ButtonTone::Selected;
        let (face, edge, hover, pressed, ink) = match self.tone {
            ButtonTone::Primary => (ORANGE, 0x883813, 0x993c15, 0x813211, PAPER),
            ButtonTone::Secondary => (PAPER, 0x7f8479, 0xf3f3ec, 0xe7e9df, INK),
            ButtonTone::Quiet => (PAPER, PAPER, 0xe9ede5, 0xdde5d9, MUTED),
            ButtonTone::Destructive => (0xfff8f4, 0xb47c6d, 0xfbe9e2, 0xf2d6ca, RED),
            ButtonTone::Selected => (PAPER, 0x858f80, PAPER, PAPER, GREEN),
        };
        let quiet = self.tone == ButtonTone::Quiet;
        let variant = ButtonCustomVariant::new(cx)
            .color(if quiet {
                transparent_black()
            } else {
                rgb(face).into()
            })
            .foreground(rgb(ink).into())
            .hover(rgb(hover).into())
            .active(rgb(pressed).into())
            .shadow(!quiet);

        // Paint the label and glyph together so their contrast holds through native hover states.
        let label = self.label.clone();
        let content = h_flex()
            .gap(px(7.))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if self.disabled { 0x676f63 } else { ink }))
            .when(self.reveal, |row| {
                row.on_children_prepainted(|bounds, w, _| {
                    if let Some(label) = bounds.last() {
                        w.request_autoscroll(label.dilate(px(15.)));
                    }
                })
            })
            .children(self.leading)
            .child(div().line_height(relative(1.)).child(self.label));

        self.control
            .custom(variant)
            .accessibility_label(label)
            .border_1()
            .when(quiet, |b| b.border_color(transparent_black()))
            .when(!quiet && !self.disabled, |b| {
                b.bg(rgb(face)).border_color(rgb(edge))
            })
            .selected(selected)
            .focus(|style| focus_outline(style, 0x1b64b0))
            .disabled(self.disabled)
            .when(self.tone == ButtonTone::Primary && !self.disabled, |b| {
                b.bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb(0xb24b1d), 0.),
                    linear_color_stop(rgb(0xa03e17), 1.),
                ))
            })
            .child(content)
    }
}

pub fn segmented_control() -> Div {
    h_flex()
        .flex_wrap()
        .gap_0p5()
        .p_1()
        .rounded(px(10.))
        .bg(rgb(0xeceee6))
}

pub fn segment(id: &'static str, label: &'static str, selected: bool) -> ActionButton {
    let mut control = button(id, label).px_2p5().ghost();
    control.control = control.control.aria_selected(selected);
    let mark = h_flex()
        .flex_none()
        .size(px(15.))
        .justify_center()
        .rounded_full()
        .border_1();
    if selected {
        control.tone = ButtonTone::Selected;
        control.leading(
            mark.bg(rgb(GREEN)).border_color(rgb(GREEN)).child(
                Icon::new(IconName::Check)
                    .size(px(11.))
                    .text_color(rgb(PAPER)),
            ),
        )
    } else {
        control.leading(mark.border_color(rgb(0x858f80)))
    }
}
