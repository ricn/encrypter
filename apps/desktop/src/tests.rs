use crate::{Desktop, Launch, desktop, ui};
use desktop::{KeySource, Mode, Screen};
use gpui::{
    AppContext, Bounds, ElementId, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext,
    px, size,
};
use gpui_component::{Root, WindowExt};
use mooseoft_app::{self as core, Profile, ReaderIdentity, Recovery};
use std::{fs, path::Path};

fn element_bounds(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Option<Bounds<Pixels>> {
    cx.update(|window, _| {
        gpui_base::test_support::find(window, &[], &id.into()).map(|element| element.bounds())
    })
}

#[track_caller]
fn click(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    let area = element_bounds(cx, id.clone()).unwrap_or_else(|| panic!("control {id:?}"));
    cx.simulate_click(area.center(), Modifiers::none());
    cx.run_until_parked();
}

fn next_frame(cx: &mut VisualTestContext) {
    cx.update(|w, cx| w.simulate_next_frame(cx));
    cx.run_until_parked();
}

fn desk(cx: &mut TestAppContext, launch: Launch) -> (Entity<Desktop>, &mut VisualTestContext) {
    cx.update(ui::theme);
    let (root, cx) = cx.add_window_view(|w, cx| {
        let output = launch.stdout.then(Default::default);
        let view = cx.new(|cx| Desktop::new(launch, output, w, cx));
        Root::new(view, w, cx)
    });
    let view = cx.update(|_, cx| {
        root.read(cx)
            .view()
            .clone()
            .downcast::<Desktop>()
            .ok()
            .unwrap()
    });
    (view, cx)
}
fn save_to(cx: &mut VisualTestContext, path: &Path) {
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(path.to_owned()));
    cx.run_until_parked();
}
fn set_field(view: &Entity<Desktop>, cx: &mut VisualTestContext, key: &'static str, value: &str) {
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            let input = v.fields.get(key).expect("field rendered").clone();
            input.update(cx, |s, cx| s.set_value(value.to_owned(), w, cx));
        })
    });
}

fn paste_device_code(cx: &mut VisualTestContext, text: &str) {
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned())));
    click(cx, "paste-device-code");
}

fn paste_into_group(cx: &mut VisualTestContext, group: usize, text: &str) {
    click(cx, ("device-group", group));
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned())));
    cx.dispatch_action(gpui_component::input::Paste);
    cx.run_until_parked();
}

fn paste_words(view: &Entity<Desktop>, cx: &mut VisualTestContext, index: usize, text: &str) {
    cx.update(|w, cx| {
        let input = view
            .read(cx)
            .paper
            .as_ref()
            .expect("recovery grid rendered")
            .read(cx)
            .inputs[index]
            .clone();
        input.update(cx, |s, cx| s.focus(w, cx));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
    });
    cx.dispatch_action(gpui_component::input::Paste);
    cx.run_until_parked();
}

#[gpui::test]
fn recipient_checkboxes_use_the_desktop_accent(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ui::theme(cx);
        let theme = gpui_component::Theme::global(cx);
        let accent = gpui::Hsla::from(gpui::rgb(ui::ORANGE));
        assert_eq!(theme.primary, accent);
        assert_eq!(theme.tokens.primary, accent.into());
        assert_eq!(gpui_base::Theme::global(cx).tokens.colors.primary, accent);
    });
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn linux_title_bar_follows_window_decorations(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    let (_, cx) = desk(
        cx,
        Launch {
            home: Some(home.path().into()),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    let window = cx.update(|w, _| w.window_handle());
    cx.simulate_window_decorations_change(
        window,
        gpui::Decorations::Client {
            tiling: Default::default(),
        },
    );
    // The test platform reports the mode change without a compositor resize.
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    let bar = element_bounds(cx, "title-bar").expect("client must draw the title bar");
    for button in ["minimize", "maximize", "close"] {
        assert!(bar.contains(&element_bounds(cx, button).unwrap().center()));
    }

    cx.update(|w, _| w.toggle_fullscreen());
    cx.run_until_parked();
    assert!(element_bounds(cx, "title-bar").is_none());
    cx.update(|w, _| w.toggle_fullscreen());
    cx.run_until_parked();
    assert!(element_bounds(cx, "title-bar").is_some());

    cx.simulate_window_decorations_change(window, gpui::Decorations::Server);
    cx.simulate_resize(size(px(1010.), px(730.)));
    cx.run_until_parked();
    assert!(element_bounds(cx, "title-bar").is_none());
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn desktop_startup_reconciles_legacy_enrollment(cx: &mut TestAppContext) {
    // Isolate both default locations from the developer and other tests.
    const WORKER: &str = "MOOSEOFT_DESKTOP_MIGRATION_TEST";
    if std::env::var_os(WORKER).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        #[cfg(target_os = "linux")]
        let old = home.join("data/encrypter");
        #[cfg(target_os = "macos")]
        let old = home.join("Library/Application Support/com.Mooseoft.Encrypter");
        let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
        Profile::create(&old, "Reader", &owner, Some("fixture vault".into())).unwrap();
        let intent = old.join(".native-enrollment");
        fs::write(&intent, br#"{"directory":[0,0],"evidence":""}"#).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::desktop_startup_reconciles_legacy_enrollment",
            ])
            .env(WORKER, owner.fingerprint())
            .env("HOME", home)
            .env("XDG_DATA_HOME", home.join("data"))
            .env_remove("MOOSEOFT_HOME")
            .status()
            .unwrap();
        assert!(status.success() && !intent.exists());
        return;
    }
    let (view, cx) = desk(
        cx,
        Launch {
            home: None,
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(
            v.active.as_deref(),
            Some(std::env::var(WORKER).unwrap().as_str())
        );
        assert!(v.home.as_ref().unwrap().ends_with(".mooseoft/encrypter"));
    });
}

#[gpui::test]
fn about_copies_build_details_and_preserves_the_open_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private draft.moose");
    fs::write(&path, b"private draft").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            file: Some(path.clone()),
            home: Some(dir.path().into()),
            identity: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    let position = element_bounds(cx, "sidebar-about").unwrap().center();
    cx.simulate_mouse_move(position, None, Modifiers::none());
    click(cx, "sidebar-about");
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    let pointer = gpui::point(px(280.), px(200.));
    cx.simulate_mouse_move(pointer, None, Modifiers::none());
    cx.simulate_event(gpui::ScrollEvent {
        position: pointer,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-2000.))),
        ..Default::default()
    });
    assert!(
        element_bounds(cx, "about-libraries").unwrap().bottom()
            <= element_bounds(cx, "copy-build-details").unwrap().top(),
        "library list scrolls above the footer"
    );
    click(cx, "copy-build-details");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap(),
        core::about::report("Desktop", env!("CARGO_PKG_VERSION")),
    );
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| assert!(!w.has_active_dialog(cx)));
    cx.update(|_, cx| {
        let draft = view.read(cx);
        assert!(draft.screen == Screen::File(Mode::Open));
        assert_eq!(draft.draft.paths, [path]);
    });
    cx.dispatch_action(crate::ShowAbout);
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    for (width, height) in [(570., 440.), (1010., 730.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let header = element_bounds(cx, "about-header").unwrap();
        let close = element_bounds(cx, "close-about").unwrap();
        assert!((close.center().y - header.center().y).abs() <= px(0.5));
        assert!(header.right() - close.right() >= px(12.));
        assert!(header.right() - close.right() <= px(20.));
    }
    click(cx, "close-about");
    cx.update(|w, cx| assert!(!w.has_active_dialog(cx)));
}

fn tab_to(cx: &mut VisualTestContext, id: &'static str, max_steps: usize) {
    assert!(
        (0..max_steps).any(|_| {
            cx.simulate_keystrokes("tab");
            cx.update(|w, _| {
                gpui_base::test_support::find(w, &[], &id.into())
                    .unwrap()
                    .focused()
                    == Some(true)
            })
        }),
        "Tab must reach {id}"
    );
}

fn press_enter(cx: &mut VisualTestContext) {
    // Buttons activate on release. Send both events for an actual keyboard click.
    let keystroke = gpui::Keystroke::parse("enter").unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn staging_options_are_collapsed_and_keyboard_accessible(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("reader");
    fixture_profile(&home, "Reader");
    let input = dir.path().join("input.moose");
    fs::write(&input, b"unread").unwrap();
    let (view, cx) = desk(cx, first_launch(&home));
    cx.simulate_resize(size(px(570.), px(440.)));
    for mode in [Mode::Open, Mode::Archive] {
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Screen::File(mode), w, cx);
                v.selected_file(input.clone(), cx);
            })
        });
        cx.run_until_parked();
        let toggle = element_bounds(cx, "options").expect("Opening an archive needs File options");
        assert!(toggle.left() >= px(0.) && toggle.right() <= px(570.));
        assert!(element_bounds(cx, "staging-limit").is_none());
        assert!(element_bounds(cx, "limit-summary").is_none());
        tab_to(cx, "options", 25);
        press_enter(cx);
        let field =
            element_bounds(cx, "staging-limit").expect("Enter reveals the optional byte limit");
        assert!(field.left() >= px(0.) && field.right() <= px(570.));
        cx.simulate_keystrokes("tab");
        cx.simulate_input("1048576");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).draft.staging_limit_text(cx), "1048576"));
        next_frame(cx);
        let field = element_bounds(cx, "staging-limit").unwrap();
        let footer = element_bounds(cx, "run-file").unwrap();
        assert!(
            field.bottom() <= footer.top(),
            "Focused limit is behind the action bar: {field:?} {footer:?}"
        );
        cx.simulate_keystrokes("shift-tab");
        press_enter(cx);
        assert!(element_bounds(cx, "staging-limit").is_none());
        let summary = element_bounds(cx, "limit-summary").expect("show the cap while collapsed");
        assert!(summary.left() >= px(0.) && summary.right() <= px(570.));
        cx.update(|_, cx| assert_eq!(view.read(cx).draft.staging_limit_text(cx), "1048576"));
        cx.update(|w, _| {
            let summary = gpui_base::test_support::find(w, &[], &"limit-summary".into()).unwrap();
            assert_eq!(summary.label(), Some("Staging limit (bytes) · 1048576"));
        });
        press_enter(cx);
        cx.simulate_keystrokes("tab");
        cx.simulate_input("x");
        cx.simulate_keystrokes("shift-tab");
        press_enter(cx);
        click(cx, "run-file");
        next_frame(cx);
        cx.update(|w, cx| {
            use gpui::Focusable;
            let v = view.read(cx);
            assert!(v.error.as_deref().unwrap().contains("whole number"));
            assert!(
                v.draft
                    .staging_limit
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
            );
        });
        let field = element_bounds(cx, "staging-limit").unwrap();
        cx.update(|w, _| {
            let help = gpui_base::test_support::find(w, &[], &"limit-correction".into()).unwrap();
            assert!(help.label().unwrap().contains("1048576"));
        });
        let correction = element_bounds(cx, "limit-correction").expect("inline correction");
        assert!(
            field.bottom() <= footer.top()
                && correction.top() >= px(30.)
                && correction.bottom() <= footer.top()
        );
        cx.simulate_input("1");
        cx.run_until_parked();
        assert!(element_bounds(cx, "limit-correction").is_none());
    }
}

fn set_staging_limit(view: &Entity<Desktop>, cx: &mut VisualTestContext, value: &str) {
    // Let any pending scroll to the paper entry settle before clicking.
    next_frame(cx);
    if element_bounds(cx, "staging-limit").is_none() {
        click(cx, "options");
    }
    assert!(element_bounds(cx, "staging-limit").is_some());
    cx.update(|w, cx| {
        let input = view
            .read(cx)
            .draft
            .staging_limit
            .clone()
            .expect("staging limit rendered");
        input.update(cx, |s, cx| s.set_value(value.to_owned(), w, cx));
    });
}

fn collapse_limit(cx: &mut VisualTestContext) {
    click(cx, "options");
    assert!(element_bounds(cx, "staging-limit").is_none());
    assert!(element_bounds(cx, "limit-summary").is_some());
}

fn retry_at_exact_staging_limit(
    view: &Entity<Desktop>,
    cx: &mut VisualTestContext,
    out: &Path,
    bytes: usize,
) {
    set_staging_limit(view, cx, &(bytes - 1).to_string());
    collapse_limit(cx);
    click(cx, "run-file");
    assert!(element_bounds(cx, "staging-limit").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.staged.is_none() && v.screen == Screen::File(v.mode));
        assert!(
            v.error
                .as_deref()
                .unwrap()
                .contains("staging byte limit exceeded")
        );
    });
    cx.update(|w, _| {
        let correction = gpui_base::test_support::find(w, &[], &"limit-correction".into()).unwrap();
        assert!(correction.label().unwrap().contains("check again"));
    });
    assert!(!cx.did_prompt_for_new_path() && !out.exists());
    set_staging_limit(view, cx, &bytes.to_string());
    collapse_limit(cx);
    click(cx, "run-file");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Review));
}

#[gpui::test]
fn staging_limit_survives_identity_setup_for_the_selected_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("received.moose");
    fs::write(
        &file,
        include_bytes!("../../../testdata/packages/signed-v1.moose"),
    )
    .unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: Some(file.clone()),
            identity: None,
            stdout: true,
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    click(cx, "Recovery words");
    set_staging_limit(&view, cx, "0");
    collapse_limit(cx);
    click(cx, "This device");
    click(cx, "need-restore");
    click(cx, "cancel-setup");
    click(cx, "Recovery words");
    cx.update(|_, cx| assert_eq!(view.read(cx).draft.staging_limit_text(cx), "0"));

    click(cx, "This device");
    click(cx, "need-restore");
    click(cx, "vault");
    set_field(&view, cx, "name", "Restored identity");
    paste_words(&view, cx, 0, &format!("{}art", "abandon ".repeat(23)));
    set_field(&view, cx, "pass", "fixture vault");
    set_field(&view, cx, "repeat", "fixture vault");
    click(cx, "setup-next");
    click(cx, "enroll");
    assert!(element_bounds(cx, "limit-summary").is_some());
    click(cx, "run-file");
    assert!(element_bounds(cx, "staging-limit").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.draft.paths, [file]);
        assert!(v.screen == Screen::File(Mode::Open) && v.staged.is_none());
        assert!(
            v.error
                .as_deref()
                .unwrap()
                .contains("staging byte limit exceeded")
        );
        assert!(!v.stdout.as_ref().unwrap().complete());
    });
    assert!(!cx.did_prompt_for_new_path());
    set_staging_limit(&view, cx, "  ");
    click(cx, "options");
    assert!(element_bounds(cx, "limit-summary").is_none());
    click(cx, "run-file");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Review));
}

#[gpui::test]
fn archive_validation_keeps_standard_input_available_for_retry(cx: &mut TestAppContext) {
    // Give this window a real pipe without changing stdin for other GPUI tests.
    const WORKER: &str = "MOOSEOFT_DESKTOP_PIPE_TEST";
    if std::env::var_os(WORKER).is_none() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        for case in ["retry", "open-limit", "archive-limit"] {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::archive_validation_keeps_standard_input_available_for_retry",
                ])
                .env(WORKER, case)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            let sent = child
                .stdin
                .take()
                .unwrap()
                .write_all(include_bytes!("../../../testdata/packages/signed-v1.moose"));
            assert!(child.wait().unwrap().success());
            sent.unwrap();
        }
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let words = format!("{}art", "abandon ".repeat(23));
    let owner = Recovery::from_paper(&words).unwrap();
    let profile =
        Profile::create(dir.path(), "Reader", &owner, Some("fixture vault".into())).unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: Some("-".into()),
            identity: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    let case = std::env::var(WORKER).unwrap();
    let mode = if case == "open-limit" {
        Mode::Open
    } else {
        Mode::Archive
    };
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(mode), w, cx)));
    cx.run_until_parked();
    if mode == Mode::Open {
        click(cx, "Recovery words");
    }
    paste_words(&view, cx, 0, &words);
    if case != "retry" {
        if mode == Mode::Archive {
            set_field(&view, cx, "pass", "fixture vault");
        }
        set_staging_limit(&view, cx, "0");
        assert!(
            element_bounds(cx, "pipe-limit-warning").is_some(),
            "Explain when the pipe must be restarted before consuming it"
        );
        collapse_limit(cx);
        click(cx, "run-file");
        assert!(element_bounds(cx, "staging-limit").is_some());
        assert!(!cx.did_prompt_for_new_path());
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(!v.has_piped_input());
            assert!(v.staged.is_none() && v.screen == Screen::File(mode));
            let message = v.error.as_deref().unwrap();
            assert!(
                message.contains("staging byte limit exceeded")
                    && v.draft
                        .staging_correction
                        .unwrap()
                        .contains("Restart the pipeline")
            );
        });
        return;
    }
    set_field(&view, cx, "pass", "wrong passphrase");
    set_staging_limit(&view, cx, "18446744073709551616");
    collapse_limit(cx);
    click(cx, "run-file");
    assert!(element_bounds(cx, "staging-limit").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.as_deref().unwrap().contains("whole number"));
        assert!(v.draft.staging_correction.unwrap().contains("smaller"));
        assert!(v.has_piped_input());
    });
    set_staging_limit(&view, cx, "123");
    collapse_limit(cx);
    click(cx, "run-file");
    assert!(element_bounds(cx, "staging-limit").is_none());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.as_deref().unwrap().contains("could not unlock"));
        assert!(v.has_piped_input(), "vault failure consumed the pipe");
        assert!(v.staged.is_none() && v.screen == Screen::File(Mode::Archive));
        assert_eq!(v.draft.staging_limit_text(cx), "123");
    });
    profile.retire_exposed_identity().unwrap();
    set_field(&view, cx, "pass", "fixture vault");
    set_staging_limit(&view, cx, "");
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(
            v.error
                .as_deref()
                .unwrap()
                .contains("credentials were retired")
        );
        assert!(
            v.has_piped_input(),
            "retirement check consumed unread stdin"
        );
    });
    let restored = tempfile::tempdir().unwrap();
    Profile::create(
        restored.path(),
        "Restored",
        &owner,
        Some("fixture vault".into()),
    )
    .unwrap();
    // Changing folders clears the form. Retry through the same window and pipe.
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Identity, w, cx)));
    cx.run_until_parked();
    click(cx, "folder");
    cx.simulate_path_prompt_response(|_| Some(vec![restored.path().into()]));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.home.as_deref(), Some(restored.path()));
        assert!(v.has_piped_input());
    });
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(Mode::Archive), w, cx)));
    cx.run_until_parked();
    paste_words(&view, cx, 0, &words);
    set_field(&view, cx, "pass", "fixture vault");
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(
            v.screen == Screen::Review && v.staged.is_some(),
            "{:?}",
            v.error
        );
        assert!(!v.has_piped_input());
    });
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(Mode::Archive), w, cx)));
    cx.run_until_parked();
    click(cx, "run-file");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .error
                .as_deref()
                .unwrap()
                .contains("Restart the pipeline")
        )
    });
    assert!(!cx.did_prompt_for_new_path());
}

#[gpui::test]
fn daily_access_failure_offers_conditional_recovery(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("original.moose");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/signed-v1.moose"),
    )
    .unwrap();
    let replacement = Recovery::from_paper(&format!("{}art", "abandon ".repeat(23))).unwrap();
    let other = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    for (name, owner) in [("Replacement", replacement), ("Unrelated", other)] {
        let home = dir.path().join(name);
        Profile::create(&home, name, &owner, Some("fixture vault".into())).unwrap();
        let (view, cx) = desk(
            tcx,
            Launch {
                home: Some(home),
                file: Some(input.clone()),
                identity: None,
                stdout: false,
            },
        );
        set_field(&view, cx, "pass", "fixture vault");
        click(cx, "run-file");
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(v.staged.is_none() && v.screen == Screen::File(Mode::Open));
            let message = v.error.as_deref().unwrap();
            assert!(message.contains("This device") && message.contains("If you replaced"));
            assert!(
                message.contains("Recovery words") && message.contains("Recover encrypted copy")
            );
        });
        assert!(!cx.did_prompt_for_new_path());
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.set_error(core::FileError::WrongAudience.into(), cx);
                assert!(!v.error.as_deref().unwrap().contains("Recovery words"));
            })
        });
        cx.simulate_resize(size(px(1100.), px(1300.)));
        cx.run_until_parked();
        click(cx, "Recovery words");
        paste_words(&view, cx, 0, &format!("{}vote", "zoo ".repeat(23)));
        click(cx, "run-file");
        cx.update(|_, cx| {
            let v = view.read(cx);
            let error = v.error.as_deref().unwrap();
            assert!(error.contains("These recovery words") && !error.contains("If you replaced"));
            assert!(v.staged.is_none());
        });
    }
}

#[gpui::test]
fn signed_fixture_requires_review_and_exports_the_checked_bytes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paper = Recovery::from_paper(&format!("{}art", "abandon ".repeat(23))).unwrap();
    let profile = dir.path().join(format!("{}.profile", paper.fingerprint()));
    let unavailable = br#"{"format":"mooseoft.profile","version":1,"data":{"evidence":"00","credentials":{"Vault":[]}}}"#;
    let damaged = br#"{"format":"mooseoft.profile","version":1,"data":{"evidence":"00","credentials":{"Aes256VaultV1":"disposable-marker"}}}"#;
    fs::write(&profile, damaged).unwrap();
    let input = dir.path().join("received file.moose");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/signed-v1.moose"),
    )
    .unwrap();
    let out = dir.path().join("opened.txt");
    let launch = Launch {
        file: Some(input.clone()),
        home: Some(dir.path().into()),
        identity: None,
        stdout: false,
    };
    let (view, cx) = desk(cx, launch);
    cx.simulate_resize(size(px(900.), px(670.)));
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.draft.key = KeySource::Paper;
            cx.notify();
        })
    });
    cx.run_until_parked();
    paste_words(&view, cx, 0, &format!("{}art", "abandon ".repeat(23)));
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.staged.is_none() && v.screen != Screen::Review);
        let error = v.error.as_deref().unwrap();
        assert!(
            error.contains("invalid device credential record")
                && !error.contains("disposable-marker")
        );
    });
    assert!(!out.exists());
    fs::write(&profile, unavailable).unwrap();
    paste_words(&view, cx, 0, &format!("{}art", "abandon ".repeat(23)));
    retry_at_exact_staging_limit(
        &view,
        cx,
        &out,
        include_bytes!("../../../testdata/packages/message.txt").len(),
    );
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review, "{:?}", v.error);
        let report = v.staged.as_ref().unwrap().report();
        assert_eq!(report.envelope, core::EnvelopeSuite::MlKem1024P384Aes256);
        assert!(report.requires_review());
    });
    click(cx, "read-report");
    assert_eq!(cx.pending_prompt().unwrap().0, "Sender report");
    cx.simulate_prompt_answer("Go back");
    cx.run_until_parked();
    assert!(!cx.did_prompt_for_new_path());
    assert!(!out.exists());
    fs::write(input, b"changed since review").unwrap();
    click(cx, "approve");
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert!(!out.exists());
    let existing = dir.path().join("existing.txt");
    fs::write(&existing, b"preserve").unwrap();
    click(cx, "approve");
    save_to(cx, &existing);
    assert!(fs::read(existing).unwrap() == b"preserve");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review && v.staged.is_some());
        assert!(v.error.is_some());
    });
    click(cx, "approve");
    cx.simulate_new_path_selection(|_| Some(out.clone()));
    cx.run_until_parked();
    assert!(fs::read(out).unwrap() == include_bytes!("../../../testdata/packages/message.txt"));
    assert_eq!(fs::read(profile).unwrap(), unavailable);
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Done));
}

fn check_replacement_banners(view: &Entity<Desktop>, cx: &mut VisualTestContext, input: &Path) {
    let normal = cx.update(|_, cx| gpui_component::Theme::global(cx).font_size);
    for selected in [false, true] {
        if selected {
            cx.update(|_, cx| view.update(cx, |v, cx| v.selected_file(input.to_path_buf(), cx)));
        }
        for font_size in [normal, normal * 1.25] {
            cx.update(|_, cx| {
                gpui_component::Theme::update(cx, |theme| theme.font_size = font_size)
            });
            for (width, height) in [(1010., 730.), (570., 440.)] {
                cx.simulate_resize(size(px(width), px(height)));
                cx.run_until_parked();
                let text = element_bounds(cx, "info-text").unwrap();
                let footer = element_bounds(cx, "run-file").unwrap();
                assert!(
                    text.right() < px(width),
                    "banner overflow at {width}: {text:?}"
                );
                assert!(
                    text.size.height > font_size * 1.5,
                    "expected wrapped instructions: {text:?}"
                );
                assert!(text.bottom() < footer.top() && footer.bottom() <= px(height));
            }
        }
    }
    cx.update(|_, cx| {
        gpui_component::Theme::update(cx, |theme| theme.font_size = normal);
        view.update(cx, |v, cx| {
            v.info = None;
            v.set_error(
                anyhow::anyhow!(
                    "Check the selected archive and the destination folder before trying again. "
                        .repeat(3)
                ),
                cx,
            );
        });
    });
    cx.run_until_parked();
    let error = element_bounds(cx, ("error-text", 0usize)).unwrap();
    assert!(error.right() < px(570.) && error.size.height > normal * 1.5);
    cx.simulate_resize(size(px(1010.), px(730.)));
    cx.run_until_parked();
}

fn restore_fixture_vault(view: &Entity<Desktop>, cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::Restore, w, cx);
            v.vault = true;
        })
    });
    cx.run_until_parked();
    set_field(view, cx, "name", "Restored identity");
    paste_words(view, cx, 0, &format!("{}art", "abandon ".repeat(23)));
    set_field(view, cx, "pass", "temporary fixture vault");
    set_field(view, cx, "repeat", "temporary fixture vault");
    click(cx, "setup-next");
    click(cx, "enroll");
}

#[gpui::test]
fn restored_vault_recovers_an_archive_and_reads_it_again_with_daily_credentials(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("old archive.moose");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/signed-v1.moose"),
    )
    .unwrap();
    let launch = Launch {
        file: None,
        home: Some(dir.path().into()),
        identity: None,
        stdout: false,
    };
    let (view, cx) = desk(cx, launch);
    restore_fixture_vault(&view, cx);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Archive), "{:?}", v.error);
        assert!(v.restored.is_some());
        assert!(
            v.info
                .as_deref()
                .unwrap()
                .ends_with("recover an archive here.")
        );
    });
    check_replacement_banners(&view, cx, &input);
    let restored = dir.path().join("restored.moose");
    set_staging_limit(&view, cx, "1 MB");
    collapse_limit(cx);
    click(cx, "run-file");
    assert!(element_bounds(cx, "staging-limit").is_some());
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .error
                .as_deref()
                .unwrap()
                .contains("whole number")
        )
    });
    // Length of the complete MOOSEPK payload in signed-v1.moose, including both signatures.
    retry_at_exact_staging_limit(&view, cx, &restored, 23_726);
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).staged.as_ref().unwrap().report().envelope,
            core::EnvelopeSuite::MlKem1024P384Aes256
        )
    });
    click(cx, "approve");
    save_to(cx, &restored);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.screen == Screen::Done, "{:?}", v.error);
            assert!(v.restored.is_none());
            v.navigate(Screen::File(Mode::Open), w, cx);
            v.selected_file(restored, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary fixture vault");
    let plain = dir.path().join("plain.txt");
    assert!(element_bounds(cx, "staging-limit").is_none());
    assert!(element_bounds(cx, "limit-summary").is_none());
    cx.update(|_, cx| assert!(view.read(cx).draft.staging_limit_text(cx).is_empty()));
    retry_at_exact_staging_limit(
        &view,
        cx,
        &plain,
        include_bytes!("../../../testdata/packages/message.txt").len(),
    );
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).staged.as_ref().unwrap().report().envelope,
            core::EnvelopeSuite::MlKem1024P384Aes256
        )
    });
    click(cx, "approve");
    save_to(cx, &plain);
    assert_eq!(
        fs::read(plain).unwrap(),
        include_bytes!("../../../testdata/packages/message.txt")
    );
}

#[gpui::test]
fn contact_retirement_shows_the_root_and_device_for_the_reused_alias(tcx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    let pass = || Some("disposable test vault".into());
    let create = |name| {
        Profile::create(
            home.path(),
            name,
            &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
            pass(),
        )
        .unwrap()
    };
    let observer = create("Observer");
    let previous = create("Previous contact");
    let current = create("Replacement contact");
    let import = |contact: &Profile| {
        let card = contact
            .introduction(&contact.unlock(pass()).unwrap())
            .unwrap();
        observer.import(&card, Some("Client")).unwrap();
    };
    import(&previous);
    observer
        .retire_checked(
            "Client",
            previous.card.head(),
            core::Retirement::ExposedIdentity,
        )
        .unwrap();
    import(&current);
    let active_contact = observer
        .contacts()
        .unwrap()
        .resolve("Client")
        .unwrap()
        .0
        .clone();
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(home.path().into()),
            identity: Some(observer.card.fingerprint().into()),
            file: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(900.), px(1050.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(Mode::Share), w, cx)));
    cx.run_until_parked();
    let retired = previous.card.fingerprint();
    cx.update(|_, cx| {
        let people = &view.read(cx).people;
        assert_eq!(people[0].name, people[1].name);
        assert_ne!(people[0].label(), people[1].label());
    });
    click(cx, format!("renew-{retired}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.selected_person.as_deref(), Some(retired));
        assert_eq!(
            v.people
                .iter()
                .find(|p| p.id == retired)
                .unwrap()
                .status
                .readiness,
            core::ContactReadiness::Retired
        );
    });
    assert!(element_bounds(cx, "verify").is_none());
    click(cx, "replacement-card");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::ImportCard));
    click(cx, "back-draft");
    click(cx, format!("renew-{active_contact}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.selected_person.as_ref(), Some(&active_contact));
        assert!(!v.public_details);
    });
    click(cx, "retire-contact");
    check_reader(cx, "Contact fingerprint", current.card.fingerprint());
    for (field, expected) in [
        ("Contact fingerprint", current.card.fingerprint()),
        ("Selected device code", current.card.head()),
    ] {
        click(cx, field);
        cx.update(|_, cx| {
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some(expected)
            );
            assert!(view.read(cx).screen == Screen::RetireContact);
        });
    }
    assert!(
        !observer
            .contacts()
            .unwrap()
            .by_root(current.card.fingerprint())
            .unwrap()
            .retired()
    );
}

fn check_reader(cx: &mut VisualTestContext, label: &'static str, expected: &str) {
    cx.update(|w, _| {
        let copy = gpui_base::test_support::find(w, &[], &label.into()).unwrap();
        assert_eq!(copy.description(), Some(label));
        let action = if label == "Device code" {
            "Copy device code"
        } else {
            "Copy fingerprint"
        };
        assert_eq!(copy.label(), Some(action));
        let columns = if w.viewport_size().width < px(980.) {
            4
        } else {
            8
        };
        let mut previous: Option<Bounds<Pixels>> = None;
        for i in 1..=16usize {
            let group = gpui_base::test_support::find(w, &[], &(label, i).into())
                .unwrap_or_else(|| panic!("missing {label} group {i}"));
            let digits = &expected[4 * (i - 1)..4 * i];
            assert_eq!(
                group.label().unwrap(),
                format!("{label} group {i} of 16, {digits}")
            );
            assert_eq!(group.checked(), Some(false));
            let bounds = group.bounds();
            assert!(bounds.right() <= w.viewport_size().width);
            if let Some(prev) = previous {
                if (i - 1).is_multiple_of(columns) {
                    assert!(bounds.top() >= prev.bottom());
                } else {
                    assert_eq!(bounds.top(), prev.top());
                    assert!(bounds.left() >= prev.right());
                }
            }
            previous = Some(bounds);
        }
    });
}

#[gpui::test]
fn paper_backup_and_recovery_show_the_same_fingerprint(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(cx, first_launch(&home));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Create, w, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "name", "River");
    click(cx, "setup-next");
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    let words = cx.update(|_, cx| {
        view.read(cx)
            .enrollment
            .as_ref()
            .unwrap()
            .backup_words()
            .clone()
    });
    let fingerprint = Recovery::derive(&words).unwrap().fingerprint();
    let label = "Public fingerprint";
    check_reader(cx, label, &fingerprint);
    let last = (label, 16usize);
    assert!(element_bounds(cx, last).unwrap().bottom() > px(440.));
    tab_to(cx, label, 16);
    next_frame(cx);
    let copy = element_bounds(cx, label).unwrap();
    assert!(
        copy.bottom() <= px(440.) && copy.right() <= px(570.),
        "Copy is offscreen at {copy:?}"
    );
    // Scrolling back to the paper words must work while Copy still has focus.
    cx.simulate_event(gpui::ScrollEvent {
        position: copy.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(260.))),
        ..Default::default()
    });
    next_frame(cx);
    assert!(element_bounds(cx, label).unwrap().bottom() > px(440.));
    cx.simulate_keystrokes("tab");
    for _ in 1..16 {
        cx.simulate_keystrokes("right");
    }
    next_frame(cx);
    let bounds = element_bounds(cx, last).unwrap();
    assert!(bounds.bottom() <= px(440.) && bounds.right() <= px(570.));
    assert!(bounds.top() >= px(0.));
    cx.simulate_keystrokes("shift-tab");
    press_enter(cx);
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some(fingerprint.as_str())
        );
    });
    cx.simulate_resize(size(px(1010.), px(1050.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Restore, w, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "name", "River");
    paste_words(&view, cx, 0, &words.to_string());
    click(cx, "setup-next");
    check_reader(cx, "Recovered fingerprint", &fingerprint);
    assert!(!home.exists());
}

#[gpui::test]
fn fingerprint_groups_follow_keyboard_focus_and_resize(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let owner = fixture_profile(dir.path(), "Owner");
    let (view, cx) = desk(cx, first_launch(dir.path()));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Identity, w, cx)));
    cx.simulate_resize(size(px(1010.), px(730.)));
    cx.run_until_parked();
    let label = "Public fingerprint";
    check_reader(cx, label, owner.card.fingerprint());
    check_reader(cx, "Device code", owner.card.head());
    tab_to(cx, label, 16);
    cx.simulate_keystrokes("tab");
    press_enter(cx);
    let check_position = |cx: &mut VisualTestContext, i: usize| {
        next_frame(cx);
        cx.update(|w, _| {
            let group = gpui_base::test_support::find(w, &[], &(label, i).into()).unwrap();
            assert_eq!(group.focused(), Some(true));
            assert_eq!(group.checked(), Some(true));
            assert!(group.bounds().top() >= px(0.));
            assert!(group.bounds().bottom() <= w.viewport_size().height);
        });
    };
    check_position(cx, 1);
    cx.simulate_keystrokes("tab");
    cx.update(|w, _| {
        let copy = gpui_base::test_support::find(w, &[], &"Device code".into()).unwrap();
        assert_eq!(copy.focused(), Some(true));
    });
    cx.simulate_keystrokes("shift-tab");
    check_position(cx, 1);
    for i in 2..=9 {
        cx.simulate_keystrokes("right");
        check_position(cx, i);
    }
    cx.simulate_resize(size(px(570.), px(440.)));
    check_position(cx, 9);
    cx.simulate_keystrokes("left");
    check_position(cx, 8);
    for i in 9..=16 {
        cx.simulate_keystrokes("right");
        check_position(cx, i);
    }
    cx.simulate_keystrokes("tab shift-tab");
    check_position(cx, 16);
    press_enter(cx);
    check_reader(cx, label, owner.card.fingerprint());
}

#[gpui::test]
fn fingerprint_and_device_code_have_independent_highlights_and_copy_actions(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let owner = fixture_profile(dir.path(), "Owner");
    let other = fixture_profile(dir.path(), "Other identity");
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: Some(owner.card.fingerprint().into()),
            file: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Identity, w, cx)));
    let highlighted = |cx: &mut VisualTestContext, label: &'static str, group: usize| {
        cx.update(|w, _| {
            gpui_base::test_support::find(w, &[], &(label, group).into())
                .unwrap()
                .checked()
                == Some(true)
        })
    };
    for (width, columns) in [(570., 4usize), (1010., 8)] {
        cx.simulate_resize(size(px(width), px(730.)));
        cx.run_until_parked();
        let first = element_bounds(cx, ("Device code", 1usize)).expect("group 1");
        let next = element_bounds(cx, ("Device code", columns + 1)).unwrap();
        let last = element_bounds(cx, ("Device code", 16usize)).unwrap();
        assert_eq!(first.left(), next.left());
        assert!(next.top() >= first.bottom() && last.right() <= px(width));
        if columns == 4 {
            assert!(!highlighted(cx, "Device code", 6));
            click(cx, ("Device code", 6usize));
        }
        assert!(
            highlighted(cx, "Device code", 6),
            "keep the reading position across resizes"
        );
    }
    click(cx, ("Device code", 7usize));
    assert!(!highlighted(cx, "Device code", 6) && highlighted(cx, "Device code", 7));
    click(cx, ("Device code", 7usize));
    assert!(!highlighted(cx, "Device code", 7));
    click(cx, ("Device code", 16usize));
    let label = "Public fingerprint";
    click(cx, (label, 3usize));
    assert!(highlighted(cx, label, 3));
    click(cx, (label, 3usize));
    assert!(!highlighted(cx, label, 3));
    click(cx, (label, 4usize));
    for (field, expected) in [
        (label, owner.card.fingerprint()),
        ("Device code", owner.card.head()),
    ] {
        click(cx, field);
        assert!(highlighted(cx, label, 4) && highlighted(cx, "Device code", 16));
        cx.update(|_, cx| {
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some(expected)
            );
        });
    }
    click(
        cx,
        gpui::SharedString::from(format!("use-{}", other.card.fingerprint())),
    );
    assert!(!highlighted(cx, "Device code", 16));
    check_reader(cx, label, other.card.fingerprint());
}

#[gpui::test]
fn arrow_keys_move_the_owner_highlight_only_inside_the_code(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    Profile::create(
        dir.path(),
        "Owner",
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        Some("fixture vault".into()),
    )
    .unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Identity, w, cx)));
    let check_position = |cx: &mut VisualTestContext, expected: usize, focused: bool| {
        cx.update(|w, _| {
            for i in 1..=16usize {
                let button =
                    gpui_base::test_support::find(w, &[], &("Device code", i).into()).unwrap();
                assert_eq!(
                    button.checked(),
                    Some(i == expected),
                    "highlight on group {expected}"
                );
                assert_eq!(
                    button.focused(),
                    Some(focused && i == expected),
                    "focus on group {i}"
                );
            }
        });
    };
    for (width, columns) in [(570., 4usize), (1010., 8)] {
        cx.simulate_resize(size(px(width), px(730.)));
        cx.run_until_parked();
        click(cx, ("Device code", columns));
        cx.simulate_keystrokes("right");
        check_position(cx, columns + 1, true);
        cx.simulate_keystrokes("left");
        check_position(cx, columns, true);
    }
    for key in ["shift-right", "down"] {
        cx.simulate_keystrokes(key);
        check_position(cx, 8, true);
    }
    cx.simulate_keystrokes("tab right");
    check_position(cx, 8, false);
    cx.simulate_keystrokes("shift-tab left left");
    check_position(cx, 6, true);
    // Clearing the mark should leave a single tab stop at the reading position.
    click(cx, ("Device code", 6usize));
    cx.simulate_keystrokes("tab shift-tab right");
    check_position(cx, 7, true);
    click(cx, ("Device code", 1usize));
    cx.simulate_keystrokes("left");
    check_position(cx, 1, true);
    click(cx, ("Device code", 16usize));
    cx.simulate_keystrokes("right");
    check_position(cx, 16, true);

    let first = ("Device code", 1usize);
    let last_row = ("Device code", 13usize);
    click(cx, first);
    check_position(cx, 1, true);
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    assert!(element_bounds(cx, last_row).unwrap().bottom() > px(440.));
    for _ in 1..13 {
        cx.simulate_keystrokes("right");
    }
    next_frame(cx);
    check_position(cx, 13, true);
    let active = element_bounds(cx, last_row).unwrap();
    assert!(
        active.bottom() <= px(440.),
        "highlight moved off screen: {active:?}"
    );
    cx.simulate_event(gpui::ScrollEvent {
        position: active.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-340.))),
        ..Default::default()
    });
    next_frame(cx);
    assert!(element_bounds(cx, first).unwrap().top() < px(0.));
    for _ in 1..13 {
        cx.simulate_keystrokes("left");
    }
    next_frame(cx);
    check_position(cx, 1, true);
    assert!(element_bounds(cx, first).unwrap().top() >= px(0.));
}

#[gpui::test]
fn contact_device_code_supports_typing_correction_and_paste(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("fixture vault".into());
    let create = |name| {
        Profile::create(
            dir.path(),
            name,
            &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
            pass(),
        )
        .unwrap()
    };
    let reader = create("Reader");
    let owner = create("Owner");
    let code = owner.card.head();
    reader
        .import(
            &owner.introduction(&owner.unlock(pass()).unwrap()).unwrap(),
            None,
        )
        .unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: Some(reader.card.fingerprint().into()),
            file: None,
            stdout: false,
        },
    );
    let open_contact = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Screen::Verify, w, cx);
                v.selected_person = Some(owner.card.fingerprint().to_owned());
            })
        });
        cx.run_until_parked();
    };
    open_contact(cx);
    cx.simulate_resize(size(px(1000.), px(1100.)));
    click(cx, "contact-details");
    check_reader(cx, "Contact fingerprint", owner.card.fingerprint());
    click(cx, ("Contact fingerprint", 16usize));
    click(cx, "verify");
    assert!(element_bounds(cx, "device-code-empty").is_some());
    cx.update(|_, cx| assert!(view.read(cx).people.iter().all(|p| !p.usable)));
    open_contact(cx);
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    cx.simulate_input(&code[..48]);
    next_frame(cx);
    let active = element_bounds(cx, ("device-group", 13usize)).unwrap();
    assert!(
        active.bottom() <= px(440.),
        "input moved off screen: {active:?}"
    );
    cx.simulate_input(&code[48..]);
    next_frame(cx);
    assert!(element_bounds(cx, "verify").unwrap().bottom() <= px(440.));
    click(cx, "clear-device-code");
    for (width, columns) in [(570., 4usize), (1010., 8)] {
        cx.simulate_resize(size(px(width), px(730.)));
        cx.run_until_parked();
        let first = element_bounds(cx, ("device-group", 1usize)).expect("numbered code groups");
        let end = element_bounds(cx, ("device-group", columns)).unwrap();
        let next = element_bounds(cx, ("device-group", columns + 1)).unwrap();
        assert_eq!(first.top(), end.top());
        assert_eq!(first.left(), next.left());
        assert!(next.top() >= first.bottom() && end.right() <= px(width));
        assert!(element_bounds(cx, "verify").unwrap().bottom() <= px(730.));
    }

    cx.simulate_keystrokes("a b c d backspace");
    cx.simulate_input("g");
    cx.run_until_parked();
    assert!(element_bounds(cx, "device-code-error").is_some());
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input(code);
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert!(element_bounds(cx, "fingerprints-match").is_none());
    click(cx, "verify");
    paste_device_code(cx, owner.card.fingerprint());
    assert!(element_bounds(cx, "device-code-is-fingerprint").is_some());
    click(cx, "verify");
    let mut typo = code.to_owned();
    typo.replace_range(20..21, if &code[20..21] == "0" { "1" } else { "0" });
    paste_device_code(cx, &typo);
    assert!(element_bounds(cx, "fingerprints-differ").is_some());
    assert!(element_bounds(cx, ("device-group-error", 6usize)).is_some());
    click(cx, ("device-group", 6usize));
    cx.simulate_input(&code[20..24]);
    cx.run_until_parked();
    assert!(
        element_bounds(cx, "fingerprints-match").is_some(),
        "typing replaces a highlighted group"
    );
    paste_device_code(cx, &typo);
    paste_into_group(cx, 6, &code[20..24]);
    assert!(
        element_bounds(cx, "fingerprints-match").is_some(),
        "pasting one group preserves all others"
    );
    for bad in [format!("{code}0"), format!("{code}é")] {
        paste_device_code(cx, &bad);
        assert!(element_bounds(cx, "device-code-error").is_some());
        assert!(element_bounds(cx, "fingerprints-match").is_none());
        click(cx, "verify");
    }
    click(cx, "clear-device-code");
    assert!(element_bounds(cx, "device-code-error").is_none());
    assert!(element_bounds(cx, "fingerprints-match").is_none());
    paste_into_group(cx, 1, &code[..32]);
    paste_into_group(cx, 10, &code[32..]);
    assert!(element_bounds(cx, "device-code-error").is_some());
    paste_into_group(cx, 9, &code[32..]);
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    click(cx, "clear-device-code");
    let formatted = ui::grouped(code).to_uppercase().replace(' ', " \r\n\t");
    paste_into_group(cx, 9, &formatted);
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    cx.update(|_, cx| assert!(view.read(cx).people.iter().all(|p| !p.usable)));
    click(cx, "verify");
    cx.update(|_, cx| assert!(view.read(cx).people.iter().any(|p| p.usable)));
    // The device may be retired by the CLI after comparison and before reconfirmation.
    open_contact(cx);
    paste_device_code(cx, code);
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    reader
        .retire_checked(owner.card.fingerprint(), code, core::Retirement::LostDevice)
        .unwrap();
    click(cx, "verify");
    assert!(element_bounds(cx, "fingerprints-match").is_none());
    assert!(element_bounds(cx, "device-code-retired").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(
            v.people[0].status.readiness,
            core::ContactReadiness::LostDevice
        );
        assert!(v.screen == Screen::Verify && v.error.is_some());
    });
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(Mode::Share), w, cx)));
    cx.run_until_parked();
    click(cx, format!("renew-{}", owner.card.fingerprint()));
    assert!(element_bounds(cx, "replacement-card").is_some());
    paste_device_code(cx, code);
    assert!(element_bounds(cx, "device-code-retired").is_some());
}

#[gpui::test]
fn receive_before_setup_keeps_existing_archives_accessible(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(cx, first_launch(&home));
    cx.run_until_parked();
    click(cx, "nav-people");
    assert!(
        element_bounds(cx, "receive-file").is_some(),
        "Contacts should offer Receive a file before setup"
    );
    click(cx, "receive-file");
    click(cx, "need-create");
    click(cx, "cancel-setup");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::ExportCard));
    click(cx, "receive-decrypt");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Open));
        assert!(v.draft.key == KeySource::Device);
    });
    click(cx, "nav-people");
    click(cx, "receive-file");
    click(cx, "receive-paper");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Open));
        assert!(v.draft.key == KeySource::Paper && v.paper.is_some());
    });
    assert!(!home.exists());
}

#[gpui::test]
fn receive_uses_the_chosen_identity_and_reveals_the_code(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let other = fixture_profile(&home, "Other");
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let create = || Profile::create(&home, "Work", &owner, Some("synthetic".into())).unwrap();
    let work = create();
    let (view, cx) = desk(cx, first_launch(&home));
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.run_until_parked();
    click(cx, "nav-people");
    click(cx, "receive-file");
    click(cx, format!("choose-{}", other.card.fingerprint()));
    set_field(&view, cx, "card-pass", "disposable");
    click(cx, "change-receiver");
    click(cx, format!("choose-{}", work.card.fingerprint()));
    check_reader(cx, "Public fingerprint", work.card.fingerprint());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.value("card-pass", cx).is_empty());
        assert_eq!(v.profile().unwrap().card.head(), work.card.head());
    });
    click(cx, ("Device code", 1usize));
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.simulate_keystrokes("right");
    next_frame(cx);
    let group = element_bounds(cx, ("Device code", 2usize)).unwrap();
    assert!(
        group.bottom() <= px(440.) && group.right() <= px(570.),
        "Device code must follow keyboard focus"
    );

    // Another client replaces the device under the same paper identity.
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.run_until_parked();
    fs::rename(work.path(), dir.path().join("previous")).unwrap();
    let replacement = create();
    set_field(&view, cx, "card-pass", "synthetic");
    click(cx, "export");
    assert!(
        !cx.did_prompt_for_new_path(),
        "Never export a different code from the one shown"
    );
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.as_deref().unwrap().contains("device code changed"));
        assert!(v.value("card-pass", cx).is_empty());
        assert_eq!(v.profile().unwrap().card.head(), replacement.card.head());
    });
}

#[gpui::test]
fn share_visits_contacts_without_consuming_the_draft_input(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let sender = fixture_profile(dir.path(), "Sender");
    fixture_profile(dir.path(), "Other");
    let (view, cx) = desk(
        cx,
        Launch {
            file: Some("-".into()),
            identity: Some(sender.card.fingerprint().into()),
            ..first_launch(dir.path())
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.run_until_parked();
    click(cx, "nav-home");
    click(cx, "desk-share");
    click(cx, "include-me");
    click(cx, "nav-people");
    assert!(
        element_bounds(cx, "back-draft").is_some(),
        "The sidebar must also keep the draft"
    );
    click(cx, "receive-file");
    assert!(element_bounds(cx, "change-receiver").is_none());
    assert!(element_bounds(cx, "receive-decrypt").is_none());
    click(cx, "nav-people");
    click(cx, "add-card");
    assert!(element_bounds(cx, "import-pipe").is_none());
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Share));
        assert!(v.has_piped_input() && !v.draft.retained);
    });
}

#[gpui::test]
fn first_share_checks_both_directions_independently(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let recipient_home = dir.path().join("recipient");
    let sender_home = dir.path().join("sender");
    let card = dir.path().join("river.contact");
    let (view, cx) = desk(tcx, first_launch(&recipient_home));
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.run_until_parked();
    click(cx, "nav-people");
    click(cx, "receive-file");
    click(cx, "need-create");
    finish_identity_setup(&view, cx, &recipient_home);
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::ExportCard));
    set_field(&view, cx, "card-pass", "temporary test vault");
    click(cx, "export");
    save_to(cx, &card);
    assert!(element_bounds(cx, ("Device code", 16usize)).is_some());
    let recipient = cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.value("card-pass", cx).is_empty());
        v.active_profile().unwrap()
    });
    let id = recipient.card.fingerprint();

    let sender = fixture_profile(&sender_home, "Alex");
    let input = dir.path().join("letters");
    fs::create_dir(&input).unwrap();
    fs::write(input.join("letter.txt"), b"hello").unwrap();
    let archive = dir.path().join("letters.moose");
    let (view, cx) = desk(tcx, first_launch(&sender_home));
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.drop_paths(std::slice::from_ref(&input), w, cx);
            assert!(v.people.is_empty());
        })
    });
    cx.run_until_parked();
    click(cx, "include-me");
    click(cx, "import-recipient");
    click(cx, "import");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.draft.paths.first(), Some(&input));
        assert!(!v.draft.retained && v.people.is_empty());
    });
    click(cx, "import-recipient");
    click(cx, "import");
    cx.simulate_path_prompt_response(|_| Some(vec![card]));
    cx.run_until_parked();
    paste_device_code(cx, sender.card.head());
    assert!(element_bounds(cx, "fingerprints-differ").is_some());
    click(cx, "verify");
    cx.update(|_, cx| assert!(view.read(cx).people.iter().all(|p| !p.usable)));
    click(cx, "back-draft");
    assert!(element_bounds(cx, "import-recipient").is_some());
    click(cx, format!("renew-{id}"));
    paste_device_code(cx, recipient.card.head());
    click(cx, "verify");
    click(cx, "back-draft");
    assert!(element_bounds(cx, "import-recipient").is_none());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.draft.paths.first(), Some(&input));
        assert!(v.draft.recipients.is_empty() && !v.draft.retained);
    });
    set_field(&view, cx, "pass", "synthetic");
    click(cx, "run-file");
    assert!(!cx.did_prompt_for_new_path() && !archive.exists());
    click(cx, format!("to-{id}"));
    click(cx, "run-file");
    save_to(cx, &archive);

    let (view, cx) = desk(
        tcx,
        Launch {
            file: Some(archive.clone()),
            ..first_launch(&recipient_home)
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary test vault");
    click(cx, "run-file");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .staged
                .as_ref()
                .unwrap()
                .report()
                .requires_review()
        )
    });
    let out = dir.path().join("received");
    assert!(element_bounds(cx, "show-contents").is_some());
    click(cx, "decline");
    assert!(!cx.did_prompt_for_new_path() && !out.exists());
    cx.update(|_, cx| assert!(view.read(cx).staged.is_none()));

    let sender_card = dir.path().join("alex.contact");
    let signer = sender.unlock(Some("synthetic".into())).unwrap();
    fs::write(&sender_card, sender.introduction(&signer).unwrap()).unwrap();
    click(cx, "nav-people");
    click(cx, "add-card");
    click(cx, "import");
    cx.simulate_path_prompt_response(|_| Some(vec![sender_card]));
    cx.run_until_parked();
    paste_device_code(cx, sender.card.head());
    click(cx, "verify");
    click(cx, "receive-file");
    click(cx, "receive-decrypt");
    cx.update(|_, cx| view.update(cx, |v, cx| v.selected_file(archive, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary test vault");
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        let report = v.staged.as_ref().unwrap().report();
        assert_eq!(report.trusted_name.as_deref(), Some("Alex"));
        assert!(!report.requires_review());
    });
    click(cx, "approve");
    save_to(cx, &out);
    assert!(fs::read(out.join("letter.txt")).unwrap() == b"hello");

    let omitted = dir.path().join("private.moose");
    sender
        .encrypt(
            &signer,
            b"personal".as_slice(),
            core::Destination::File(&omitted),
            "private.txt",
            &[],
            true,
        )
        .unwrap();
    let (view, cx) = desk(
        tcx,
        Launch {
            file: Some(omitted),
            ..first_launch(&recipient_home)
        },
    );
    set_field(&view, cx, "pass", "temporary test vault");
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.staged.is_none() && v.error.as_deref().unwrap().contains("new copy"));
    });
    assert!(element_bounds(cx, "approve").is_none());
    assert!(!cx.did_prompt_for_new_path() && !dir.path().join("private.txt").exists());
}

#[gpui::test]
fn sharing_uses_the_selected_contacts_name_and_retention_policy(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("temporary fixture vault".into());
    let profile = |name| {
        Profile::create(
            dir.path(),
            name,
            &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
            pass(),
        )
        .unwrap()
    };
    let alice = profile("Alice");
    let bob = profile("Bob");
    let a = alice.unlock(pass()).unwrap();
    let b = bob.unlock(pass()).unwrap();
    let bob_card = dir.path().join("bob.contact");
    fs::write(&bob_card, bob.introduction(&b).unwrap()).unwrap();
    bob.import(&alice.introduction(&a).unwrap(), None).unwrap();
    let alice_id = alice.card.fingerprint();
    bob.confirm_device(alice_id, alice.card.head()).unwrap();
    let input = dir.path().join("finance.txt");
    fs::write(&input, b"Quarterly forecast").unwrap();
    let launch = Launch {
        file: None,
        home: Some(dir.path().into()),
        identity: Some(alice.card.fingerprint().into()),
        stdout: false,
    };
    let (view, cx) = desk(cx, launch);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::People, w, cx);
            v.import_card(Some(bob_card.clone()), None, w, cx);
        })
    });
    cx.run_until_parked();
    paste_device_code(cx, &alice_id[..63]);
    cx.run_until_parked();
    assert!(element_bounds(cx, "fingerprints-match").is_none());
    assert!(element_bounds(cx, "fingerprints-differ").is_none());
    paste_device_code(cx, alice_id);
    cx.run_until_parked();
    assert!(element_bounds(cx, "fingerprints-differ").is_some());
    cx.update(|w, cx| view.update(cx, |v, cx| v.verify(w, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Verify && v.error.is_some());
        assert!(v.people.iter().all(|p| !p.usable));
    });
    cx.update(|w, cx| {
        view.update(cx, |v, cx| v.import_card(Some(bob_card), None, w, cx));
    });
    cx.run_until_parked();
    click(cx, "verify");
    assert!(element_bounds(cx, "device-code-empty").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Verify && v.error.is_none());
    });
    paste_device_code(cx, &ui::grouped(bob.card.head()));
    cx.run_until_parked();
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    cx.update(|_, cx| assert!(view.read(cx).people.iter().all(|p| !p.usable)));
    click(cx, "verify");
    set_field(&view, cx, "contact-search", "other colleague");
    cx.run_until_parked();
    assert!(element_bounds(cx, "contacts-no-results").is_some());
    set_field(
        &view,
        cx,
        "contact-search",
        &ui::grouped(bob.card.fingerprint()),
    );
    cx.run_until_parked();
    assert!(element_bounds(cx, "contacts-no-results").is_none());
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.screen == Screen::People);
            v.navigate(Screen::File(Mode::Share), w, cx);
            assert!(v.people.iter().any(|p| p.name == "Bob" && p.usable));
            v.draft.recipients.insert(bob.card.fingerprint().into());
            v.draft.retained = false;
            v.draft.details = true;
            v.selected_file(input, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary fixture vault");
    set_field(&view, cx, "display", "forecast.txt");
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    let audience = element_bounds(cx, "shared-copy").unwrap();
    let footer = element_bounds(cx, "run-file").unwrap();
    let pointer = gpui::point(px(300.), px(280.));
    cx.simulate_mouse_move(pointer, None, Modifiers::none());
    cx.simulate_event(gpui::ScrollEvent {
        position: pointer,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-70.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, "shared-copy").unwrap().origin.y < audience.origin.y);
    assert_eq!(element_bounds(cx, "run-file").unwrap(), footer);
    assert!(footer.bottom() <= px(440.));
    click(cx, "run-file");
    let out = dir.path().join("parcel.moose");
    save_to(cx, &out);
    assert!(element_bounds(cx, "test-recovery").is_none());
    let encrypted = fs::read(out).unwrap();
    let checked = ReaderIdentity::daily(&bob, &b)
        .unwrap()
        .check_file(encrypted.as_slice())
        .unwrap();
    assert_eq!(checked.report().name, "forecast.txt");
    assert_eq!(checked.report().trusted_name.as_deref(), Some("Alice"));
    checked.report().require_verified().unwrap();
    assert!(
        ReaderIdentity::daily(&alice, &a)
            .unwrap()
            .check_file(encrypted.as_slice())
            .is_err()
    );
    // Switching the audience of an existing draft must also change the encrypted recipients.
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.selected_file(dir.path().join("finance.txt"), cx);
            v.draft.recipients.insert(bob.card.fingerprint().to_owned());
            v.draft.retained = false;
        });
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary fixture vault");
    let audience_bounds = |cx: &mut VisualTestContext| {
        ["personal-copy", "shared-copy"].map(|id| {
            let bounds = element_bounds(cx, id).unwrap();
            (bounds.left(), bounds.size.width)
        })
    };
    let before = audience_bounds(cx);
    click(cx, "personal-copy");
    assert_eq!(
        audience_bounds(cx),
        before,
        "switching audience moved the buttons"
    );
    click(cx, "run-file");
    let private = dir.path().join("personal.moose");
    save_to(cx, &private);
    let encrypted = fs::read(private).unwrap();
    assert!(
        ReaderIdentity::daily(&alice, &a)
            .unwrap()
            .check_file(encrypted.as_slice())
            .is_ok()
    );
    assert!(
        ReaderIdentity::daily(&bob, &b)
            .unwrap()
            .check_file(encrypted.as_slice())
            .is_err()
    );
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::ExportCard, w, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "card-pass", "temporary fixture vault");
    cx.update(|w, cx| view.update(cx, |v, cx| v.export_card(w, cx)));
    cx.run_until_parked();
    let exported = dir.path().join("alice.contact");
    save_to(cx, &exported);
    assert_eq!(
        bob.import(&fs::read(exported).unwrap(), None)
            .unwrap()
            .fingerprint(),
        alice_id
    );
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::ExportCard));
}

#[gpui::test]
fn signed_share_reads_the_file_opened_at_selection(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("temporary fixture vault".into());
    let profile = |name, words: &bip39::Mnemonic| {
        Profile::create(dir.path(), name, &Recovery::derive(words).unwrap(), pass()).unwrap()
    };
    let alice_words = core::new_phrase().unwrap();
    let bob_words = core::new_phrase().unwrap();
    let alice = profile("Alice", &alice_words);
    let bob = profile("Bob", &bob_words);
    let device = bob.unlock(pass()).unwrap();
    alice
        .import(&bob.introduction(&device).unwrap(), None)
        .unwrap();
    alice
        .confirm_device(bob.card.fingerprint(), bob.card.head())
        .unwrap();
    bob.import(
        &alice.introduction(&alice.unlock(pass()).unwrap()).unwrap(),
        None,
    )
    .unwrap();
    bob.confirm_device(alice.card.fingerprint(), alice.card.head())
        .unwrap();
    let input = dir.path().join("forecast.txt");
    fs::write(&input, b"Selected forecast").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.active = Some(alice.card.fingerprint().into());
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.draft.recipients.insert(bob.card.fingerprint().into());
            v.set_inputs(vec![input.clone()], w, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary fixture vault");
    fs::rename(&input, dir.path().join("moved.txt")).unwrap();
    fs::write(&input, b"Replacement forecast").unwrap();
    click(cx, "run-file");
    let archive = dir.path().join("shared.moose");
    save_to(cx, &archive);
    assert!(element_bounds(cx, "test-recovery").is_some());
    click(cx, "test-recovery");
    // Bob can read this archive too, but his backup cannot prove Alice's paper works.
    paste_words(&view, cx, 0, &bob_words.to_string());
    click(cx, "run-file");
    cx.update(|_, cx| assert!(view.read(cx).staged.is_none()));
    paste_words(&view, cx, 0, &alice_words.to_string());
    click(cx, "run-file");
    assert!(element_bounds(cx, "recovery-checked").is_some());
    click(cx, "decline");
    assert!(!cx.did_prompt_for_new_path());
    let mut received = Vec::new();
    ReaderIdentity::daily(&bob, &device)
        .unwrap()
        .decrypt(
            fs::File::open(archive).unwrap(),
            core::Destination::Stream(&mut received),
            |report| {
                assert_eq!(report.name, "forecast.txt");
                report.require_verified()
            },
        )
        .unwrap();
    assert_eq!(received, b"Selected forecast");
}

#[gpui::test]
fn restoring_during_protection_resumes_the_original_file(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    // Generated by the last classic build with the public recovery test vector.
    let classic = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/identity/legacy-x25519/2acd97b0e978ff4bf0d38a5503e97d26d1585c38dd4485bae4bb14601ca69f20.profile");
    let old = dir.path().join(classic.file_name().unwrap());
    fs::copy(&classic, &old).unwrap();
    let source = dir.path().join("minutes.txt");
    fs::write(&source, b"Meeting minutes").unwrap();
    let launch = Launch {
        home: Some(dir.path().into()),
        file: None,
        identity: None,
        stdout: false,
    };
    let (view, cx) = desk(tcx, launch.clone());
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.profile().is_none() && v.error.is_none());
            assert!(v.empty_profile_folder());
            assert!(v.screen == Screen::Identity);
            v.navigate(Screen::File(Mode::Protect), w, cx);
            v.selected_file(source.clone(), cx);
        })
    });
    cx.run_until_parked();
    click(cx, "need-restore");
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.vault = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "name", "Alice");
    paste_words(&view, cx, 0, &core::new_phrase().unwrap().to_string());
    set_field(&view, cx, "pass", "vault test");
    set_field(&view, cx, "repeat", "vault test");
    click(cx, "setup-next");
    click(cx, "enroll");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Protect), "{:?}", v.error);
        assert_eq!(v.draft.paths.first(), Some(&source));
        assert!(v.restored.is_none());
    });
    set_field(&view, cx, "pass", "vault test");
    click(cx, "run-file");
    let protected = dir.path().join("minutes.moose");
    save_to(cx, &protected);
    let p = Profile::select(dir.path(), None).unwrap();
    let mut plain = Vec::new();
    ReaderIdentity::daily(&p, &p.unlock(Some("vault test".into())).unwrap())
        .unwrap()
        .decrypt(
            fs::File::open(protected).unwrap(),
            core::Destination::Stream(&mut plain),
            core::Report::require_verified,
        )
        .unwrap();
    assert_eq!(plain, b"Meeting minutes");
    let (reopened, cx) = desk(tcx, launch);
    cx.update(|_, cx| {
        let app = reopened.read(cx);
        assert!(app.error.is_none());
        assert_eq!(
            app.profile().unwrap().card.fingerprint(),
            p.card.fingerprint()
        );
    });
    assert_eq!(fs::read(old).unwrap(), fs::read(classic).unwrap());
}

#[gpui::test]
fn share_renews_both_checks_for_only_the_selected_contact(cx: &mut TestAppContext) {
    use core::{ContactReadiness, Renewal, test_support::at_time};
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("sender");
    let sender = fixture_profile(&home, "Sender");
    let recipient = fixture_profile(&root.path().join("recipient"), "River");
    let namesake = fixture_profile(&root.path().join("namesake"), "River");
    let id = recipient.card.fingerprint();
    let other = namesake.card.fingerprint();
    let device = recipient.unlock(Some("synthetic".into())).unwrap();
    let second = namesake.unlock(Some("synthetic".into())).unwrap();
    let issued = 1_800_000_000;
    let _start = at_time(issued);
    sender
        .import(&recipient.introduction(&device).unwrap(), None)
        .unwrap();
    sender.confirm_device(id, recipient.card.head()).unwrap();
    let _later = at_time(issued + 60);
    sender
        .import(
            &namesake.introduction(&second).unwrap(),
            Some("River at work"),
        )
        .unwrap();
    sender.confirm_device(other, namesake.card.head()).unwrap();
    let source = root.path().join("agenda.txt");
    fs::write(&source, b"meeting").unwrap();
    let (view, cx) = desk(cx, first_launch(&home));
    cx.simulate_resize(size(px(1000.), px(1100.)));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.selected_file(source.clone(), cx);
        })
    });
    cx.run_until_parked();
    click(cx, format!("to-{id}"));
    click(cx, format!("to-{other}"));
    click(cx, "include-me");
    let _expiry = at_time(issued + 30 * 86400);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(element_bounds(cx, format!("renew-{id}")).is_some());
    assert!(element_bounds(cx, format!("renew-before-{other}")).is_some());
    let out = root.path().join("blocked.moose");
    click(cx, "run-file");
    assert!(!cx.did_prompt_for_new_path() && !out.exists());
    click(cx, format!("renew-{id}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Verify);
        assert_eq!(v.selected_person.as_deref(), Some(id));
        let peer = v.people.iter().find(|p| p.id == id).unwrap();
        assert_eq!(
            peer.status.readiness,
            ContactReadiness::Renew(Renewal::Both)
        );
    });
    click(cx, "replacement-card");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.draft.recipients.contains(id) && v.draft.recipients.contains(other));
        assert_eq!(v.draft.paths.first(), Some(&source));
        assert!(!v.draft.retained);
    });
    click(cx, format!("renew-{id}"));
    let card = root.path().join("fresh.contact");
    let import = |cx: &mut VisualTestContext, bytes| {
        fs::write(&card, bytes).unwrap();
        click(cx, "replacement-card");
        cx.simulate_path_prompt_response(|_| Some(vec![card.clone()]));
        cx.run_until_parked();
    };
    let other_expiry = sender
        .contacts()
        .unwrap()
        .by_root(other)
        .unwrap()
        .snapshot()
        .unwrap()
        .1;
    import(cx, namesake.introduction(&second).unwrap());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.selected_person.as_deref() == Some(id));
    });
    assert_eq!(
        sender
            .contacts()
            .unwrap()
            .by_root(other)
            .unwrap()
            .snapshot()
            .unwrap()
            .1,
        other_expiry
    );
    import(cx, recipient.introduction(&device).unwrap());
    cx.update(|_, cx| {
        let v = view.read(cx);
        let peer = v.people.iter().find(|p| p.id == id).unwrap();
        assert_eq!(
            peer.status.readiness,
            ContactReadiness::Renew(Renewal::Confirmation)
        );
        assert!(!v.draft.recipients.contains(id));
    });
    assert!(element_bounds(cx, "replacement-card").is_none());
    click(cx, "back-draft");
    assert!(element_bounds(cx, format!("renew-{id}")).is_some());
    click(cx, format!("to-{id}"));
    cx.update(|_, cx| assert!(!view.read(cx).draft.recipients.contains(id)));
    click(cx, format!("renew-{id}"));
    assert!(element_bounds(cx, "replacement-card").is_none());
    paste_device_code(cx, recipient.card.head());
    click(cx, "verify");
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Share));
        assert_eq!(v.draft.paths, [source]);
        assert!(v.draft.file.is_some() && !v.draft.retained);
        assert!(!v.draft.recipients.contains(id) && v.draft.recipients.contains(other));
    });
    assert!(element_bounds(cx, format!("renew-before-{id}")).is_some());
    click(cx, format!("to-{id}"));
    set_field(&view, cx, "pass", "synthetic");
    click(cx, "run-file");
    save_to(cx, &out);
    assert!(out.is_file());
    assert!(element_bounds(cx, "test-recovery").is_none());
}

#[gpui::test]
fn share_card_refresh_preserves_confirmation_and_rechecks_at_save(cx: &mut TestAppContext) {
    use core::{ContactReadiness, Renewal, test_support::at_time};
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("sender");
    let sender = fixture_profile(&home, "Sender");
    let peer = fixture_profile(&root.path().join("peer"), "River");
    let id = peer.card.fingerprint();
    let device = peer.unlock(Some("synthetic".into())).unwrap();
    let issued = 1_800_000_007;
    let _start = at_time(issued);
    sender
        .import(&peer.introduction(&device).unwrap(), None)
        .unwrap();
    let _confirmed = at_time(issued + 120);
    sender.confirm_device(id, peer.card.head()).unwrap();
    let _before = at_time(issued + 30 * 86400 - 1);
    let source = root.path().join("agenda.txt");
    fs::write(&source, b"meeting").unwrap();
    let (view, cx) = desk(cx, first_launch(&home));
    cx.simulate_resize(size(px(570.), px(940.)));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.selected_file(source, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).people[0].guidance(),
            "Card expires first · 2027-02-14 08:00:07 UTC"
        );
    });
    click(cx, format!("to-{id}"));
    // The selection can expire between the timer tick and the save click.
    let _expired = at_time(issued + 30 * 86400);
    click(cx, "run-file");
    assert!(!cx.did_prompt_for_new_path());
    let action = element_bounds(cx, format!("renew-{id}")).unwrap();
    assert!(action.right() <= px(570.));
    click(cx, format!("renew-{id}"));
    let path = root.path().join("fresh.contact");
    fs::write(&path, peer.introduction(&device).unwrap()).unwrap();
    click(cx, "replacement-card");
    cx.simulate_path_prompt_response(|_| Some(vec![path]));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(
            v.info
                .as_deref()
                .is_some_and(|s| s.contains("confirmation is still valid"))
        );
    });
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(matches!(
            v.people[0].status.readiness,
            ContactReadiness::Ready {
                first: Renewal::Confirmation,
                ..
            }
        ));
        assert!(v.draft.recipients.is_empty());
    });
    click(cx, format!("to-{id}"));
    set_field(&view, cx, "pass", "synthetic");
    click(cx, "run-file");
    let _confirmation_expired = at_time(issued + 120 + 30 * 86400);
    let out = root.path().join("blocked.moose");
    save_to(cx, &out);
    assert!(!out.exists());
    cx.update(|_, cx| assert!(view.read(cx).error.is_some()));
    // A second client may complete the renewal while Contacts is open.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    click(cx, format!("renew-{id}"));
    sender.confirm_device(id, peer.card.head()).unwrap();
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.people[0].usable);
        assert!(
            !v.draft.recipients.contains(id),
            "Renewal still requires selection in Share"
        );
    });

    // A removed address book cannot silently turn sharing into a personal copy.
    click(cx, format!("to-{id}"));
    click(cx, "run-file");
    fs::remove_file(sender.path().with_extension("contacts")).unwrap();
    save_to(cx, &out);
    assert!(!out.exists());
    cx.update(|_, cx| assert!(view.read(cx).draft.recipients.is_empty()));
}

#[gpui::test]
fn a_conflicting_recipient_needs_verification_and_reselection(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let other_home = tempfile::tempdir().unwrap();
    let pass = || Some("vault test".into());
    let owner = || Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let alice = Profile::create(dir.path(), "Alice", &owner(), pass()).unwrap();
    let bob_owner =
        Recovery::derive(&core::parse_phrase(&format!("{}art", "abandon ".repeat(23))).unwrap())
            .unwrap();
    let bob = Profile::create(dir.path(), "Bob", &bob_owner, pass()).unwrap();
    let charlie = Profile::create(dir.path(), "Charlie", &owner(), pass()).unwrap();
    for person in [&bob, &charlie] {
        let card = person
            .introduction(&person.unlock(pass()).unwrap())
            .unwrap();
        alice.import(&card, None).unwrap();
        let id = person.card.fingerprint();
        alice.confirm_device(id, person.card.head()).unwrap();
    }
    let id = bob.card.fingerprint();
    let other = charlie.card.fingerprint();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: None,
            identity: Some(alice.card.fingerprint().into()),
            stdout: false,
        },
    );
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.draft.recipients.extend([id.to_owned(), other.to_owned()]);
        })
    });
    cx.run_until_parked();
    assert!(
        element_bounds(cx, format!("renew-before-{id}")).is_some(),
        "Share should show the next deadline"
    );
    let fork = Profile::create(other_home.path(), "Bob", &bob_owner, pass()).unwrap();
    alice
        .import(
            &fork.introduction(&fork.unlock(pass()).unwrap()).unwrap(),
            None,
        )
        .unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.refresh();
            assert!(v.people.iter().any(|p| p.id == id && p.conflict));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(
        element_bounds(cx, format!("renew-{id}")).is_some(),
        "Open the exact blocked contact from Share"
    );
    click(cx, format!("to-{id}"));
    cx.update(|_, cx| assert!(!view.read(cx).draft.recipients.contains(id)));
    click(cx, format!("to-{id}"));
    cx.update(|_, cx| {
        let selected = &view.read(cx).draft.recipients;
        assert_eq!(selected.len(), 1);
        assert!(selected.contains(other));
    });
    cx.simulate_resize(size(px(1080.), px(1300.)));
    cx.run_until_parked();
    click(cx, format!("renew-{id}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.selected_person.as_deref(), Some(id));
        assert_eq!(
            v.people
                .iter()
                .find(|p| p.id == id)
                .unwrap()
                .status
                .readiness,
            core::ContactReadiness::Conflict
        );
    });
    // A partial comparison of the replacement cannot resolve the conflict.
    let prefix = ui::grouped(&fork.card.head()[..12]);
    let branch = cx.update(|w, _| {
        [
            ElementId::from("compare-call"),
            ("compare-call", 1usize).into(),
        ]
        .into_iter()
        .find(|id| {
            gpui_base::test_support::find(w, &[], id)
                .unwrap()
                .label()
                .unwrap()
                .contains(&prefix)
        })
        .unwrap()
    });
    click(cx, branch);
    cx.simulate_input(&fork.card.head()[12..16]);
    click(cx, "confirm-set");
    assert!(element_bounds(cx, ("call-group", 5usize)).is_some());
    click(cx, "stop-call");
    let book = alice.contacts().unwrap();
    let unresolved = book.by_root(id).unwrap();
    assert!(unresolved.conflicted());
    assert_eq!(unresolved.selected_head(), Some(bob.card.head()));
    paste_device_code(cx, fork.card.head());
    click(cx, "verify");
    click(cx, "back-draft");
    cx.update(|_, cx| {
        let v = view.read(cx);
        let peer = v.people.iter().find(|p| p.id == id).unwrap();
        assert!(peer.usable);
        assert_eq!(peer.selected_head.as_deref(), Some(fork.card.head()));
        assert!(!v.draft.recipients.contains(id) && v.draft.recipients.contains(other));
    });

    // Another client can resolve a newer device while the save dialog is open.
    click(cx, format!("to-{id}"));
    let source = dir.path().join("agenda.txt");
    fs::write(&source, b"meeting").unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.selected_file(source, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "vault test");
    click(cx, "run-file");
    let new_home = tempfile::tempdir().unwrap();
    let newer = Profile::create(new_home.path(), "Bob", &bob_owner, pass()).unwrap();
    alice
        .import(
            &newer.introduction(&newer.unlock(pass()).unwrap()).unwrap(),
            None,
        )
        .unwrap();
    alice.confirm_device(id, newer.card.head()).unwrap();
    let out = dir.path().join("changed-device.moose");
    save_to(cx, &out);
    assert!(!out.exists(), "A different device requires a new selection");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some());
        assert!(!v.draft.recipients.contains(id) && v.draft.recipients.contains(other));
    });
}

#[gpui::test]
fn stdout_requires_the_updated_sender_report_even_for_an_empty_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let pass = || Some("vault test".into());
    let profile = Profile::create(dir.path(), "Alice", &owner, pass()).unwrap();
    let file = dir.path().join("empty.moose");
    profile
        .encrypt(
            &profile.unlock(pass()).unwrap(),
            &[][..],
            core::Destination::File(&file),
            "empty",
            &[],
            true,
        )
        .unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            file: Some(file),
            home: Some(dir.path().into()),
            identity: None,
            stdout: true,
        },
    );
    let pipe = cx.update(|_, cx| view.read(cx).stdout.clone().unwrap());
    set_field(&view, cx, "pass", "vault test");
    click(cx, "run-file");
    let other_home = tempfile::tempdir().unwrap();
    let fork = Profile::create(other_home.path(), "Alice", &owner, pass()).unwrap();
    profile
        .import(
            &fork.introduction(&fork.unlock(pass()).unwrap()).unwrap(),
            None,
        )
        .unwrap();
    assert!(!pipe.complete());
    click(cx, "approve");
    assert!(!pipe.complete());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review);
        assert!(
            v.staged
                .as_ref()
                .unwrap()
                .report()
                .warnings
                .contains(&core::WARN_CONFLICT)
        );
    });
    click(cx, "read-report");
    assert!(
        cx.pending_prompt()
            .unwrap()
            .1
            .contains("Identity records disagree")
    );
    cx.simulate_prompt_answer("Save unencrypted copy once…");
    cx.run_until_parked();
    assert!(pipe.complete());
}

#[gpui::test]
fn desktop_opens_a_cli_collection_using_only_paper(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("received.moose");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/collection-v1.moose"),
    )
    .unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().join("fresh")),
            file: Some(input),
            identity: None,
            stdout: false,
        },
    );
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.draft.key = KeySource::Paper;
            cx.notify();
        })
    });
    cx.run_until_parked();
    paste_words(&view, cx, 0, &format!("{}art", "abandon ".repeat(23)));
    let out = dir.path().join("Reopened");
    // The full tar stream counts, including headers and padding around the 21-byte file.
    retry_at_exact_staging_limit(&view, cx, &out, 2_048);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review, "{:?}", v.error);
        assert_eq!(
            v.staged
                .as_ref()
                .unwrap()
                .collection()
                .unwrap()
                .file_count(),
            1
        );
    });
    click(cx, "approve");
    save_to(cx, &out);
    assert_eq!(
        fs::read(out.join("message.txt")).unwrap(),
        include_bytes!("../../../testdata/packages/message.txt")
    );
}

#[gpui::test]
fn encryption_setup_error_keeps_the_file_available_for_retry(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profile");
    Profile::create(
        &home,
        "Sender",
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        Some("test vault".into()),
    )
    .unwrap();
    let input = dir.path().join("letter.txt");
    fs::write(&input, b"hello").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(home),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| view.update(cx, |v, cx| v.drop_paths(&[input], w, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "test vault");
    let archive = dir.path().join("letter.moose");
    for slot in 0..2 {
        for stream in [false, true] {
            let pipe = stream.then(std::sync::Arc::<crate::output::StdoutExport>::default);
            cx.update(|_, cx| view.update(cx, |v, _| v.stdout = pipe.clone()));
            core::test_support::fail_wrap_at(slot);
            click(cx, "run-file");
            if let Some(pipe) = pipe {
                assert!(!pipe.complete());
                // Even one published byte would make another attempt fail.
                pipe.write_to(&mut Vec::new(), |_| Ok(())).unwrap();
            } else {
                save_to(cx, &archive);
            }
            assert!(element_bounds(cx, "test-recovery").is_none());
            assert!(!archive.try_exists().unwrap());
            cx.update(|_, cx| {
                let v = view.read(cx);
                assert!(v.busy.is_none() && v.progress.is_none());
                assert!(v.screen == Screen::File(Mode::Protect));
                assert!(v.error.as_deref().is_some_and(|e| {
                    e.starts_with("could not obtain secure randomness for encryption")
                }));
            });
            core::test_support::assert_stage_released();
        }
    }
    cx.update(|_, cx| view.update(cx, |v, _| v.stdout = None));
    click(cx, "run-file");
    save_to(cx, &archive);
    assert!(archive.is_file());
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Done));
}

fn saved_recovery_copy<'a>(
    tcx: &'a mut TestAppContext,
    root: &Path,
) -> (Entity<Desktop>, &'a mut VisualTestContext, bip39::Mnemonic) {
    let home = root.join("profile");
    let words = core::new_phrase().unwrap();
    Profile::create(
        &home,
        "Sender",
        &Recovery::derive(&words).unwrap(),
        Some("test vault".into()),
    )
    .unwrap();
    let input = root.join("letter.txt");
    fs::write(&input, b"original letter").unwrap();
    let (view, cx) = desk(tcx, first_launch(&home));
    cx.update(|w, cx| view.update(cx, |v, cx| v.drop_paths(&[input], w, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "test vault");
    click(cx, "run-file");
    save_to(cx, &root.join("letter.moose"));
    (view, cx, words)
}

fn assert_empty_paper_entry(v: &Desktop, cx: &gpui::App) {
    let grid = v.paper.as_ref().unwrap().read(cx);
    assert!(grid.inputs.iter().all(|i| i.read(cx).text().len() == 0));
}

#[gpui::test]
fn recovery_test_requires_fresh_paper_and_explicit_export(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (view, cx, words) = saved_recovery_copy(tcx, root);
    let source = root.join("letter.txt");
    let archive = root.join("letter.moose");
    let encrypted = fs::read(&archive).unwrap();
    let profile = Profile::select(&root.join("profile"), None).unwrap().path();
    let before = fs::read(&profile).unwrap();
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    let action = element_bounds(cx, "test-recovery").unwrap();
    assert!(action.right() <= px(570.) && action.bottom() <= px(440.));
    click(cx, "test-recovery");
    assert!(element_bounds(cx, "This device").is_none());
    assert!(element_bounds(cx, "choose-file").is_none());
    cx.simulate_resize(size(px(1000.), px(980.)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Open));
        assert!(v.receipt.is_none() && v.staged.is_none() && v.restored.is_none());
        assert!(!v.fields.contains_key("pass"));
        assert_empty_paper_entry(v, cx);
    });
    click(cx, "run-file");
    assert!(element_bounds(cx, "recovery-word-error").is_some());
    paste_words(&view, cx, 0, &core::new_phrase().unwrap().to_string());
    click(cx, "run-file");
    assert!(element_bounds(cx, "recovery-checked").is_none());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.staged.is_none());
    });
    assert!(!cx.did_prompt_for_new_path());
    paste_words(&view, cx, 0, &words.to_string());
    click(cx, "run-file");
    assert!(element_bounds(cx, "recovery-checked").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review && v.paper.is_none());
        v.staged
            .as_ref()
            .unwrap()
            .report()
            .require_verified()
            .unwrap();
    });
    assert!(!cx.did_prompt_for_new_path());
    click(cx, "approve");
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    click(cx, "approve");
    save_to(cx, &source);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.staged.is_some());
    });
    let out = root.join("comparison.txt");
    assert!(!out.exists());
    click(cx, "approve");
    save_to(cx, &out);
    assert!(fs::read(out).unwrap() == b"original letter");
    assert!(fs::read(source).unwrap() == b"original letter");
    assert!(fs::read(archive).unwrap() == encrypted);
    assert!(fs::read(profile).unwrap() == before);
    assert!(element_bounds(cx, "test-recovery").is_none());
}

#[gpui::test]
fn recovery_test_reopens_the_saved_path_and_rejects_damage(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (view, cx, words) = saved_recovery_copy(tcx, root);
    let archive = root.join("letter.moose");
    let moved = root.join("moved.moose");
    fs::rename(&archive, &moved).unwrap();
    click(cx, "test-recovery");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.staged.is_none() && v.paper.is_none());
    });
    fs::rename(&moved, &archive).unwrap();
    click(cx, "test-recovery");
    paste_words(&view, cx, 0, &words.to_string());
    // Losing the path during entry must invalidate the original open handle.
    fs::rename(&archive, &moved).unwrap();
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.staged.is_none());
        assert_empty_paper_entry(v, cx);
    });
    // Retry with a replacement that differs only in the final byte.
    paste_words(&view, cx, 0, &words.to_string());
    let mut damaged = fs::read(&moved).unwrap();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&archive, damaged).unwrap();
    cx.update(|w, cx| view.update(cx, |v, cx| v.drop_paths(&[moved], w, cx)));
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.draft.paths, [archive]);
        assert!(v.error.is_some() && v.staged.is_none());
    });
    assert!(element_bounds(cx, "recovery-checked").is_none());
    assert!(!cx.did_prompt_for_new_path());
    paste_words(&view, cx, 0, &words.to_string());
    click(cx, "cancel-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Home && v.paper.is_none() && v.staged.is_none());
    });
    assert_eq!(fs::read_dir(root).unwrap().count(), 4);
}

#[gpui::test]
fn recovery_test_rechecks_a_replacement_after_cancellation(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (view, cx, words) = saved_recovery_copy(tcx, root);
    let recipient = Profile::select(&root.join("profile"), None).unwrap();
    let other = fixture_profile(&root.join("other"), "Other");
    other
        .import(
            &recipient
                .introduction(&recipient.unlock(Some("test vault".into())).unwrap())
                .unwrap(),
            None,
        )
        .unwrap();
    other
        .confirm_device(recipient.card.fingerprint(), recipient.card.head())
        .unwrap();
    let archive = root.join("letter.moose");
    fs::remove_file(&archive).unwrap();
    other
        .encrypt(
            &other.unlock(Some("synthetic".into())).unwrap(),
            b"another letter".as_slice(),
            core::Destination::File(&archive),
            "other.txt",
            &[recipient.card.fingerprint().to_owned()],
            false,
        )
        .unwrap();
    click(cx, "test-recovery");
    paste_words(&view, cx, 0, &words.to_string());
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.file_action(w, cx);
            v.progress.as_ref().unwrap().cancel();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.staged.is_none() && v.screen == Screen::File(Mode::Open));
        assert_empty_paper_entry(v, cx);
    });
    assert!(element_bounds(cx, "recovery-checked").is_none());
    paste_words(&view, cx, 0, &words.to_string());
    click(cx, "run-file");
    cx.update(|_, cx| {
        let report = view.read(cx).staged.as_ref().unwrap().report();
        assert_eq!(report.fingerprint, other.card.fingerprint());
        assert!(report.requires_review());
    });
    assert!(element_bounds(cx, "recovery-checked").is_some());
    click(cx, "read-report");
    cx.simulate_prompt_answer("Go back");
    cx.run_until_parked();
    click(cx, "decline");
    assert!(!cx.did_prompt_for_new_path());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Home && v.paper.is_none() && v.staged.is_none());
    });
    assert_eq!(fs::read_dir(root).unwrap().count(), 4);
}

fn collection_sender(home: &Path) -> bip39::Mnemonic {
    #[cfg(unix)]
    if let Some(binary) = std::env::var_os("MOOSEOFT_TEST_CLI") {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/review_terminal.py");
        let output = std::process::Command::new("python3")
            .arg("-B")
            .arg(script)
            .arg(binary)
            .arg("--desktop-identity")
            .arg(home)
            .output()
            .unwrap();
        let words = zeroize::Zeroizing::new(output.stdout);
        assert!(output.status.success(), "CLI identity setup failed");
        return core::parse_phrase(std::str::from_utf8(&words).unwrap()).unwrap();
    }
    let words = core::new_phrase().unwrap();
    Profile::create(
        home,
        "Sender",
        &Recovery::derive(&words).unwrap(),
        Some("test vault".into()),
    )
    .unwrap();
    words
}

#[gpui::test]
fn desktop_protects_files_and_folders_dropped_on_the_desk(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profile");
    let words = collection_sender(&home);
    let text = dir.path().join("Letter");
    fs::write(&text, b"hello").unwrap();
    let photos = dir.path().join("Photos");
    fs::create_dir(&photos).unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(home),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| view.update(cx, |v, cx| v.drop_paths(&[text, photos], w, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Protect), "{:?}", v.error);
        assert_eq!(v.draft.collection.as_ref().unwrap().file_count(), 1);
    });
    set_field(&view, cx, "pass", "test vault");
    click(cx, "run-file");
    let cipher = dir.path().join("parcel.moose");
    save_to(cx, &cipher);
    assert!(
        element_bounds(cx, "test-recovery").is_some(),
        "encrypted folder receipt should offer a paper recovery test"
    );
    click(cx, "test-recovery");
    paste_words(&view, cx, 0, &words.to_string());
    click(cx, "run-file");
    assert!(element_bounds(cx, "recovery-checked").is_some());
    assert!(element_bounds(cx, "show-contents").is_some());
    let output = dir.path().join("opened");
    assert!(!output.exists() && !cx.did_prompt_for_new_path());
    click(cx, "approve");
    save_to(cx, &output);
    assert!(element_bounds(cx, "test-recovery").is_none());
    assert_eq!(fs::read(output.join("Letter")).unwrap(), b"hello");
    assert!(output.join("Photos").is_dir());
}

#[gpui::test]
fn paper_entry_keeps_copy_and_cut_off_the_clipboard(cx: &mut TestAppContext) {
    use gpui::ClipboardItem;
    use gpui_component::input::{Copy, Cut, SelectAll};
    let dir = tempfile::tempdir().unwrap();
    let (desk, cx) = desk(
        cx,
        Launch {
            file: None,
            home: Some(dir.path().into()),
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| desk.update(cx, |v, cx| v.navigate(Screen::Restore, w, cx)));
    cx.run_until_parked();
    paste_words(&desk, cx, 0, "test");
    click(cx, "word-visibility");
    cx.update(|w, cx| {
        desk.read(cx).paper.as_ref().unwrap().read(cx).inputs[0]
            .clone()
            .update(cx, |field, cx| field.focus(w, cx));
        cx.write_to_clipboard(ClipboardItem::new_string("previous".into()));
    });
    cx.dispatch_action(SelectAll);
    cx.dispatch_action(Copy);
    cx.dispatch_action(Cut);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("previous")
        );
        assert_eq!(
            desk.read(cx).paper.as_ref().unwrap().read(cx).inputs[0]
                .read(cx)
                .value()
                .as_str(),
            "test"
        );
    });
}

#[gpui::test]
fn recovery_word_grid_keeps_paper_order_and_validates_entry(cx: &mut TestAppContext) {
    use gpui::Focusable;
    let dir = tempfile::tempdir().unwrap();
    let (desk, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| desk.update(cx, |v, cx| v.navigate(Screen::Restore, w, cx)));

    for (width, columns) in [(570., 3usize), (1010., 4)] {
        cx.simulate_resize(size(px(width), px(1000.)));
        cx.run_until_parked();
        let first = element_bounds(cx, ("recovery-word", 1usize)).unwrap();
        let row_end = element_bounds(cx, ("recovery-word", columns)).unwrap();
        let next = element_bounds(cx, ("recovery-word", columns + 1)).unwrap();
        let last = element_bounds(cx, ("recovery-word", 24usize)).unwrap();
        assert_eq!(first.top(), row_end.top());
        assert_eq!(first.left(), next.left());
        assert!(next.top() >= first.bottom() && last.right() <= px(width));
        assert!(first.size.width >= px(100.) && first.size.height >= px(28.));
    }
    let inputs = cx.update(|_, cx| {
        desk.read(cx)
            .paper
            .as_ref()
            .unwrap()
            .read(cx)
            .inputs
            .clone()
    });
    let focused = |cx: &mut VisualTestContext, i: usize| {
        cx.update(|w, cx| inputs[i].read(cx).focus_handle(cx).is_focused(w))
    };
    set_field(&desk, cx, "name", "Restore test");
    click(cx, ("recovery-word", 1usize));
    cx.simulate_keystrokes("a b a n d o n tab");
    assert!(focused(cx, 1));
    click(cx, "setup-next");
    assert!(focused(cx, 1));
    assert!(element_bounds(cx, "recovery-word-error").is_some());

    paste_words(&desk, cx, 1, "misspelled");
    click(cx, "setup-next");
    assert!(focused(cx, 1));
    assert!(element_bounds(cx, "recovery-word-error").is_some());
    cx.simulate_keystrokes("shift-tab");
    assert!(focused(cx, 0));

    let words = core::new_phrase().unwrap();
    let backup = format!(
        "v1:\r\n{}",
        words.words().collect::<Vec<_>>().join("  \n\t")
    );
    paste_words(&desk, cx, 0, &backup);
    cx.update(|_, cx| {
        for (field, word) in inputs.iter().zip(words.words()) {
            assert_eq!(field.read(cx).value().as_str(), word);
        }
    });
    for (index, bad) in [
        (0, backup.replace("v1:", "v99:")),
        (0, format!("{backup} more")),
        (23, "two words".to_owned()),
    ] {
        paste_words(&desk, cx, index, &bad);
        assert!(element_bounds(cx, "recovery-word-error").is_some());
        click(cx, "setup-next");
        assert!(focused(cx, index));
        cx.update(|_, cx| assert!(desk.read(cx).enrollment.is_none()));
        cx.update(|_, cx| {
            for (field, expected) in inputs.iter().zip(words.words()) {
                assert_eq!(field.read(cx).value().as_str(), expected);
            }
        });
    }

    paste_words(&desk, cx, 0, &"abandon ".repeat(24));
    click(cx, "setup-next");
    assert!(element_bounds(cx, "recovery-word-error").is_some());
    cx.update(|_, cx| assert!(desk.read(cx).enrollment.is_none()));
    paste_words(&desk, cx, 0, &backup);
    click(cx, "setup-next");
    cx.update(|_, cx| {
        assert!(desk.read(cx).screen == Screen::Confirm);
        assert!(desk.read(cx).paper.is_none());
    });
}

#[gpui::test]
fn vault_fields_block_copy_and_cut_and_accept_paste(cx: &mut TestAppContext) {
    use gpui::ClipboardItem;
    use gpui_component::input::{Copy, Cut, Paste, SelectAll};
    let temp = tempfile::tempdir().unwrap();
    let (desk, cx) = desk(
        cx,
        Launch {
            home: Some(temp.path().into()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| {
        desk.update(cx, |v, cx| {
            v.navigate(Screen::Create, w, cx);
            v.vault = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    for key in ["pass", "repeat"] {
        set_field(&desk, cx, key, "disposable secret");
        cx.update(|w, cx| {
            desk.read(cx).fields[key]
                .clone()
                .update(cx, |input, cx| input.focus(w, cx));
            cx.write_to_clipboard(ClipboardItem::new_string("manager value".into()));
        });
        cx.dispatch_action(SelectAll);
        cx.dispatch_action(Copy);
        cx.dispatch_action(Cut);
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("manager value")
            );
            assert_eq!(desk.read(cx).value(key, cx), "disposable secret");
        });
        cx.dispatch_action(Paste);
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(desk.read(cx).value(key, cx), "manager value"));
    }
}

#[gpui::test]
fn restore_never_overwrites_an_existing_vault(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let words = format!("{}art", "abandon ".repeat(23));
    let id = Recovery::from_paper(&words).unwrap().fingerprint();
    let installed = Profile::create(
        dir.path(),
        "Installed",
        &Recovery::from_paper(&words).unwrap(),
        Some("original pass".into()),
    )
    .unwrap();
    let original = fs::read(installed.path()).unwrap();
    let launch = Launch {
        file: None,
        home: Some(dir.path().into()),
        identity: Some(id.clone()),
        stdout: false,
    };
    let (view, cx) = desk(cx, launch);
    cx.simulate_resize(size(px(1000.), px(1000.)));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::Restore, w, cx);
            v.vault = true;
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "name", "Replacement");
    paste_words(&view, cx, 0, &words);
    set_field(&view, cx, "pass", "public fixture");
    set_field(&view, cx, "repeat", "public fixture");
    click(cx, "setup-next");
    click(cx, "enroll");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .error
                .as_deref()
                .is_some_and(|s| s.contains("new profile folder"))
        )
    });
    assert_eq!(fs::read(installed.path()).unwrap(), original);
}

#[gpui::test]
fn policy_status_only_shows_the_locally_verified_recovery_device(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("disposable vault".into());
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let old = Profile::create(&dir.path().join("old"), "Recovery", &owner, pass()).unwrap();
    let new = Profile::create_replacement(
        &dir.path().join("new"),
        "Recovery",
        &owner,
        pass(),
        Some(old.card.head()),
    )
    .unwrap();
    let home = dir.path().join("work");
    let mut work = Profile::create(
        &home,
        "Work",
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        pass(),
    )
    .unwrap();
    let card = |profile: &Profile| {
        profile
            .introduction(&profile.unlock(pass()).unwrap())
            .unwrap()
    };
    work.import(&card(&old), None).unwrap();
    work.confirm_device("Recovery", old.card.head()).unwrap();
    let policy = owner.sign_company_policy(&old.card, 1).unwrap();
    work.install_company_policy(&policy, &owner.fingerprint())
        .unwrap();
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(home),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(900.), px(900.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(Mode::Share), w, cx)));
    cx.run_until_parked();
    assert!(element_bounds(cx, "company-audience").is_some());
    assert!(element_bounds(cx, "import-recipient").is_some());
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::CompanyPolicy, w, cx)));
    let tick = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
    };
    let label = "Locally verified recovery device code";
    let check = |cx: &mut VisualTestContext, expected: &str| {
        assert!(element_bounds(cx, "recovery-device-warning").is_none());
        click(cx, label);
        cx.update(|_, cx| {
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some(expected)
            );
        });
    };
    tick(cx);
    check_reader(cx, "Signing authority", &owner.fingerprint());
    check(cx, old.card.head());
    work.import(&card(&new), None).unwrap();
    tick(cx);
    assert!(element_bounds(cx, label).is_none());
    assert!(element_bounds(cx, "recovery-device-warning").is_some());
    // A locally managed policy locks the check box even when renewal is due.
    let source = dir.path().join("agenda.txt");
    fs::write(&source, b"meeting").unwrap();
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.selected_file(source, cx);
        })
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, format!("renew-{}", old.card.fingerprint())).is_some());
    click(cx, "run-file");
    assert!(!cx.did_prompt_for_new_path());
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .error
                .as_deref()
                .is_some_and(|e| e.contains("Recovery"))
        )
    });
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::CompanyPolicy, w, cx)));
    work.confirm_device("Recovery", new.card.head()).unwrap();
    tick(cx);
    check(cx, new.card.head());

    fs::remove_file(work.path().with_extension("contacts")).unwrap();
    tick(cx);
    assert!(element_bounds(cx, label).is_none());
    assert!(element_bounds(cx, "recovery-device-warning").is_some());
}

#[gpui::test]
fn policy_signing_validates_authority_words_before_saving(tcx: &mut TestAppContext) {
    use gpui::Focusable;
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("disposable vault".into());
    let words = core::new_phrase().unwrap();
    let owner = Recovery::derive(&words).unwrap();
    let signer = Profile::create(dir.path(), "IT", &owner, pass()).unwrap();
    let other_words = core::new_phrase().unwrap();
    let recipient = Profile::create(
        dir.path(),
        "Custodian",
        &Recovery::derive(&other_words).unwrap(),
        pass(),
    )
    .unwrap();
    signer
        .import(
            &recipient
                .introduction(&recipient.unlock(pass()).unwrap())
                .unwrap(),
            None,
        )
        .unwrap();
    signer
        .confirm_device("Custodian", recipient.card.head())
        .unwrap();
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(dir.path().into()),
            identity: Some(owner.fingerprint()),
            file: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1000.), px(1000.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::IssuePolicy, w, cx)));
    cx.run_until_parked();
    check_reader(cx, "Signing authority", &owner.fingerprint());
    set_field(&view, cx, "policy-recipient", "Custodian");
    set_field(&view, cx, "revision", "2");
    let incomplete = words.words().take(23).collect::<Vec<_>>().join(" ");
    let policy = dir.path().join("split.policy");
    let empty_grid = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let v = view.read(cx);
            let grid = v.paper.as_ref().unwrap().read(cx);
            assert!(grid.inputs.iter().all(|input| {
                let input = input.read(cx);
                input.presentation().is_masked() && input.text().len() == 0
            }));
        });
    };
    empty_grid(cx);
    paste_words(&view, cx, 0, &incomplete);
    click(cx, "issue-policy");
    assert!(
        !cx.did_prompt_for_new_path(),
        "word 24 must be supplied before choosing a destination"
    );
    assert!(element_bounds(cx, "recovery-word-error").is_some());
    cx.update(|w, cx| {
        let grid = view.read(cx).paper.as_ref().unwrap().read(cx);
        assert!(grid.inputs[23].read(cx).focus_handle(cx).is_focused(w));
    });
    paste_words(&view, cx, 23, words.words().last().unwrap());
    assert!(element_bounds(cx, "recovery-word-error").is_none());
    set_field(&view, cx, "revision", "0");
    click(cx, "issue-policy");
    assert!(!cx.did_prompt_for_new_path());
    set_field(&view, cx, "revision", "2");
    click(cx, "issue-policy");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    empty_grid(cx);
    assert!(!policy.exists());

    paste_words(&view, cx, 0, &other_words.to_string());
    click(cx, "issue-policy");
    save_to(cx, &policy);
    assert!(!policy.exists());
    empty_grid(cx);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(
            v.error
                .as_deref()
                .is_some_and(|e| e.contains("must match the selected identity"))
        );
        assert_eq!(v.value("policy-recipient", cx), "Custodian");
        assert_eq!(v.value("revision", cx), "2");
    });

    paste_words(&view, cx, 0, &format!("v1: {words}"));
    click(cx, "issue-policy");
    save_to(cx, &policy);
    let signed =
        core::CompanyPolicy::verify_authority(&fs::read(&policy).unwrap(), &owner.fingerprint())
            .unwrap();
    assert_eq!(signed.revision, 2);
    assert_eq!(signed.recipient, recipient.card.fingerprint());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::CompanyPolicy && v.paper.is_none());
    });

    click(cx, "issue-policy-page");
    paste_words(&view, cx, 0, &incomplete);
    click(cx, "nav-advanced");
    cx.update(|_, cx| assert!(view.read(cx).paper.is_none()));

    // An external profile removal must not carry the old words into another identity.
    click(cx, "company-policy");
    click(cx, "issue-policy-page");
    paste_words(&view, cx, 0, &incomplete);
    fs::remove_file(signer.path()).unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.profile().is_none());
        assert!(v.paper.is_none());
    });
}

#[gpui::test]
fn offline_company_policy_cross_client_recovery(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let words = format!("{}art", "abandon ".repeat(23));
    let company = Recovery::from_paper(&words).unwrap();
    let vault = Profile::create(
        &home,
        "Company Recovery",
        &company,
        Some("test vault".into()),
    )
    .unwrap();
    let alice = Profile::create(
        &home,
        "Alice",
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        Some("test vault".into()),
    )
    .unwrap();
    let card = vault
        .introduction(&vault.unlock(Some("test vault".into())).unwrap())
        .unwrap();
    alice.import(&card, None).unwrap();
    alice
        .confirm_device("Company Recovery", vault.card.head())
        .unwrap();
    let launch = Launch {
        home: Some(home.clone()),
        identity: Some(company.fingerprint()),
        file: None,
        stdout: false,
    };
    let (view, cx) = desk(tcx, launch);
    cx.simulate_resize(size(px(1000.), px(1000.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::IssuePolicy, w, cx)));
    cx.run_until_parked();
    paste_words(&view, cx, 0, &words);
    set_field(&view, cx, "revision", "1");
    click(cx, "issue-policy");
    let policy = dir.path().join("company.policy");
    save_to(cx, &policy);
    assert_eq!(
        core::CompanyPolicy::verify(&fs::read(&policy).unwrap())
            .unwrap()
            .issuer,
        company.fingerprint()
    );

    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.active = Some(alice.card.fingerprint().into());
            v.navigate(Screen::CompanyPolicy, w, cx);
            v.preview_policy(policy, company.fingerprint(), w, cx);
        })
    });
    cx.run_until_parked();
    check_reader(cx, "Signing authority", &company.fingerprint());
    click(cx, "install-policy");
    let project = dir.path().join("Project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("design.txt"), b"design for the recovery drill").unwrap();
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            assert!(
                v.profile().unwrap().company_policy().is_some(),
                "{:?}",
                v.error
            );
            v.navigate(Screen::Home, w, cx);
            v.drop_paths(std::slice::from_ref(&project), w, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "test vault");
    click(cx, "run-file");
    let desktop_archive = dir.path().join("desktop.moose");
    save_to(cx, &desktop_archive);
    let incoming = desktop_archive;
    #[cfg(unix)]
    let incoming = if let Some(binary) = std::env::var_os("MOOSEOFT_TEST_CLI") {
        // CI supplies its just-built CLI to exercise both actual entry points.
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/review_terminal.py");
        let cli_archive = dir.path().join("cli.moose");
        let result = std::process::Command::new("python3")
            .arg("-B")
            .arg(script)
            .arg(binary)
            .arg("--company-exchange")
            .arg(&home)
            .arg(alice.card.fingerprint())
            .arg(&incoming)
            .arg(&project)
            .arg(&cli_archive)
            .status()
            .unwrap();
        assert!(result.success());
        cli_archive
    } else {
        incoming
    };
    let fresh = Launch {
        home: Some(dir.path().join("clean-desktop")),
        file: Some(incoming),
        identity: None,
        stdout: false,
    };
    let (view, cx) = desk(tcx, fresh);
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.draft.key = KeySource::Paper;
            cx.notify();
        })
    });
    cx.run_until_parked();
    paste_words(&view, cx, 0, &words);
    click(cx, "run-file");
    let restored = dir.path().join("restored-desktop");
    click(cx, "approve");
    save_to(cx, &restored);
    assert_eq!(
        fs::read(restored.join("design.txt")).unwrap(),
        fs::read(project.join("design.txt")).unwrap()
    );
}

#[gpui::test]
fn protect_for_a_fresh_identity_after_retiring_the_policy_issuer(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let words = format!("{}art", "abandon ".repeat(23));
    let original = Recovery::from_paper(&words).unwrap();
    let pass = || Some("test vault".into());
    let mut old = Profile::create(&home, "Original issuer", &original, pass()).unwrap();
    let previous = original.sign_company_policy(&old.card, 7).unwrap();
    old.install_company_policy(&previous, &original.fingerprint())
        .unwrap();
    let issuer = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let employee = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let mut fresh = Profile::create(&home, "Fresh profile", &employee, pass()).unwrap();
    let next = issuer.sign_company_policy(&fresh.card, 1).unwrap();
    fresh
        .install_company_policy(&next, &issuer.fingerprint())
        .unwrap();

    let launch = Launch {
        home: Some(home.clone()),
        identity: Some(original.fingerprint()),
        file: None,
        stdout: false,
    };
    let (view, cx) = desk(tcx, launch);
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Exposed, w, cx)));
    cx.run_until_parked();
    check_reader(cx, "Public fingerprint", &original.fingerprint());
    click(cx, "confirm-exposure");
    cx.update(|_, cx| {
        let desktop = view.read(cx);
        assert!(desktop.screen == Screen::Identity);
        assert!(
            desktop
                .info
                .as_ref()
                .unwrap()
                .contains("new company policy authority")
        );
    });

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata");
    let archive = fixture.join("packages/signed-v1.moose");
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Open), w, cx);
            v.selected_file(archive, cx);
            v.draft.key = KeySource::Paper;
            cx.notify();
        })
    });
    cx.run_until_parked();
    paste_words(&view, cx, 0, &words);
    click(cx, "run-file");
    click(cx, "protect-copy");
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.copy_target = Some(employee.fingerprint());
            cx.notify();
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "replacement-authority", &issuer.fingerprint());
    set_field(&view, cx, "copy-pass", "test vault");
    click(cx, "save-personal");
    let output = dir.path().join("desktop.moose");
    save_to(cx, &output);
    let reader = ReaderIdentity::recovery(&employee, None).unwrap();
    let expected = fs::read(fixture.join("packages/message.txt")).unwrap();
    let check = |path: &Path| {
        let mut bytes = Vec::new();
        reader
            .decrypt(
                fs::File::open(path).unwrap(),
                core::Destination::Stream(&mut bytes),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(bytes, expected);
    };
    check(&output);
    #[cfg(unix)]
    if let Some(binary) = std::env::var_os("MOOSEOFT_TEST_CLI") {
        let output = dir.path().join("cli.moose");
        let result = std::process::Command::new("python3")
            .arg("-B")
            .arg(fixture.join("../tests/review_terminal.py"))
            .arg(binary)
            .arg("--authority-copy")
            .arg(&home)
            .arg(employee.fingerprint())
            .arg(issuer.fingerprint())
            .arg(&output)
            .status()
            .unwrap();
        assert!(result.success());
        check(&output);
    }
}

fn first_launch(home: &Path) -> Launch {
    Launch {
        home: Some(home.into()),
        file: None,
        identity: None,
        stdout: false,
    }
}

fn finish_identity_setup(view: &Entity<Desktop>, cx: &mut VisualTestContext, home: &Path) {
    set_field(view, cx, "name", "River");
    click(cx, "vault");
    set_field(view, cx, "pass", "temporary test vault");
    set_field(view, cx, "repeat", "temporary test vault");
    click(cx, "setup-next");
    let answers = cx.update(|_, cx| {
        view.read(cx)
            .enrollment
            .as_ref()
            .unwrap()
            .confirmation_words()
    });
    let recorded = element_bounds(cx, "recorded").unwrap();
    cx.update(|w, _| {
        assert!(
            recorded.bottom() <= w.viewport_size().height,
            "Backup confirmation at {recorded:?}"
        )
    });
    click(cx, "recorded");
    set_field(view, cx, "word1", &answers[0]);
    click(cx, "enroll");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Confirm));
    assert!(!home.exists());
    set_field(view, cx, "word2", &answers[1]);
    click(cx, "enroll");
}

#[gpui::test]
fn first_file_practice_round_trip(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(cx, first_launch(&home));
    cx.run_until_parked();
    click(cx, "new-id");
    finish_identity_setup(&view, cx, &home);
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    for id in ["practice-file", "first-file-picker", "skip-first-file"] {
        let bounds = element_bounds(cx, id).expect("first file action");
        assert!(bounds.left() >= px(0.) && bounds.right() <= px(570.));
        assert!(bounds.top() >= px(0.) && bounds.bottom() <= px(440.));
    }
    tab_to(cx, "practice-file", 10);
    press_enter(cx);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Protect));
        assert!(v.draft.paths.is_empty() && v.draft.recipients.is_empty());
    });
    assert!(element_bounds(cx, "source-path").is_none());
    assert!(!cx.did_prompt_for_new_path());
    cx.simulate_resize(size(px(900.), px(780.)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary test vault");
    click(cx, "run-file");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let existing = dir.path().join("Practice.txt");
    fs::write(&existing, b"preserve").unwrap();
    click(cx, "run-file");
    save_to(cx, &existing);
    assert!(fs::read(&existing).unwrap() == b"preserve");
    let archive = dir.path().join("parcel.moose");
    click(cx, "run-file");
    save_to(cx, &archive);
    assert!(element_bounds(cx, "test-recovery").is_some());
    click(cx, "done");
    cx.update(|w, cx| view.update(cx, |v, cx| v.drop_paths(&[archive], w, cx)));
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary test vault");
    click(cx, "run-file");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review);
        assert_eq!(v.staged.as_ref().unwrap().report().name, "Practice.txt");
    });
    click(cx, "approve");
    let restored = dir.path().join("restored.txt");
    save_to(cx, &restored);
    assert!(fs::read(restored).unwrap() == b"This is my practice file.\n");
    assert!(fs::read(existing).unwrap() == b"preserve");
}

#[gpui::test]
fn first_file_picker_can_cancel_and_choose_a_real_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(cx, first_launch(&home));
    cx.run_until_parked();
    click(cx, "new-id");
    finish_identity_setup(&view, cx, &home);
    click(cx, "first-file-picker");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert!(element_bounds(cx, "practice-file").is_some());
    let path = dir.path().join("Practice.txt");
    fs::write(&path, b"real document").unwrap();
    click(cx, "first-file-picker");
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Protect));
        assert_eq!(v.draft.paths, [path]);
        assert!(!v.draft.is_practice());
    });
    assert!(element_bounds(cx, "source-path").is_some());
    assert!(!cx.did_prompt_for_new_path());
}

#[gpui::test]
fn first_file_can_be_skipped_and_does_not_repeat(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(tcx, first_launch(&home));
    cx.run_until_parked();
    click(cx, "new-id");
    finish_identity_setup(&view, cx, &home);
    click(cx, "skip-first-file");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Home));
    click(cx, "nav-people");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::People));
    click(cx, "sidebar-identity");
    assert!(element_bounds(cx, "practice-file").is_none());
    let (view, cx) = desk(tcx, first_launch(&home));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Home));
    click(cx, "sidebar-identity");
    assert!(element_bounds(cx, "active-identity").is_some());
    assert!(element_bounds(cx, "practice-file").is_none());
}

#[gpui::test]
fn first_identity_preserves_pending_encryption_and_sharing(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("minutes");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("agenda.txt");
    fs::write(&file, b"agenda").unwrap();
    for (source, mode) in [(file, Mode::Protect), (folder, Mode::Share)] {
        let home = dir.path().join(if mode == Mode::Protect {
            "personal"
        } else {
            "work"
        });
        let (view, cx) = desk(tcx, first_launch(&home));
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Screen::File(mode), w, cx);
                v.drop_paths(std::slice::from_ref(&source), w, cx);
            })
        });
        cx.run_until_parked();
        if mode == Mode::Share {
            click(cx, "nav-people");
            assert!(
                element_bounds(cx, "need-create").is_some(),
                "Identity setup from Contacts must resume the folder draft"
            );
        }
        click(cx, "need-create");
        finish_identity_setup(&view, cx, &home);
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(v.screen == Screen::File(mode));
            assert_eq!(v.draft.file.is_some(), source.is_file());
            assert_eq!(v.draft.collection.is_some(), source.is_dir());
            assert_eq!(v.draft.paths, [source]);
        });
        assert!(element_bounds(cx, "practice-file").is_none());
    }
}

#[gpui::test]
fn first_identity_keeps_standard_input_available(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(
        cx,
        Launch {
            file: Some("-".into()),
            ..first_launch(&home)
        },
    );
    cx.run_until_parked();
    click(cx, "sidebar-identity");
    click(cx, "new-id");
    finish_identity_setup(&view, cx, &home);
    assert!(element_bounds(cx, "practice-file").is_none());
    click(cx, "nav-home");
    click(cx, "desk-protect");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Protect));
        assert!(v.has_piped_input() && v.draft.file.is_none());
    });
}

#[gpui::test]
fn first_file_shows_required_company_recovery(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let _scope = install_managed_recovery(dir.path());
    let home = dir.path().join("employee");
    let (view, cx) = desk(cx, first_launch(&home));
    cx.simulate_resize(size(px(1000.), px(960.)));
    cx.run_until_parked();
    click(cx, "new-id");
    finish_identity_setup(&view, cx, &home);
    click(cx, "practice-file");
    assert!(element_bounds(cx, "company-audience").is_some());
    click(cx, "choose-file");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).draft.is_practice()));
    click(cx, "clear-file");
    click(cx, "run-file");
    assert!(!cx.did_prompt_for_new_path());
    revoke_and_refresh(&view, cx);
    assert!(element_bounds(cx, "run-file").is_none());
}

#[gpui::test]
fn first_identity_setup_and_external_folder_changes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(cx, first_launch(&home));
    cx.simulate_resize(size(px(570.), px(730.)));
    cx.run_until_parked();
    assert!(element_bounds(cx, "identity-welcome").is_some());
    click(cx, "new-id");
    finish_identity_setup(&view, cx, &home);
    assert!(element_bounds(cx, "active-identity").is_some());
    assert!(element_bounds(cx, "practice-file").is_some());
    let path = cx.update(|_, cx| view.read(cx).profile().unwrap().path());

    let tick = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
    };
    tick(cx);
    let aside = dir.path().join("moved.profile");
    fs::rename(&path, &aside).unwrap();
    tick(cx);
    assert!(element_bounds(cx, "identity-welcome").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.active.is_none() && v.people.is_empty() && v.profile_error.is_none());
    });
    fs::remove_dir_all(&home).unwrap();
    tick(cx);
    assert!(element_bounds(cx, "identity-welcome").is_some());
    fs::create_dir(&home).unwrap();
    fs::write(&path, b"incomplete profile").unwrap();
    tick(cx);
    cx.update(|_, cx| {
        assert!(!view.read(cx).empty_profile_folder());
        assert_eq!(view.read(cx).profiles.unavailable.len(), 1);
    });
    fs::copy(aside, path).unwrap();
    tick(cx);
    assert!(element_bounds(cx, "active-identity").is_some());
    assert!(element_bounds(cx, "practice-file").is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).profile().unwrap().card.state().name, "River"));
}

#[gpui::test]
fn a_missing_requested_identity_is_never_replaced_by_another_profile(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let requested = Profile::create(
        source.path(),
        "River",
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        Some("fixture vault".into()),
    )
    .unwrap();
    let id = requested.card.fingerprint();
    Profile::create(
        dir.path(),
        "Other",
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        Some("fixture vault".into()),
    )
    .unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: Some(dir.path().join("draft.moose")),
            identity: Some(id.to_owned()),
            stdout: false,
        },
    );
    let missing = |v: &Desktop| {
        assert!(v.screen == Screen::File(Mode::Open));
        assert!(v.active.is_none() && v.profile_error.is_some());
        assert_eq!(v.expected_paper_identity.as_deref(), Some(id));
    };
    cx.update(|_, cx| missing(view.read(cx)));
    let installed = dir.path().join(requested.path().file_name().unwrap());
    fs::copy(requested.path(), &installed).unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.update(|_, cx| assert_eq!(view.read(cx).active.as_deref(), Some(id)));
    fs::remove_file(installed).unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.update(|_, cx| missing(view.read(cx)));
}

#[gpui::test]
fn advanced_recovery_actions_fit_both_layouts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Advanced, w, cx)));
    for (width, height) in [(1010., 730.), (570., 440.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let recovery = element_bounds(cx, "archive").unwrap();
        let export = element_bounds(cx, "paper-export").unwrap();
        for action in [recovery, export] {
            assert!(action.left() >= px(0.) && action.right() <= px(width));
        }
    }
}

#[gpui::test]
fn file_desk_tasks_fit_both_layouts_and_accept_standard_input(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: Some("-".into()),
            identity: None,
            stdout: false,
        },
    );
    let home = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Home, w, cx)));
        cx.run_until_parked();
    };
    cx.simulate_resize(size(px(1010.), px(730.)));
    cx.run_until_parked();
    let protect = element_bounds(cx, "desk-protect").unwrap();
    let share = element_bounds(cx, "desk-share").unwrap();
    let open = element_bounds(cx, "desk-open").unwrap();
    assert!(protect.right() < share.left() && share.right() < open.left());
    assert_eq!(protect.top(), open.top());
    assert!(open.bottom() <= element_bounds(cx, "desk-drop").unwrap().top());

    cx.simulate_resize(size(px(570.), px(440.)));
    cx.run_until_parked();
    let protect = element_bounds(cx, "desk-protect").unwrap();
    let share = element_bounds(cx, "desk-share").unwrap();
    let open = element_bounds(cx, "desk-open").unwrap();
    assert!(protect.bottom() < share.top() && share.bottom() < open.top());
    assert_eq!(protect.left(), open.left());
    assert!(open.right() <= px(570.));
    assert!(element_bounds(cx, "choose-desk-file").unwrap().bottom() <= px(440.));
    for (selector, mode) in [
        ("desk-protect", Mode::Protect),
        ("desk-share", Mode::Share),
        ("desk-open", Mode::Open),
    ] {
        click(cx, selector);
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(
                v.screen == Screen::File(mode),
                "{selector} failed, card bounds {protect:?} {share:?} {open:?}"
            );
            assert!(v.has_piped_input() && v.draft.paths.is_empty() && v.busy.is_none());
        });
        home(cx);
    }
}

#[gpui::test]
fn long_selected_paths_leave_file_controls_visible(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("nested-folder-".repeat(10));
    fs::create_dir(&folder).unwrap();
    let long = folder.join(format!("{}.zip", "archive".repeat(30)));
    let short = folder.join("CV.pdf");
    for path in [&long, &short] {
        fs::write(path, b"example").unwrap();
    }
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    for width in [1010., 570.] {
        cx.simulate_resize(size(px(width), px(730.)));
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Screen::File(Mode::Protect), w, cx);
                v.set_inputs(vec![long.clone(), short.clone()], w, cx);
            })
        });
        cx.run_until_parked();

        let panel = element_bounds(cx, "file-drop").unwrap();
        assert!(panel.right() <= px(width));
        for i in 0..2usize {
            let path = element_bounds(cx, ("input-path", i)).unwrap();
            let remove = element_bounds(cx, ("remove-input", i)).unwrap();
            assert!(panel.left() <= path.left() && path.size.width > px(0.));
            assert!(path.right() < remove.left() && remove.right() <= panel.right());
        }
        click(cx, ("remove-input", 1usize));
        cx.update(|_, cx| assert_eq!(&view.read(cx).draft.paths, std::slice::from_ref(&long)));
        let clear = element_bounds(cx, "clear-file").unwrap();
        let add = element_bounds(cx, "choose-file").unwrap();
        assert!(clear.right() <= add.left() && add.right() <= panel.right());
        for selector in ["source-name", "source-path"] {
            let text = element_bounds(cx, selector).unwrap();
            assert!(panel.left() <= text.left() && text.right() <= panel.right());
            assert!(text.right() < clear.left() || text.bottom() <= clear.top());
        }
        click(cx, "clear-file");
        cx.update(|_, cx| assert!(view.read(cx).draft.paths.is_empty()));
    }
}

#[gpui::test]
fn file_desk_routes_targeted_and_automatic_drops(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("archive.moose");
    fs::write(&file, b"example").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::Home, w, cx);
            v.start_desk_selection(Mode::Open, &[dir.path().to_owned()], w, cx);
            assert!(v.screen == Screen::Home && v.error.is_some() && v.draft.paths.is_empty());
            for mode in [Mode::Protect, Mode::Share, Mode::Open] {
                v.start_desk_selection(mode, std::slice::from_ref(&file), w, cx);
                assert!(v.screen == Screen::File(mode));
                assert_eq!(v.draft.paths.as_slice(), std::slice::from_ref(&file));
                assert!(v.draft.file.is_some() && v.error.is_none());
                v.navigate(Screen::Home, w, cx);
            }
            v.drop_paths(std::slice::from_ref(&file), w, cx);
            assert!(v.screen == Screen::File(Mode::Open));
        })
    });
}

#[gpui::test]
fn restored_signing_needs_explicit_confirmation_of_the_current_device(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("fixture pass".into());
    let owner = Recovery::from_paper(&format!("{}art", "abandon ".repeat(23))).unwrap();
    let profile = Profile::create(dir.path(), "Owner", &owner, pass()).unwrap();
    let id = profile.card.fingerprint();
    let code = profile.card.head();
    let reader = ReaderIdentity::recovery(owner, Some(&profile)).unwrap();
    let archive = include_bytes!("../../../testdata/packages/signed-v1.moose");
    assert!(
        reader
            .check_file(&archive[..])
            .unwrap()
            .report()
            .requires_review()
    );
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(dir.path().into()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1150.), px(1300.)));
    let out = dir.path().join("signed.contact");
    let export = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::ExportCard, w, cx)));
        cx.run_until_parked();
        set_field(&view, cx, "card-pass", "fixture pass");
        click(cx, "export");
        save_to(cx, &out);
        cx.update(|_, cx| view.read(cx).error.clone())
    };
    let paused = export(cx).unwrap();
    assert!(
        paused.contains("device conflict")
            && paused.contains("Identities")
            && paused.contains("Contacts")
    );
    assert!(!out.exists());
    let compare = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Screen::People, w, cx);
                v.selected_person = Some(id.to_owned());
                v.screen = Screen::Verify;
            })
        });
        cx.run_until_parked();
        paste_device_code(cx, code);
        cx.run_until_parked();
    };
    compare(cx);
    let mut typo = code.to_owned();
    typo.replace_range(0..1, if code.starts_with('0') { "1" } else { "0" });
    paste_device_code(cx, &typo);
    assert!(element_bounds(cx, "fingerprints-differ").is_some());
    assert!(
        element_bounds(cx, ("device-group-error", 1usize)).is_none(),
        "do not suggest a correction when several devices are possible"
    );
    click(cx, "card-back");
    assert_eq!(export(cx).unwrap(), paused);
    assert!(!out.exists());
    compare(cx);
    click(cx, "verify");
    assert!(export(cx).is_none());
    assert!(out.is_file());
    fs::remove_file(&out).unwrap();
    profile
        .retire_checked(id, code, core::Retirement::LostDevice)
        .unwrap();
    compare(cx);
    assert!(element_bounds(cx, "device-code-retired").is_some());
    assert!(element_bounds(cx, "fingerprints-match").is_none());
    click(cx, "verify");
    let retired = export(cx).unwrap();
    assert!(retired.contains("permanently retired") && !retired.contains("Contacts"));
    assert!(!out.exists());
}

#[gpui::test]
fn personal_copy_conflict_identifies_the_signer_while_the_reader_stays_active(
    tcx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("fixture pass".into());
    let owner = Recovery::from_paper(&format!("{}art", "abandon ".repeat(23))).unwrap();
    let signer = Profile::create(dir.path(), "Signer", &owner, pass()).unwrap();
    let archive = include_bytes!("../../../testdata/packages/signed-v1.moose");
    ReaderIdentity::recovery(owner, Some(&signer))
        .unwrap()
        .check_file(&archive[..])
        .unwrap();

    let other = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let reader = Profile::create(dir.path(), "Reader", &other, pass()).unwrap();
    let input = dir.path().join("input.moose");
    reader
        .encrypt(
            &reader.unlock(pass()).unwrap(),
            &b"test"[..],
            core::Destination::File(&input),
            "input",
            &[],
            true,
        )
        .unwrap();
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(dir.path().into()),
            identity: Some(other.fingerprint()),
            file: Some(input),
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    set_field(&view, cx, "pass", "fixture pass");
    click(cx, "run-file");
    click(cx, "protect-copy");
    let id = signer.card.fingerprint();
    click(cx, format!("target-{id}"));
    set_field(&view, cx, "copy-pass", "fixture pass");
    click(cx, "save-personal");
    let out = dir.path().join("copy.moose");
    save_to(cx, &out);
    assert!(!out.exists());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review && v.staged.is_some());
        assert_eq!(v.active.as_deref(), Some(reader.card.fingerprint()));
        let message = v.error.as_deref().unwrap();
        assert!(message.contains(&ui::grouped(id)));
        assert!(
            message.contains("list may be incomplete")
                && message.contains("cannot explain the conflict")
        );
        assert!(!message.contains(&ui::grouped(signer.card.head())));
    });
}

fn install_managed_recovery(root: &Path) -> impl Drop {
    let scope = core::test_support::managed_machine(root);
    let (kit, pins, device) = core::test_support::managed_vector();
    core::provision::install(&kit, pins, &device, 1, 1).unwrap();
    scope
}

fn fixture_profile(home: &Path, name: &str) -> Profile {
    Profile::create(
        home,
        name,
        &Recovery::derive(&core::new_phrase().unwrap()).unwrap(),
        Some("synthetic".into()),
    )
    .unwrap()
}

#[gpui::test]
fn managed_banner_precedes_identity_and_policy_is_read_only(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let _scope = install_managed_recovery(dir.path());
    let home = dir.path().join("employee");
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(home.clone()),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.run_until_parked();
    assert!(element_bounds(cx, "managed-installation").is_some());
    let employee = fixture_profile(&home, "Employee");
    let colleague = fixture_profile(&dir.path().join("colleague"), "Colleague");
    let alias = &employee.company_policy().unwrap().name;
    let card = colleague
        .introduction(&colleague.unlock(Some("synthetic".into())).unwrap())
        .unwrap();
    employee.import(&card, Some(alias)).unwrap();
    let id = colleague.card.fingerprint();
    employee.confirm_device(id, colleague.card.head()).unwrap();
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.refresh();
            v.navigate(Screen::CompanyPolicy, w, cx);
            assert!(
                v.reviewed_profile(employee.card.fingerprint())
                    .unwrap()
                    .is_managed()
            );
        })
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, "choose-policy").is_none());
    assert!(element_bounds(cx, "managed-contact").is_some());
    assert!(element_bounds(cx, "managed-deadline").is_some());

    for screen in [
        Screen::People,
        Screen::File(Mode::Share),
        Screen::File(Mode::Protect),
    ] {
        cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(screen, w, cx)));
        cx.run_until_parked();
        assert!(element_bounds(cx, "managed-installation").is_some());
        if screen == Screen::People {
            assert!(element_bounds(cx, "managed-contact").is_some());
        }
        if screen == Screen::File(Mode::Share) {
            assert!(element_bounds(cx, "managed-recipient").is_some());
            cx.update(|_, cx| assert!(view.read(cx).people[0].name.contains("Personal contact")));
            click(cx, format!("to-{id}"));
            cx.update(|_, cx| assert!(view.read(cx).draft.recipients.contains(id)));
        }
        if screen == Screen::File(Mode::Protect) {
            assert!(element_bounds(cx, "company-audience").is_some());
        }
    }
    assert!(element_bounds(cx, "run-file").is_some());
    set_field(&view, cx, "pass", "temporary fixture vault");
    revoke_and_refresh(&view, cx);
    assert!(element_bounds(cx, "run-file").is_none());
    cx.update(|_, cx| assert!(!view.read(cx).fields.contains_key("pass")));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            assert!(
                v.management
                    .blocked
                    .as_deref()
                    .unwrap()
                    .contains("Contact IT")
            );
        })
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, "run-file").is_none());
    for mode in [Mode::Archive, Mode::Open] {
        cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(mode), w, cx)));
        cx.run_until_parked();
        assert_eq!(element_bounds(cx, "run-file").is_some(), mode == Mode::Open);
    }
}

fn revoke_and_refresh(view: &Entity<Desktop>, cx: &mut VisualTestContext) {
    core::provision::revoke().unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.refresh();
            assert!(v.management.blocked.is_some());
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn check_personal_copy_pause(
    tcx: &mut TestAppContext,
    pause: impl FnOnce(&Entity<Desktop>, &mut VisualTestContext),
) {
    let dir = tempfile::tempdir().unwrap();
    let _scope = install_managed_recovery(dir.path());
    let home = dir.path().join("home");
    let reader = fixture_profile(&home, "Reader");
    let other = fixture_profile(&home, "Other");
    let file = dir.path().join("in.moose");
    reader
        .encrypt(
            &reader.unlock(Some("synthetic".into())).unwrap(),
            &b"demo"[..],
            core::Destination::File(&file),
            "demo",
            &[],
            true,
        )
        .unwrap();
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(home),
            identity: Some(reader.card.fingerprint().to_owned()),
            file: Some(file),
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    set_field(&view, cx, "pass", "synthetic");
    click(cx, "run-file");
    click(cx, "protect-copy");
    click(cx, format!("target-{}", other.card.fingerprint()));
    set_field(&view, cx, "copy-pass", "synthetic");
    pause(&view, cx);
    assert!(!cx.did_prompt_for_new_path());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review && v.staged.is_some());
        assert!(v.copy_target.is_none());
        assert!(!v.fields.contains_key("copy-pass"));
    });
    assert!(element_bounds(cx, "save-personal").is_none());
    assert!(element_bounds(cx, "protect-copy").is_none());
    click(cx, "approve");
    let plain = dir.path().join("plain");
    save_to(cx, &plain);
    assert!(fs::read(&plain).unwrap() == b"demo");
}

#[gpui::test]
fn managed_pause_cancels_fresh_copy_but_preserves_plaintext_review(cx: &mut TestAppContext) {
    check_personal_copy_pause(cx, revoke_and_refresh);
}

#[gpui::test]
fn managed_pause_just_before_personal_save_skips_the_picker(cx: &mut TestAppContext) {
    check_personal_copy_pause(cx, |_, cx| {
        core::provision::revoke().unwrap();
        click(cx, "save-personal");
    });
}

#[gpui::test]
fn managed_pause_keeps_archive_review_read_only(tcx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let _scope = install_managed_recovery(dir.path());
    let file = dir.path().join("in.moose");
    fs::write(
        &file,
        include_bytes!("../../../testdata/packages/signed-v1.moose"),
    )
    .unwrap();
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(dir.path().join("home")),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1100.), px(1300.)));
    restore_fixture_vault(&view, cx);
    cx.update(|_, cx| view.update(cx, |v, cx| v.selected_file(file, cx)));
    cx.run_until_parked();
    click(cx, "run-file");
    assert!(element_bounds(cx, "approve").is_some());
    click(cx, "read-report");
    core::provision::revoke().unwrap();
    cx.simulate_prompt_answer("Save encrypted copy once…");
    cx.run_until_parked();
    assert!(!cx.did_prompt_for_new_path());
    assert!(element_bounds(cx, "approve").is_none());
    click(cx, "read-report");
    assert!(cx.pending_prompt().unwrap().1.contains("Contact IT"));
    cx.simulate_prompt_answer("Go back");
    cx.run_until_parked();
    click(cx, "decline");
    cx.update(|_, cx| assert!(view.read(cx).staged.is_none()));
}

fn check_paused_restore(tcx: &mut TestAppContext, already_paused: bool) {
    let dir = tempfile::tempdir().unwrap();
    let _scope = install_managed_recovery(dir.path());
    if already_paused {
        core::provision::revoke().unwrap();
    }
    let (view, cx) = desk(
        tcx,
        Launch {
            home: Some(dir.path().join("home")),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    restore_fixture_vault(&view, cx);
    if !already_paused {
        cx.update(|_, cx| assert!(view.read(cx).restored.is_some()));
        revoke_and_refresh(&view, cx);
    }
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Archive));
        assert!(v.management.blocked.is_some());
        assert!(v.restored.is_none() && v.pass(cx).is_none());
    });
    assert!(element_bounds(cx, "run-file").is_none());
}

#[gpui::test]
fn managed_pause_during_restore_discards_cached_credentials(cx: &mut TestAppContext) {
    check_paused_restore(cx, true);
}

#[gpui::test]
fn managed_pause_after_restore_discards_cached_credentials(cx: &mut TestAppContext) {
    check_paused_restore(cx, false);
}

fn open_verification(view: &Entity<Desktop>, cx: &mut VisualTestContext, id: &str) {
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::Verify, w, cx);
            v.selected_person = Some(id.to_owned());
        })
    });
    cx.run_until_parked();
}

fn import_owner(reader: &Profile, owner: &Profile) {
    reader
        .import(
            &owner
                .introduction(&owner.unlock(Some("synthetic".into())).unwrap())
                .unwrap(),
            None,
        )
        .unwrap();
}

#[gpui::test]
fn guided_call_requires_the_owner_and_a_separate_final_decision(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("reader");
    let reader = fixture_profile(&home, "Reader");
    let owner = fixture_profile(&dir.path().join("owner"), "Owner");
    import_owner(&reader, &owner);
    let id = owner.card.fingerprint();
    let code = owner.card.head();
    let (view, cx) = desk(cx, first_launch(&home));
    open_verification(&view, cx, id);
    cx.simulate_resize(size(px(570.), px(440.)));
    next_frame(cx);
    let unconfirmed = || {
        let book = reader.contacts().unwrap();
        let contact = book.by_root(id).unwrap();
        assert!(!contact.pinned());
        assert_eq!(contact.last_confirmation(), None);
    };
    assert!(
        element_bounds(cx, "compare-call").is_some(),
        "offer guided comparison"
    );
    click(cx, "compare-call");
    click(cx, "confirm-set");
    assert!(element_bounds(cx, ("call-group", 1usize)).is_some());
    assert!(element_bounds(cx, "verify").is_none());
    cx.simulate_input(&code[12..16]);
    click(cx, "repeat-set");
    click(cx, "confirm-set");
    assert!(element_bounds(cx, ("call-group", 1usize)).is_some());
    click(cx, "stop-call");
    assert!(element_bounds(cx, "device-code-empty").is_some());
    unconfirmed();

    for wrong in [true, false] {
        click(cx, "compare-call");
        for set in 0..4usize {
            next_frame(cx);
            let area = element_bounds(cx, "confirm-set").unwrap();
            assert!(area.bottom() <= px(440.) && area.right() <= px(570.));
            assert!(element_bounds(cx, "verify").is_none());
            assert!(element_bounds(cx, "device-code-empty").is_none());
            for offset in 1..=3 {
                let i = set * 4 + offset;
                cx.update(|w, _| {
                    let group =
                        gpui_base::test_support::find(w, &[], &("call-group", i).into()).unwrap();
                    assert!(group.label().unwrap().contains(&code[i * 4 - 4..i * 4]));
                });
            }
            let end = (set + 1) * 16;
            let challenge = &code[end - 4..end];
            let answer = if wrong && set == 3 {
                if challenge == "0000" { "1111" } else { "0000" }
            } else {
                challenge
            };
            cx.simulate_input(answer);
            click(cx, "confirm-set");
            if set < 3 {
                click(cx, "confirm-set");
                assert!(element_bounds(cx, ("call-group", set * 4 + 5)).is_some());
            } else if !wrong {
                next_frame(cx);
                let verify = element_bounds(cx, "verify").unwrap();
                assert!(
                    !verify.contains(&area.center()),
                    "a second click must not verify"
                );
            }
            unconfirmed();
        }
        if wrong {
            next_frame(cx);
            assert!(element_bounds(cx, "call-mismatch").is_some());
            assert!(element_bounds(cx, "verify").is_none());
            click(cx, "stop-call");
        }
    }
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    unconfirmed();
    let position = element_bounds(cx, "verify").unwrap().center();
    cx.simulate_event(gpui::MouseDownEvent {
        position,
        button: gpui::MouseButton::Left,
        click_count: 2,
        first_mouse: false,
        modifiers: Modifiers::none(),
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position,
        button: gpui::MouseButton::Left,
        click_count: 2,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    unconfirmed();
    click(cx, "verify");
    let book = reader.contacts().unwrap();
    let contact = book.by_root(id).unwrap();
    assert!(contact.pinned() && contact.last_confirmation().is_some());
    assert_eq!(contact.selected_head(), Some(code));
}

#[gpui::test]
fn active_identity_offers_qr_and_guides_the_owner_through_all_sets(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let owner = fixture_profile(dir.path(), "Owner");
    let (view, cx) = desk(cx, first_launch(dir.path()));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::Identity, w, cx)));
    cx.simulate_resize(size(px(570.), px(440.)));
    next_frame(cx);
    check_reader(cx, "Public fingerprint", owner.card.fingerprint());
    check_reader(cx, "Device code", owner.card.head());
    tab_to(cx, "show-device-qr", 18);
    next_frame(cx);
    let show = element_bounds(cx, "show-device-qr").unwrap();
    assert!(
        show.bottom() <= px(440.),
        "keyboard focus on Show QR must be visible at minimum size, {show:?}"
    );
    press_enter(cx);
    next_frame(cx);
    let qr = element_bounds(cx, "device-qr").unwrap();
    assert!(qr.top() > px(0.) && qr.bottom() <= px(440.));
    click(cx, "show-device-qr");
    assert!(element_bounds(cx, "device-qr").is_none());
    next_frame(cx);
    click(cx, "id-details");
    cx.update(|_, cx| assert!(view.read(cx).public_details));
    click(cx, "id-details");
    click(cx, "read-aloud");
    for i in 1..=4usize {
        next_frame(cx);
        assert!(element_bounds(cx, ("call-group", i * 4)).is_some());
        if i == 2 {
            click(cx, "previous-set");
            next_frame(cx);
            assert!(element_bounds(cx, ("call-group", 4usize)).is_some());
            click(cx, "next-set");
            next_frame(cx);
        }
        click(cx, "next-set");
    }
    assert!(element_bounds(cx, ("call-group", 16usize)).is_none());
}

#[gpui::test]
fn qr_scan_is_bound_to_one_contact_and_never_grants_trust(cx: &mut TestAppContext) {
    use crate::device_code::camera::{Error, TestCamera};
    let (send, receive) = async_channel::unbounded();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("reader");
    let reader = fixture_profile(&home, "Reader");
    let owner = fixture_profile(&dir.path().join("owner"), "Owner");
    let other = fixture_profile(&dir.path().join("other"), "Other");
    for p in [&owner, &other] {
        import_owner(&reader, p);
    }
    let id = owner.card.fingerprint();
    let code = owner.card.head();
    let (view, cx) = desk(cx, first_launch(&home));
    open_verification(&view, cx, id);
    let unchanged = || {
        let book = reader.contacts().unwrap();
        for p in [&owner, &other] {
            let contact = book.by_root(p.card.fingerprint()).unwrap();
            assert!(!contact.pinned());
            assert!(contact.last_confirmation().is_none());
        }
    };
    paste_device_code(cx, code);
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    assert!(
        element_bounds(cx, "scan-qr").is_some(),
        "offer a camera scan"
    );
    // No camera can be opened. Even the previous good entry is gone.
    click(cx, "scan-qr");
    assert!(element_bounds(cx, "device-code-error").is_some());
    assert!(element_bounds(cx, "fingerprints-match").is_none());
    unchanged();
    cx.update(|_, cx| cx.set_global(TestCamera(receive)));
    click(cx, "scan-qr");
    assert!(element_bounds(cx, "verify").is_none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    click(cx, "cancel-scan");
    assert!(element_bounds(cx, "device-code-empty").is_some());
    unchanged();

    click(cx, "scan-qr");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(31));
    cx.run_until_parked();
    assert!(element_bounds(cx, "device-code-error").is_some());
    unchanged();

    let scan = |cx: &mut VisualTestContext, result| {
        click(cx, "scan-qr");
        send.try_send(result).unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(150));
        cx.run_until_parked();
        next_frame(cx);
    };
    for result in [
        Err(Error::Unavailable),
        Ok(vec![0xff; 64]),
        Ok(vec![b'a'; 63]),
        Ok(format!("{code}\n").into_bytes()),
        Ok(vec![b'0'; 65]),
    ] {
        scan(cx, result);
        assert!(element_bounds(cx, "device-code-error").is_some());
        assert!(element_bounds(cx, "fingerprints-match").is_none());
        click(cx, "verify");
        unchanged();
    }
    scan(cx, Ok(id.as_bytes().to_vec()));
    assert!(element_bounds(cx, "device-code-is-fingerprint").is_some());
    scan(cx, Ok(other.card.head().as_bytes().to_vec()));
    assert!(element_bounds(cx, "fingerprints-differ").is_some());
    let mut wrong = code.as_bytes().to_vec();
    wrong[63] = if wrong[63] == b'a' { b'b' } else { b'a' };
    scan(cx, Ok(wrong));
    assert!(element_bounds(cx, ("device-group-error", 16usize)).is_some());
    unchanged();
    click(cx, "scan-qr");
    open_verification(&view, cx, other.card.fingerprint());
    send.try_send(Ok(other.card.head().as_bytes().to_vec()))
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(element_bounds(cx, "device-code-empty").is_some());
    unchanged();
    open_verification(&view, cx, id);
    let (send, receive) = async_channel::unbounded();
    cx.update(|_, cx| cx.set_global(TestCamera(receive)));
    click(cx, "scan-qr");
    send.try_send(Ok(code.to_ascii_uppercase().into_bytes()))
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(150));
    cx.run_until_parked();
    assert!(element_bounds(cx, "fingerprints-match").is_some());
    unchanged();
    click(cx, "verify");
    let book = reader.contacts().unwrap();
    assert!(book.by_root(id).unwrap().pinned());
    assert!(
        book.by_root(other.card.fingerprint())
            .unwrap()
            .last_confirmation()
            .is_none()
    );
}

#[gpui::test]
fn guided_renewal_uses_the_same_checkpoint_and_both_deadlines(cx: &mut TestAppContext) {
    use core::{ContactReadiness, Renewal, test_support::at_time};
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("reader");
    let reader = fixture_profile(&home, "Reader");
    let owner = fixture_profile(&dir.path().join("owner"), "Owner");
    let id = owner.card.fingerprint();
    let code = owner.card.head();
    let start = 1_800_000_000;
    let _issued = at_time(start);
    import_owner(&reader, &owner);
    reader.confirm_device(id, code).unwrap();
    let expiry = start + 30 * 86_400;
    let _later = at_time(expiry);
    let (view, cx) = desk(cx, first_launch(&home));
    let state = || {
        let book = reader.contacts().unwrap();
        let contact = book.by_root(id).unwrap();
        (
            contact.last_confirmation(),
            contact.sending_status_at(expiry).unwrap().readiness,
        )
    };
    let compare = |cx: &mut VisualTestContext| {
        open_verification(&view, cx, id);
        click(cx, "compare-call");
        for end in (16..=64).step_by(16) {
            cx.simulate_input(&code[end - 4..end]);
            cx.run_until_parked();
            tab_to(cx, "confirm-set", 5);
            press_enter(cx);
        }
        assert!(element_bounds(cx, "fingerprints-match").is_some());
        cx.update(|w, _| {
            assert_eq!(
                gpui_base::test_support::find(w, &[], &"verify".into())
                    .unwrap()
                    .label(),
                Some("Reconfirm device")
            )
        });
    };
    compare(cx);
    click(cx, "stop-call");
    assert_eq!(
        state(),
        (Some(start), ContactReadiness::Renew(Renewal::Both))
    );
    compare(cx);
    assert_eq!(
        state(),
        (Some(start), ContactReadiness::Renew(Renewal::Both))
    );
    click(cx, "verify");
    assert_eq!(
        state(),
        (Some(expiry), ContactReadiness::Renew(Renewal::Card))
    );
    import_owner(&reader, &owner);
    assert!(matches!(state(),(Some(t),ContactReadiness::Ready{..}) if t==expiry));
    compare(cx);
    reader
        .retire_checked(id, code, core::Retirement::LostDevice)
        .unwrap();
    click(cx, "verify");
    assert_eq!(state(), (None, ContactReadiness::LostDevice));
    assert!(element_bounds(cx, "device-code-retired").is_some());
}

#[cfg(feature = "guest-candidate")]
#[gpui::test]
fn guest_share_preserves_selection_and_dismisses_the_secret(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pass = || Some("temporary fixture vault".into());
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    Profile::create(dir.path(), "Sender", &owner, pass()).unwrap();
    let input = dir.path().join("note.txt");
    let archive = dir.path().join("attachment.mguest");
    fs::write(&input, b"selected").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(570.), px(940.)));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.set_inputs(vec![input.clone()], w, cx);
        })
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, "add-contact").is_some());
    let guest = element_bounds(cx, "guest-copy").unwrap();
    let share = element_bounds(cx, "shared-copy").unwrap();
    assert!(guest.right() <= px(570.) && guest.top() == share.top());
    click(cx, "guest-copy");
    assert!(element_bounds(cx, "add-contact").is_none());
    click(cx, "shared-copy");
    assert!(element_bounds(cx, "add-contact").is_some());
    click(cx, "guest-copy");
    set_field(&view, cx, "pass", "temporary fixture vault");
    fs::rename(&input, dir.path().join("moved")).unwrap();
    fs::write(&input, b"replacement").unwrap();
    click(cx, "run-file");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert!(!archive.exists());
    click(cx, "run-file");
    save_to(cx, &input);
    assert_eq!(fs::read(&input).unwrap(), b"replacement");
    cx.update(|w, cx| {
        let alert = gpui_base::test_support::find(w, &[], &("error-text", 0usize).into()).unwrap();
        assert_eq!(alert.role(), Some(gpui::Role::Alert));
        assert_eq!(alert.label(), view.read(cx).error.as_deref());
    });
    assert!(element_bounds(cx, "guest-reveal").is_none());
    click(cx, "run-file");
    save_to(cx, &archive);
    let revealed = |v: &Desktop| {
        v.receipt
            .as_ref()
            .unwrap()
            .guest
            .as_ref()
            .unwrap()
            .revealed
            .is_some()
    };
    cx.update(|_, cx| assert!(!revealed(view.read(cx))));
    click(cx, "guest-reveal");
    cx.update(|_, cx| assert!(revealed(view.read(cx))));
    click(cx, "guest-reveal");
    click(cx, "guest-clipboard");
    cx.update(|w, cx| {
        let status = gpui_base::test_support::find(w, &[], &"guest-copied".into()).unwrap();
        assert_eq!(status.role(), Some(gpui::Role::Status));
        assert!(status.label() == Some("Key copied. Send it over a separate trusted channel."));
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        assert_eq!(text.len(), 73);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    });
    click(cx, "done");
    cx.simulate_prompt_answer("Keep key");
    cx.run_until_parked();
    assert!(element_bounds(cx, "guest-reveal").is_some());
    click(cx, "done");
    cx.simulate_prompt_answer("Clear key");
    cx.run_until_parked();
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.receipt.is_none());
            v.drop_paths(std::slice::from_ref(&archive), w, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary fixture vault");
    click(cx, "run-file");
    cx.update(|_, cx| {
        let checked = view.read(cx).staged.as_ref().unwrap();
        assert_eq!(checked.report().name, "note.txt");
        assert!(checked.report().retained_copy);
    });
    let saved = dir.path().join("saved");
    cx.update(|w, cx| view.update(cx, |v, cx| v.export_review(w, cx)));
    save_to(cx, &saved);
    assert_eq!(fs::read(&saved).unwrap(), b"selected");
}

#[cfg(all(unix, feature = "guest-candidate"))]
#[gpui::test]
#[ignore = "run tests/guest/test_space.py with an isolated small volume"]
fn guest_publication_on_a_small_volume(cx: &mut TestAppContext) {
    let destination = std::env::var_os("MOOSEOFT_TEST_GUEST_DISK").unwrap();
    let small = tempfile::tempdir_in(destination).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("note.txt");
    fs::write(&input, b"synthetic note").unwrap();
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    Profile::create(dir.path(), "Sender", &owner, Some("test vault".into())).unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.set_inputs(vec![input.clone()], w, cx);
        })
    });
    cx.run_until_parked();
    click(cx, "guest-copy");
    set_field(&view, cx, "pass", "test vault");
    click(cx, "run-file");
    save_to(cx, &small.path().join("attachment.mguest"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        let error = v.error.as_deref().unwrap();
        assert!(error.contains("Not enough space") && !error.contains("MG1-"));
        assert!(v.receipt.is_none() && v.draft.guest && v.draft.file.is_some());
    });
    assert!(element_bounds(cx, "guest-reveal").is_none());
    assert_eq!(fs::read_dir(small.path()).unwrap().count(), 0);
    assert_eq!(fs::read(&input).unwrap(), b"synthetic note");

    // Retry the same draft on a drive with room for both copies.
    let retry = dir.path().join("retry.mguest");
    set_field(&view, cx, "pass", "test vault");
    click(cx, "run-file");
    save_to(cx, &retry);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_none() && v.has_guest_receipt() && retry.is_file());
    });
}

#[cfg(feature = "guest-candidate")]
#[gpui::test]
fn guest_share_rechecks_enrollment_after_the_picker_and_refuses_stdout(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let mut profile =
        Profile::create(dir.path(), "Sender", &owner, Some("test vault".into())).unwrap();
    let input = dir.path().join("note.txt");
    let archive = dir.path().join("attachment.mguest");
    fs::write(&input, b"selected").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(dir.path().into()),
            identity: None,
            file: None,
            stdout: true,
        },
    );
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.set_inputs(vec![input.clone()], w, cx);
        })
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, "guest-copy").is_none());
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.draft.guest = true;
            v.file_action(w, cx);
            assert!(v.error.as_deref().unwrap().contains("--stdout"));
            v.stdout = None;
            v.error = None;
            v.draft.retained = false;
            cx.notify();
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "test vault");
    click(cx, "run-file");
    let policy = owner.sign_company_policy(&profile.card, 1).unwrap();
    profile
        .install_company_policy(&policy, &owner.fingerprint())
        .unwrap();
    save_to(cx, &archive);
    assert!(!archive.exists());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.receipt.is_none() && v.draft.file.is_some());
    });
    // Reopen the enrolled draft. The sender is now also the required custodian.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.refresh();
            v.error = None;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(element_bounds(cx, "company-audience").is_some());
    click(cx, "run-file");
    assert!(
        cx.pending_prompt()
            .unwrap()
            .1
            .contains(&ui::grouped(profile.card.head()))
    );
    cx.simulate_prompt_answer("Continue to save");
    cx.run_until_parked();
    let updated = owner.sign_company_policy(&profile.card, 2).unwrap();
    profile
        .install_company_policy(&updated, &owner.fingerprint())
        .unwrap();
    save_to(cx, &archive);
    assert!(!archive.exists());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.receipt.is_none() && v.draft.file.is_some());
    });
}

#[cfg(feature = "guest-candidate")]
#[gpui::test]
fn guest_share_requires_managed_recovery_without_sender_access(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let _scope = core::test_support::managed_machine(root);
    let pass = || Some("synthetic".into());
    // Public test paper shared with the independent CLI recovery check.
    let company = Recovery::from_paper(&format!("{}vote", "zoo ".repeat(23))).unwrap();
    let issuer = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let kit = root.join("kit");
    let vault_pass = || Some("test vault".into());
    let vault = Profile::create(&root.join("custodian"), "Vault", &company, vault_pass()).unwrap();
    let signer = fixture_profile(&kit, "IT");
    let pins = core::provision::Pins {
        organization: "Test company".into(),
        authority: issuer.fingerprint(),
        signer: signer.card.head().into(),
    };
    fs::write(
        kit.join("company.policy"),
        issuer.sign_company_policy(&vault.card, 1).unwrap(),
    )
    .unwrap();
    let renew = |sequence| {
        let contact = vault
            .introduction(&vault.unlock(vault_pass()).unwrap())
            .unwrap();
        fs::write(kit.join("company.contact"), contact).unwrap();
        let renewal = signer
            .issue_renewal(
                &signer.unlock(pass()).unwrap(),
                &kit,
                &pins,
                vault.card.head(),
                sequence,
            )
            .unwrap();
        fs::write(kit.join("company.renewal"), renewal).unwrap();
    };
    renew(1);
    core::provision::install(&kit, pins.clone(), vault.card.head(), 1, 1).unwrap();

    let home = root.join("employee");
    let sender = fixture_profile(&home, "Sender");
    let input = root.join("note.txt");
    let out = root.join("share.mguest");
    fs::write(&input, b"example").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(home),
            identity: None,
            file: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(1000.), px(1400.)));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Share), w, cx);
            v.set_inputs(vec![input], w, cx);
        })
    });
    cx.run_until_parked();
    click(cx, "guest-copy");
    click(cx, "include-me");
    cx.update(|_, cx| assert!(!view.read(cx).draft.retained));
    assert!(element_bounds(cx, "company-audience").is_some());
    set_field(&view, cx, "pass", "synthetic");
    click(cx, "run-file");
    let (title, body) = cx.pending_prompt().unwrap();
    assert_eq!(title, "Required company recovery");
    assert!(body.contains("Vault") && body.contains("Include me off"));
    assert!(body.contains(&ui::grouped(vault.card.fingerprint())));
    assert!(body.contains(&ui::grouped(vault.card.head())));
    cx.simulate_prompt_answer("Go back");
    cx.run_until_parked();
    cx.update(|w, _| {
        let save = gpui_base::test_support::find(w, &[], &"run-file".into()).unwrap();
        assert_eq!(save.focused(), Some(true));
    });
    assert!(!out.exists() && !cx.did_prompt_for_new_path());
    click(cx, "run-file");
    cx.simulate_prompt_answer("Continue to save");
    cx.run_until_parked();
    // The approval expires with the save picker open. No key or bytes may escape.
    let day = |days: u64| core::test_support::at_time(1_800_000_001 + days * 86_400);
    let _expired = day(31);
    save_to(cx, &out);
    assert!(!out.exists() && element_bounds(cx, "guest-reveal").is_none());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.receipt.is_none() && v.draft.guest);
    });

    renew(2);
    core::provision::update(&kit, None).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.refresh();
            cx.notify();
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "synthetic");
    click(cx, "run-file");
    cx.simulate_prompt_answer("Continue to save");
    cx.run_until_parked();
    // Renewal during this picker extends only the reviewed device's deadline.
    let _renewed = day(55);
    renew(3);
    core::provision::update(&kit, None).unwrap();
    let _past_original_deadline = day(62);
    save_to(cx, &out);
    let bytes = fs::read(&out).unwrap();
    cx.update(|_, cx| {
        let receipt = view.read(cx).receipt.as_ref().unwrap();
        let key = &receipt.guest.as_ref().unwrap().key;
        assert_eq!(
            &*core::guest::review(&bytes, key).unwrap().approve(),
            b"example"
        );
    });
    for reader in [
        ReaderIdentity::daily(&vault, &vault.unlock(vault_pass()).unwrap()).unwrap(),
        ReaderIdentity::recovery(&company, None).unwrap(),
    ] {
        let mut plain = Vec::new();
        reader
            .decrypt(
                &bytes[..],
                core::Destination::Stream(&mut plain),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(plain, b"example");
    }
    for profile in [&sender, &signer] {
        assert!(
            ReaderIdentity::daily(profile, &profile.unlock(pass()).unwrap())
                .unwrap()
                .check_file(&bytes[..])
                .is_err()
        );
    }
    #[cfg(unix)]
    if let Some(binary) = std::env::var_os("MOOSEOFT_TEST_CLI") {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest/test_share.py");
        let status = std::process::Command::new("python3")
            .arg("-B")
            .arg(script)
            .arg(binary)
            .arg("--desktop")
            .arg(root)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "CLI recovery of the Desktop attachment failed"
        );
    }
}

#[cfg(feature = "guest-candidate")]
mod guest_exchange;
