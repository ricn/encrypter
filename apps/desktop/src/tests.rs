use crate::{Desktop, Launch, desktop, ui};
use desktop::{KeySource, Mode, Screen};
use gpui::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use gpui_component::{Root, WindowExt};
use mooseoft_app::{self as core, Profile, ReaderIdentity, Recovery};
use std::{fs, path::Path};

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let area = cx.debug_bounds(selector).expect("control rendered");
    cx.simulate_click(area.center(), Modifiers::none());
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

#[gpui::test]
fn about_copies_build_details_and_preserves_the_open_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private draft.age");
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
    let position = cx.debug_bounds("about-entry").unwrap().center();
    cx.simulate_mouse_move(position, None, Modifiers::none());
    click(cx, "about-entry");
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    let pointer = gpui::point(px(280.), px(200.));
    cx.simulate_mouse_move(pointer, None, Modifiers::none());
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: pointer,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-2000.))),
        ..Default::default()
    });
    assert!(
        cx.debug_bounds("about-libraries").unwrap().bottom()
            <= cx.debug_bounds("about-copy").unwrap().top(),
        "library list scrolls above the footer"
    );
    click(cx, "about-copy");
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
}

#[gpui::test]
fn signed_fixture_requires_review_and_exports_the_checked_bytes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("received file.age");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/signed-v1.moose.age"),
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
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.draft.key = KeySource::Paper;
            let words = v.input("words", "", true, w, cx);
            let fixture = format!("{}art", "abandon ".repeat(23));
            words.update(cx, |s, cx| s.set_value(fixture, w, cx));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "file-action");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Review, "{:?}", v.error);
        assert!(!v.staged.as_ref().unwrap().report().warnings.is_empty());
    });
    click(cx, "read-report");
    assert_eq!(cx.pending_prompt().unwrap().0, "Sender report");
    cx.simulate_prompt_answer("Go back");
    cx.run_until_parked();
    assert!(!cx.did_prompt_for_new_path());
    assert!(!out.exists());
    fs::write(input, b"changed since review").unwrap();
    click(cx, "review-save");
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert!(!out.exists());
    click(cx, "review-save");
    cx.simulate_new_path_selection(|_| Some(out.clone()));
    cx.run_until_parked();
    assert_eq!(
        fs::read(out).unwrap(),
        include_bytes!("../../../testdata/age/message.txt")
    );
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Done));
}

#[gpui::test]
fn restored_vault_recovers_an_archive_and_reads_it_again_with_daily_credentials(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("old archive.moose.age");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/signed-v1.moose.age"),
    )
    .unwrap();
    let launch = Launch {
        file: None,
        home: Some(dir.path().into()),
        identity: None,
        stdout: false,
    };
    let (view, cx) = desk(cx, launch);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::Restore, w, cx);
            v.vault = true;
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "name", "Restored identity");
    set_field(&view, cx, "words", &format!("{}art", "abandon ".repeat(23)));
    set_field(&view, cx, "pass", "temporary fixture vault");
    set_field(&view, cx, "repeat", "temporary fixture vault");
    click(cx, "enrollment-next");
    click(cx, "enroll");
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.screen == Screen::File(Mode::Archive), "{:?}", v.error);
            assert!(v.restored.is_some());
            v.selected_file(input, cx);
            v.file_action(w, cx);
        })
    });
    cx.run_until_parked();
    let restored = dir.path().join("restored.moose.age");
    click(cx, "review-save");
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
    click(cx, "file-action");
    click(cx, "review-save");
    let plain = dir.path().join("plain.txt");
    save_to(cx, &plain);
    assert_eq!(
        fs::read(plain).unwrap(),
        include_bytes!("../../../testdata/age/message.txt")
    );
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
    bob.verify_contact(alice_id, alice_id, None).unwrap();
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
            v.import_card(Some(bob_card.clone()), w, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "fingerprint", &alice_id[..63]);
    cx.run_until_parked();
    assert!(cx.debug_bounds("fingerprints-match").is_none());
    assert!(cx.debug_bounds("fingerprints-differ").is_none());
    set_field(&view, cx, "fingerprint", alice_id);
    cx.run_until_parked();
    assert!(cx.debug_bounds("fingerprints-differ").is_some());
    cx.update(|w, cx| view.update(cx, |v, cx| v.verify(w, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::Verify && v.error.is_some());
        assert!(v.people.iter().all(|p| !p.usable));
    });
    cx.update(|w, cx| {
        view.update(cx, |v, cx| v.import_card(Some(bob_card), w, cx));
    });
    cx.run_until_parked();
    click(cx, "verify-contact");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.value("fingerprint", cx).is_empty());
        assert!(v.screen == Screen::Verify && v.error.is_none());
    });
    set_field(
        &view,
        cx,
        "fingerprint",
        &ui::grouped(bob.card.fingerprint()),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("fingerprints-match").is_some());
    cx.update(|_, cx| assert!(view.read(cx).people.iter().all(|p| !p.usable)));
    click(cx, "verify-contact");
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
    let audience = cx.debug_bounds("shared-copy").unwrap();
    let footer = cx.debug_bounds("file-action").unwrap();
    let pointer = gpui::point(px(300.), px(280.));
    cx.simulate_mouse_move(pointer, None, Modifiers::none());
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: pointer,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-70.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("shared-copy").unwrap().origin.y < audience.origin.y);
    assert_eq!(cx.debug_bounds("file-action").unwrap(), footer);
    assert!(footer.bottom() <= px(440.));
    click(cx, "file-action");
    let out = dir.path().join("parcel.moose.age");
    save_to(cx, &out);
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
    click(cx, "personal-copy");
    click(cx, "file-action");
    let private = dir.path().join("personal.age");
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
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::People));
}

#[gpui::test]
fn raw_age_round_trip_with_no_profile(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let words = format!("{}art", "abandon ".repeat(23));
    let owner = Recovery::derive(&core::parse_phrase(&words).unwrap()).unwrap();
    let source = dir.path().join("source");
    fs::write(&source, b"Age interoperability").unwrap();
    let (view, cx) = desk(
        cx,
        Launch {
            file: None,
            home: Some(dir.path().into()),
            identity: None,
            stdout: false,
        },
    );
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::RawEncrypt), w, cx);
            v.selected_file(source, cx);
        })
    });
    cx.run_until_parked();
    set_field(
        &view,
        cx,
        "recipients",
        &owner.reading.to_public().to_string(),
    );
    click(cx, "file-action");
    let cipher = dir.path().join("parcel.age");
    save_to(cx, &cipher);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Screen::File(Mode::RawDecrypt), w, cx);
            v.draft.key = KeySource::Paper;
            v.selected_file(cipher, cx);
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "words", &words);
    click(cx, "file-action");
    let out = dir.path().join("opened");
    save_to(cx, &out);
    assert_eq!(fs::read(out).unwrap(), b"Age interoperability");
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
            assert_eq!(
                v.profiles.unavailable[0].legacy().unwrap().name,
                "Classic fixture"
            );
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
    set_field(&view, cx, "words", &core::new_phrase().unwrap().to_string());
    set_field(&view, cx, "pass", "vault test");
    set_field(&view, cx, "repeat", "vault test");
    click(cx, "enrollment-next");
    click(cx, "enroll");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.screen == Screen::File(Mode::Protect), "{:?}", v.error);
        assert_eq!(v.draft.paths.first(), Some(&source));
        assert!(v.restored.is_none());
    });
    set_field(&view, cx, "pass", "vault test");
    click(cx, "file-action");
    let protected = dir.path().join("minutes.age");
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
fn a_blocked_recipient_can_only_be_removed(cx: &mut TestAppContext) {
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
        alice.verify_contact(id, id, None).unwrap();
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
    let row = "recipient-2acd97b0e978ff4bf0d38a5503e97d26d1585c38dd4485bae4bb14601ca69f20";
    click(cx, row);
    cx.update(|_, cx| assert!(!view.read(cx).draft.recipients.contains(id)));
    click(cx, row);
    cx.update(|_, cx| {
        let selected = &view.read(cx).draft.recipients;
        assert_eq!(selected.len(), 1);
        assert!(selected.contains(other));
    });
}

#[gpui::test]
fn stdout_requires_the_updated_sender_report_even_for_an_empty_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let owner = Recovery::derive(&core::new_phrase().unwrap()).unwrap();
    let pass = || Some("vault test".into());
    let profile = Profile::create(dir.path(), "Alice", &owner, pass()).unwrap();
    let file = dir.path().join("empty.moose.age");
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
    click(cx, "file-action");
    let other_home = tempfile::tempdir().unwrap();
    let fork = Profile::create(other_home.path(), "Alice", &owner, pass()).unwrap();
    profile
        .import(
            &fork.introduction(&fork.unlock(pass()).unwrap()).unwrap(),
            None,
        )
        .unwrap();
    assert!(!pipe.complete());
    click(cx, "review-save");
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
    let input = dir.path().join("received.age");
    fs::write(
        &input,
        include_bytes!("../../../testdata/packages/collection-v1.moose.age"),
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
    set_field(&view, cx, "words", &format!("{}art", "abandon ".repeat(23)));
    click(cx, "file-action");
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
            2
        );
    });
    let out = dir.path().join("Reopened");
    click(cx, "review-save");
    save_to(cx, &out);
    assert_eq!(fs::read(out.join("Letter.txt")).unwrap(), b"Hello!\n");
    assert_eq!(
        fs::read(out.join("Photos/Summer/photo.bin")).unwrap(),
        (0..=255).collect::<Vec<u8>>()
    );
    assert_eq!(
        fs::read_dir(out.join("Photos/Summer/Empty"))
            .unwrap()
            .count(),
        0
    );
}

#[gpui::test]
fn desktop_protects_files_and_folders_dropped_on_the_desk(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let words = core::new_phrase().unwrap();
    let home = dir.path().join("profile");
    Profile::create(
        &home,
        "Sender",
        &Recovery::derive(&words).unwrap(),
        Some("test vault".into()),
    )
    .unwrap();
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
    click(cx, "file-action");
    let cipher = dir.path().join("parcel.moose.age");
    save_to(cx, &cipher);
    let output = dir.path().join("opened");
    ReaderIdentity::recovery(Recovery::derive(&words).unwrap(), None)
        .unwrap()
        .decrypt(
            fs::File::open(cipher).unwrap(),
            core::Destination::Directory(&output),
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(fs::read(output.join("Letter")).unwrap(), b"hello");
    assert!(output.join("Photos").is_dir());
}

#[gpui::test]
fn first_identity_setup_and_external_folder_changes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("profiles");
    let (view, cx) = desk(
        cx,
        Launch {
            home: Some(home.clone()),
            file: None,
            identity: None,
            stdout: false,
        },
    );
    cx.simulate_resize(size(px(570.), px(730.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("identity-welcome").is_some());
    click(cx, "create-identity");
    set_field(&view, cx, "name", "River");
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.vault = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    set_field(&view, cx, "pass", "temporary test vault");
    set_field(&view, cx, "repeat", "temporary test vault");
    click(cx, "enrollment-next");
    let answers = cx.update(|_, cx| {
        view.read(cx)
            .enrollment
            .as_ref()
            .unwrap()
            .confirmation_words()
    });
    click(cx, "confirm-backup");
    click(cx, "enroll");
    cx.update(|_, cx| assert!(view.read(cx).screen == Screen::Confirm));
    assert!(!home.exists());
    for (field, word) in ["word1", "word2"].into_iter().zip(answers) {
        set_field(&view, cx, field, &word);
    }
    click(cx, "enroll");
    assert!(cx.debug_bounds("active-identity").is_some());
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
    assert!(cx.debug_bounds("identity-welcome").is_some());
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.active.is_none() && v.people.is_empty() && v.profile_error.is_none());
    });
    fs::remove_dir_all(&home).unwrap();
    tick(cx);
    assert!(cx.debug_bounds("identity-welcome").is_some());
    fs::create_dir(&home).unwrap();
    fs::write(&path, b"incomplete profile").unwrap();
    tick(cx);
    cx.update(|_, cx| {
        assert!(!view.read(cx).empty_profile_folder());
        assert_eq!(view.read(cx).profiles.unavailable.len(), 1);
    });
    fs::copy(aside, path).unwrap();
    tick(cx);
    assert!(cx.debug_bounds("active-identity").is_some());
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
            file: Some(dir.path().join("draft.age")),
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
