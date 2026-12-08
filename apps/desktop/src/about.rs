use crate::ui::*;
use gpui::{prelude::*, *};
use gpui_component::{
    ActiveTheme, IconName, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use mooseoft_app::about;

pub fn open(w: &mut Window, cx: &mut App) {
    if w.has_active_dialog(cx) {
        return;
    }
    let copied = cx.new(|_| false);
    w.open_dialog(cx, move |dialog, w, cx| {
        let version = env!("CARGO_PKG_VERSION");
        let build = about::BUILD_NUMBER;
        let header = h_flex()
            .debug_selector(|| "about-header".into())
            .gap_3()
            .w_full()
            .px_4()
            .py_3()
            .rounded_lg()
            .bg(rgb(0xf8ecdd))
            .child(mooseoft_mark(44., MARK_ON_PAPER))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(ink("Mooseoft Encrypter").text_xl())
                    .child(note(format!("Version {version} · Build {build}"))),
            )
            .child(
                Button::new("close-about")
                    .debug_selector(|| "about-close".into())
                    .small()
                    .ghost()
                    .flex_none()
                    .icon(IconName::Close)
                    .tooltip("Close About")
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            );
        let mut details = v_flex().px_2().gap_1();
        for &(label, value) in about::BUILD_DETAILS {
            details = details.child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(note(label).w(px(104.)).flex_none())
                    .child(div().flex_1().min_w_0().text_sm().child(value)),
            );
        }
        let mut core = section().child(ink(format!("Mooseoft core · build {build}")));
        for &(name, version) in about::CORE_COMPONENTS {
            core = core.child(
                h_flex()
                    .justify_between()
                    .child(note(name))
                    .child(note(version)),
            );
        }
        let mut libraries = section()
            .debug_selector(|| "about-libraries".into())
            .child(ink("Core libraries"))
            .child(
                h_flex()
                    .pb_1()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .gap_2()
                    .child(note("Package").flex_1())
                    .child(note("Version").w(px(70.)))
                    .child(note("SHA-256").w(px(120.))),
            );
        for lib in about::LIBRARIES {
            libraries = libraries.child(
                h_flex()
                    .gap_2()
                    .child(div().text_sm().flex_1().child(lib.name))
                    .child(note(lib.version).w(px(70.)))
                    .child(
                        note(format!("{}…", &lib.checksum[..12]))
                            .id(lib.checksum)
                            .tooltip(move |w, cx| Tooltip::new(lib.checksum).build(w, cx))
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .w(px(120.)),
                    ),
            );
        }
        let copied = copied.clone();
        dialog
            .close_button(false)
            .title(header)
            .w(px(530.).min(w.viewport_size().width - px(32.)))
            .h(px(620.).min(w.viewport_size().height - px(80.)))
            .margin_top(px(8.))
            .child(v_flex().gap_3().child(details).child(core).child(libraries))
            .button_props(gpui_component::dialog::DialogButtonProps::default().ok_text("Done"))
            .footer(move |ok, _, w, cx| {
                let did_copy = *copied.read(cx);
                let copied = copied.clone();
                let copy = button(
                    "copy-build-details",
                    if did_copy {
                        "Copied"
                    } else {
                        "Copy build details"
                    },
                )
                .debug_selector(|| "about-copy".into())
                .icon(if did_copy {
                    IconName::Check
                } else {
                    IconName::Copy
                })
                .tooltip("Copy the full report, including package checksums")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(about::report(
                        "Desktop", version,
                    )));
                    copied.update(cx, |value, cx| {
                        *value = true;
                        cx.notify();
                    });
                });
                vec![copy.into_any_element(), ok(w, cx)]
            })
    });
}
