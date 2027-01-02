//! Exercise the real Share, review and save actions with disposable vaults.
use super::*;

const VAULT: &str = "test vault";
fn sender_words() -> String {
    format!("{}art", "abandon ".repeat(23))
}

fn company_words() -> String {
    format!("{}vote", "zoo ".repeat(23))
}

fn launch(home: &Path) -> Launch {
    Launch {
        home: Some(home.into()),
        identity: None,
        file: None,
        stdout: false,
    }
}

fn open(view: &Entity<Desktop>, cx: &mut VisualTestContext, input: &Path, words: Option<&str>) {
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::Open), w, cx);
            v.selected_file(input.into(), cx);
            if words.is_some() {
                v.draft.key = KeySource::Paper;
            }
            cx.notify();
        })
    });
    cx.run_until_parked();
    if let Some(words) = words {
        paste_words(view, cx, 0, words);
    } else {
        set_field(view, cx, "pass", VAULT);
    }
    click(cx, "run-file");
}

fn refused(view: &Entity<Desktop>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.error.is_some() && v.staged.is_none() && v.receipt.is_none());
        assert!(v.screen != Screen::Review);
    });
    assert!(!cx.did_prompt_for_new_path() && element_bounds(cx, "approve").is_none());
}

#[gpui::test]
fn guest_vectors_require_current_review_and_preserve_signed_dispatch(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/packages");
    let vectors = packages.join("guest-v1");
    let (view, cx) = desk(cx, launch(&root.join("fresh")));
    cx.simulate_resize(size(px(1000.), px(1300.)));
    let out = root.join("saved");
    let input = root.join("renamed.moose");
    for name in [
        "wrong-paper",
        "foreign-retained",
        "duplicate-key",
        "guest-only",
    ] {
        fs::copy(vectors.join(format!("{name}.mguest")), &input).unwrap();
        open(&view, cx, &input, Some(&company_words()));
        refused(&view, cx);
        assert!(!out.exists());
    }
    fs::copy(vectors.join("required-company.mguest"), &input).unwrap();
    open(&view, cx, &input, Some(&company_words()));
    click(cx, "decline");
    assert!(!out.exists() && !cx.did_prompt_for_new_path());
    cx.update(|_, cx| assert!(view.read(cx).staged.is_none()));
    open(&view, cx, &input, Some(&company_words()));
    cx.update(|_, cx| {
        let report = view.read(cx).staged.as_ref().unwrap().report();
        assert_eq!(report.envelope, core::EnvelopeSuite::Guest);
        assert!(report.requires_review() && !report.retained_copy);
        assert_eq!(report.name, "sample.bin");
    });
    fs::write(&input, b"switched").unwrap();
    click(cx, "approve");
    save_to(cx, &out);
    let bytes = fs::read(out).unwrap();
    assert!(bytes.len() == 65537 && bytes.iter().copied().eq((0..=255).cycle().take(65537)));
    cx.update(|_, cx| assert!(view.read(cx).staged.is_none()));

    let signed = root.join("ordinary.mguest");
    fs::copy(packages.join("signed-v1.moose"), &signed).unwrap();
    open(&view, cx, &signed, Some(&sender_words()));
    cx.update(|_, cx| {
        let report = view.read(cx).staged.as_ref().unwrap().report();
        assert_eq!(report.envelope, core::EnvelopeSuite::MlKem1024P384Aes256);
    });
    click(cx, "decline");
}

#[cfg(unix)]
fn write_samples(
    tcx: &mut TestAppContext,
    root: &Path,
    company: bool,
    samples: &[(usize, bool)],
    receipts: &mut impl std::io::Write,
) {
    let home = root.join(if company { "employee" } else { "sender" });
    let (view, cx) = desk(tcx, launch(&home));
    cx.simulate_resize(size(px(1000.), px(1400.)));
    for &(length, retained) in samples {
        let dir = root.join(length.to_string());
        fs::create_dir(&dir).unwrap();
        let source = dir.join("sample.bin");
        let out = dir.join("desktop.mguest");
        let data: Vec<u8> = (0..=255).cycle().take(length).collect();
        fs::write(&source, data).unwrap();
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Screen::File(Mode::Share), w, cx);
                v.set_inputs(vec![source], w, cx);
            })
        });
        cx.run_until_parked();
        click(cx, "guest-copy");
        if !retained {
            click(cx, "include-me");
        }
        set_field(&view, cx, "pass", VAULT);
        click(cx, "run-file");
        if length > 32 * 1024 * 1024 {
            refused(&view, cx);
            assert!(!out.exists());
            continue;
        }
        if company {
            assert_eq!(cx.pending_prompt().unwrap().0, "Required company recovery");
            cx.simulate_prompt_answer("Continue to save");
            cx.run_until_parked();
        }
        save_to(cx, &out);
        cx.update(|_, cx| {
            let receipt = view
                .read(cx)
                .receipt
                .as_ref()
                .unwrap()
                .guest
                .as_ref()
                .unwrap();
            assert!(receipt.revealed.is_none() && out.is_file());
            receipts
                .write_all(receipt.key.text().as_str().as_bytes())
                .unwrap();
            receipts.write_all(receipt.reference.as_bytes()).unwrap();
        });
        // The last sample also exercises the actual clipboard image in the
        // offline browser. Keep it on the same private pipe as the test keys.
        #[cfg(target_os = "macos")]
        if length == 32 * 1024 * 1024 && std::env::var_os("MOOSEOFT_GUEST_BROWSER").is_some() {
            click(cx, "guest-qr");
            click(cx, "guest-qr-copy");
            cx.update(|_, cx| {
                let item = cx.read_from_clipboard().unwrap();
                let [gpui::ClipboardEntry::Image(image)] = item.entries() else {
                    panic!("expected the guest QR image")
                };
                receipts.write_all(&image.bytes).unwrap();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
            });
        }
        click(cx, "done");
        cx.simulate_prompt_answer("Clear key");
        cx.run_until_parked();
    }
}

#[cfg(unix)]
#[gpui::test]
#[ignore = "run tests/guest/exchange.sh with the offline interop environment"]
fn integrated_guest_exchange(tcx: &mut TestAppContext) {
    use std::process::{Command, Stdio};
    let binary = std::env::var_os("MOOSEOFT_TEST_CLI").expect("supply the just-built guest CLI");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let pass = || Some(VAULT.into());
    let owner = Recovery::from_paper(&sender_words()).unwrap();
    let company = Recovery::from_paper(&company_words()).unwrap();
    Profile::create(&root.join("sender"), "Local sender", &owner, pass()).unwrap();
    let mut work = Profile::create(&root.join("employee"), "Local sender", &owner, pass()).unwrap();
    let vault = Profile::create(&root.join("custodian"), "Custodian", &company, pass()).unwrap();
    for (profile, peer) in [(&work, &vault), (&vault, &work)] {
        profile
            .import(
                &peer.introduction(&peer.unlock(pass()).unwrap()).unwrap(),
                None,
            )
            .unwrap();
        profile
            .confirm_device(peer.card.fingerprint(), peer.card.head())
            .unwrap();
    }
    work.install_company_policy(
        &owner.sign_company_policy(&vault.card, 1).unwrap(),
        &owner.fingerprint(),
    )
    .unwrap();

    // Only the helper's private stdin receives the nine key/reference pairs.
    let mut receipts = zeroize::Zeroizing::new(Vec::with_capacity(65536));
    write_samples(
        tcx,
        root,
        false,
        &[
            (0, false),
            (1, true),
            (4027, true),
            (65535, false),
            (33554433, false),
        ],
        &mut *receipts,
    );
    write_samples(
        tcx,
        root,
        true,
        &[
            (4028, true),
            (4029, false),
            (65536, true),
            (65537, false),
            (33554432, true),
        ],
        &mut *receipts,
    );
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest/test_exchange.py");
    let mut child = Command::new("python3")
        .arg("-B")
        .arg(helper)
        .arg(binary)
        .arg(root)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), &receipts).unwrap();
    drop(receipts);
    assert!(
        child.wait().unwrap().success(),
        "guest client exchange failed"
    );

    let (view, cx) = desk(tcx, launch(&root.join("custodian")));
    cx.simulate_resize(size(px(1000.), px(1400.)));
    let contacts = vault.path().with_extension("contacts");
    let trusted = fs::read(&contacts).unwrap();
    for case in [
        "bad-name",
        "bad-signature",
        "bad-membership",
        "missing-guest",
        "wrong-paper",
        "truncated",
        "unsupported",
    ] {
        open(&view, cx, &root.join(format!("{case}.mguest")), None);
        refused(&view, cx);
        assert!(
            fs::read(&contacts).unwrap() == trusted,
            "{case} changed trust"
        );
    }
    for file in ["65537/cli.mguest", "independent.mguest"] {
        open(&view, cx, &root.join(file), None);
        cx.update(|_, cx| {
            let report = view.read(cx).staged.as_ref().unwrap().report();
            assert_eq!(report.envelope, core::EnvelopeSuite::Guest);
            assert!(!report.retained_copy);
        });
        let saved = root.join("export");
        click(cx, "approve");
        save_to(cx, &saved);
        assert!(fs::read(&saved).unwrap() == fs::read(root.join("65537/sample.bin")).unwrap());
        fs::remove_file(saved).unwrap();
    }
}

#[track_caller]
fn focused_control(cx: &mut VisualTestContext, id: &'static str) {
    next_frame(cx);
    let (control, size) = cx.update(|w, _| {
        (
            gpui_base::test_support::find(w, &[], &id.into()).unwrap(),
            w.viewport_size(),
        )
    });
    assert_eq!(control.focused(), Some(true), "focus should be on {id}");
    let bounds = control.bounds();
    assert!(
        bounds.top() >= px(0.)
            && bounds.bottom() <= size.height
            && bounds.left() >= px(0.)
            && bounds.right() <= size.width,
        "{id} is outside the window: {bounds:?}"
    );
}

#[gpui::test]
fn guest_keyboard_handoff_at_minimum_size(cx: &mut TestAppContext) {
    keyboard_handoff(cx, false);
}

#[gpui::test]
fn guest_keyboard_handoff_with_large_text(cx: &mut TestAppContext) {
    keyboard_handoff(cx, true);
}

fn keyboard_handoff(cx: &mut TestAppContext, large_text: bool) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Travel plan - updated.txt");
    fs::write(&input, b"synthetic").unwrap();
    let output = dir.path().join("attachment.mguest");
    fixture_profile(dir.path(), "Local sender");
    let (view, cx) = desk(cx, launch(dir.path()));
    if large_text {
        cx.update(|_, cx| gpui_component::Theme::update(cx, |theme| theme.font_size *= 2.));
    }
    cx.simulate_resize(size(px(570.), px(440.)));
    cx.update(|w, cx| view.update(cx, |v, cx| v.navigate(Screen::File(Mode::Share), w, cx)));
    cx.run_until_parked();
    tab_to(cx, "guest-copy", 25);
    focused_control(cx, "guest-copy");
    press_enter(cx);
    cx.update(|w, cx| {
        assert!(view.read(cx).draft.guest_share());
        let guest = gpui_base::test_support::find(w, &[], &"guest-copy".into()).unwrap();
        assert_eq!(guest.selected(), Some(true));
    });
    tab_to(cx, "choose-file", 25);
    focused_control(cx, "choose-file");
    assert!(
        element_bounds(cx, "choose-file").unwrap().bottom()
            <= element_bounds(cx, "cancel-file").unwrap().top()
    );
    press_enter(cx);
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    focused_control(cx, "choose-file");
    press_enter(cx);
    cx.simulate_path_prompt_response(|_| Some(vec![input.clone()]));
    cx.run_until_parked();
    focused_control(cx, "choose-file");
    tab_to(cx, "include-me", 10);
    focused_control(cx, "include-me");
    let retention = element_bounds(cx, "include-me").unwrap();
    assert!(retention.bottom() <= element_bounds(cx, "run-file").unwrap().top());
    press_enter(cx);
    cx.update(|_, cx| assert!(!view.read(cx).draft.retained));
    cx.simulate_keystrokes("tab");
    cx.simulate_input("synthetic");
    tab_to(cx, "run-file", 10);
    focused_control(cx, "run-file");
    press_enter(cx);
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    focused_control(cx, "run-file");
    assert!(!output.exists());
    press_enter(cx);
    save_to(cx, &output);
    focused_control(cx, "reveal");
    assert!(output.is_file());
    assert!(
        element_bounds(cx, "guest-instructions").is_some(),
        "missing editable instructions"
    );
    // The attachment instructions are editable. The reference and reader
    // address are fixed by the receipt, even after editing.
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("shift-tab");
    focused_control(cx, "reveal");
    cx.simulate_keystrokes("tab");
    for edit in [
        "MG1-do-not-paste",
        "https://example.invalid/",
        "For our trip. ",
    ] {
        cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(edit.to_owned())));
        cx.dispatch_action(gpui_component::input::Paste);
        cx.run_until_parked();
    }
    tab_to(cx, "guest-copy-instructions", 2);
    focused_control(cx, "guest-copy-instructions");
    press_enter(cx);
    cx.update(|_, cx| {
        let public = cx.read_from_clipboard().unwrap().text().unwrap();
        let receipt = view.read(cx).receipt.as_ref().unwrap();
        let guest = receipt.guest.as_ref().unwrap();
        assert!(receipt.path.as_deref() == Some(output.as_path()));
        assert!(public.contains("For our trip.") && public.contains("separately"));
        assert!(public.contains(&guest.reference));
        assert!(public.contains("https://open.mooseoft.com/") && public.contains("Beta"));
        assert!(!public.contains("http://127.0.0.1:8765/") && !public.contains("example.invalid"));
        assert!(!public.contains("MG1-") && !public.contains("Travel plan"));
        assert!(!public.contains("attachment.mguest"));
    });
    focused_control(cx, "guest-copy-instructions");
    assert!(
        element_bounds(cx, "guest-instructions-status")
            .unwrap()
            .bottom()
            <= element_bounds(cx, "done").unwrap().top()
    );
    // Typing bypasses the paste hook. Check again at the actual copy boundary.
    cx.simulate_keystrokes("shift-tab");
    cx.simulate_input("MG1-");
    tab_to(cx, "guest-copy-instructions", 2);
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("unchanged".into())));
    press_enter(cx);
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .error
                .as_deref()
                .unwrap()
                .contains("Nothing copied")
        );
        assert!(cx.read_from_clipboard().unwrap().text().as_deref() == Some("unchanged"));
    });
    assert!(element_bounds(cx, "guest-instructions-status").is_none());
    tab_to(cx, "guest-copy-message", 2);
    focused_control(cx, "guest-copy-message");
    press_enter(cx);
    cx.update(|_, cx| {
        let private = cx.read_from_clipboard().unwrap().text().unwrap();
        let guest = view
            .read(cx)
            .receipt
            .as_ref()
            .unwrap()
            .guest
            .as_ref()
            .unwrap();
        assert!(private.contains(&guest.reference) && private.contains("independently"));
        assert!(private.contains("https://open.mooseoft.com/") && !private.contains("127.0.0.1"));
        assert!(private.ends_with(guest.key.text().as_str()));
        assert!(!private.contains("For our trip.") && !private.contains("Travel plan"));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    });
    focused_control(cx, "guest-copy-message");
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
    tab_to(cx, "guest-reveal", 4);
    focused_control(cx, "guest-reveal");
    press_enter(cx);
    cx.update(|_, cx| assert!(revealed(view.read(cx))));
    focused_control(cx, "guest-reveal");
    press_enter(cx);
    tab_to(cx, "guest-clipboard", 2);
    focused_control(cx, "guest-clipboard");
    press_enter(cx);
    cx.update(|_, cx| {
        assert!(cx.read_from_clipboard().unwrap().text().unwrap().len() == 73);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    });
    focused_control(cx, "guest-clipboard");
    assert!(element_bounds(cx, "guest-copied").unwrap().bottom() <= px(440.));
    tab_to(cx, "guest-qr", 2);
    focused_control(cx, "guest-qr");
    press_enter(cx);
    assert!(element_bounds(cx, "guest-symbol").is_some());
    tab_to(cx, "guest-copy-caption", 2);
    focused_control(cx, "guest-copy-caption");
    press_enter(cx);
    cx.update(|_, cx| {
        let caption = cx.read_from_clipboard().unwrap().text().unwrap();
        let guest = view
            .read(cx)
            .receipt
            .as_ref()
            .unwrap()
            .guest
            .as_ref()
            .unwrap();
        assert!(caption.contains(&guest.reference) && caption.contains("independently"));
        assert!(caption.contains("https://open.mooseoft.com/") && !caption.contains("127.0.0.1"));
        assert!(!caption.contains("MG1-") && !caption.contains("Travel plan"));
    });
    #[cfg(any(target_os = "macos", windows))]
    {
        tab_to(cx, "guest-qr-copy", 2);
        focused_control(cx, "guest-qr-copy");
        press_enter(cx);
        cx.update(|_, cx| {
            let item = cx.read_from_clipboard().unwrap();
            assert!(item.text().is_none());
            let [gpui::ClipboardEntry::Image(image)] = item.entries() else {
                panic!("expected only a secret QR image")
            };
            assert!(image.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
        });
        focused_control(cx, "guest-qr-copy");
        assert!(element_bounds(cx, "guest-copied").unwrap().bottom() <= px(440.));
    }
    tab_to(cx, "done", 4);
    focused_control(cx, "done");
    assert!(!cx.simulate_close());
    cx.simulate_prompt_answer("Keep key");
    cx.run_until_parked();

    focused_control(cx, "done");
    press_enter(cx);
    cx.simulate_prompt_answer("Clear key");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).receipt.is_none()));
}
