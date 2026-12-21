use crate::{args::Encrypt, destination, file_input, report_company_access, terminal};
use anyhow::{Context, Result, ensure};
use mooseoft_app::{self as app, Collection, EncryptionRecipient, Profile};
use std::{
    io::{self, Write},
    path::Path,
};

pub fn run(args: Encrypt, profile: &Profile) -> Result<()> {
    run_with(args, profile, terminal::unlock, &mut io::stdout().lock())
}

fn run_with(
    args: Encrypt,
    profile: &Profile,
    unlock: impl FnOnce(&Profile) -> Result<app::Device>,
    stdout: &mut dyn Write,
) -> Result<()> {
    let first = args.inputs.first().context("choose a file or folder")?;
    let collection = if args.inputs.len() == 1 && (first == Path::new("-") || !first.is_dir()) {
        None
    } else {
        ensure!(
            !args.inputs.iter().any(|p| p == Path::new("-")),
            "standard input must be the only input"
        );
        Some(Collection::from_paths(&args.inputs)?)
    };
    let name = args
        .name
        .as_deref()
        .or_else(|| collection.as_ref().map(Collection::suggested_name))
        .or_else(|| first.file_name()?.to_str().filter(|s| *s != "-"))
        .unwrap_or("document");
    let keep_copy = !args.no_sender_copy;
    if args.preview {
        let audience = profile.preview_encryption(name, &args.to, keep_copy)?;
        let size = if let Some(tree) = &collection {
            format!("{} files · {} bytes", tree.file_count(), tree.byte_length())
        } else if first == Path::new("-") {
            "standard input".to_owned()
        } else {
            let meta = first
                .metadata()
                .with_context(|| format!("inspect {}", first.display()))?;
            if meta.is_file() {
                format!("{} bytes", meta.len())
            } else {
                "stream".to_owned()
            }
        };
        writeln!(stdout, "Signed name  {name}\nInput  {size}")?;
        for path in &args.inputs {
            writeln!(stdout, "  {path:?}")?;
        }
        return write_audience(stdout, profile, &audience);
    }

    let out = args.out.as_deref().context("choose --out or --preview")?;
    report_company_access(profile)?;
    let dest = destination(out, stdout);
    let audience = if let Some(tree) = &collection {
        eprintln!("{} files · {} bytes", tree.file_count(), tree.byte_length());
        let device = unlock(profile)?;
        terminal::stage("Encrypting and signing the collection…");
        profile.encrypt_collection(&device, tree, dest, name, &args.to, keep_copy)?
    } else {
        let device = unlock(profile)?;
        let input = file_input(first, Some(out), app::FileOperation::Protect)?;
        terminal::stage("Encrypting and signing the file…");
        profile.encrypt(&device, input, dest, name, &args.to, keep_copy)?
    };
    terminal::saved("Encrypted copy", out);
    write_audience(io::stderr().lock(), profile, &audience)
}

fn write_audience(
    mut out: impl Write,
    profile: &Profile,
    audience: &[EncryptionRecipient],
) -> Result<()> {
    writeln!(out, "Can open")?;
    for recipient in audience {
        let id = &recipient.fingerprint;
        let owner = if id == profile.card.fingerprint() {
            " (you)"
        } else {
            ""
        };
        let recovery = if profile
            .company_policy()
            .is_some_and(|policy| &policy.recipient == id)
        {
            " (company recovery)"
        } else {
            ""
        };
        writeln!(out, "  {}{owner}{recovery}  {id}", recipient.name)?;
    }
    Ok(out.flush()?)
}

#[test]
fn wrapping_failure_returns_status_one_without_output() -> Result<()> {
    use app::{Recovery, test_support};
    use std::{fs, process::ExitCode};

    let dir = tempfile::tempdir()?;
    let profile = Profile::create(
        &dir.path().join("home"),
        "Sender",
        &Recovery::derive(&app::new_phrase()?)?,
        Some("test vault".into()),
    )?;
    let input = dir.path().join("letter.txt");
    fs::write(&input, b"hello")?;
    let archive = dir.path().join("letter.moose");
    for slot in 0..2 {
        for out in [&archive, Path::new("-")] {
            let args = Encrypt {
                inputs: vec![input.clone()],
                out: Some(out.to_owned()),
                preview: false,
                to: vec![],
                no_sender_copy: false,
                name: None,
            };
            let mut stdout = Vec::new();
            test_support::fail_wrap_at(slot);
            let result = run_with(
                args,
                &profile,
                |p| p.unlock(Some("test vault".into())),
                &mut stdout,
            );
            assert!(
                result
                    .as_ref()
                    .is_err_and(|e| e.is::<rand::rngs::SysError>())
            );
            assert_eq!(crate::finish(result), ExitCode::from(1));
            assert!(!archive.try_exists()? && stdout.is_empty());
            test_support::assert_stage_released();
        }
    }
    Ok(())
}

#[test]
fn managed_preview_and_stream_use_the_same_required_recipient() -> Result<()> {
    use app::{Recovery, test_support};
    let root = tempfile::tempdir()?;
    let _scope = test_support::managed_machine(root.path());
    let (kit, pins, device) = test_support::managed_vector();
    app::provision::install(&kit, pins, &device, 1, 1)?;
    let owner = Recovery::derive(&app::new_phrase()?)?;
    let profile = Profile::create(
        &root.path().join("employee"),
        "Employee",
        &owner,
        Some("synthetic".into()),
    )?;
    let input = root.path().join("note");
    std::fs::write(&input, b"note")?;
    let cmd = |extra: &[&str]| {
        use clap::Parser;
        let cli = crate::Cli::try_parse_from(
            ["mooseoft", "encrypt", input.to_str().unwrap()]
                .into_iter()
                .chain(extra.iter().copied()),
        )
        .unwrap();
        let crate::Command::Encrypt(args) = cli.command else {
            panic!("encrypt expected")
        };
        args
    };
    let mut preview = Vec::new();
    run_with(
        cmd(&["--preview"]),
        &profile,
        |_| panic!("preview must not unlock"),
        &mut preview,
    )?;
    assert!(String::from_utf8(preview)?.contains("Vault (company recovery)"));
    let mut bytes = Vec::new();
    run_with(
        cmd(&["--out", "-"]),
        &profile,
        |p| p.unlock(Some("synthetic".into())),
        &mut bytes,
    )?;
    assert!(!bytes.is_empty());
    bytes.clear();
    app::provision::revoke()?;
    assert!(
        run_with(
            cmd(&["--out", "-"]),
            &profile,
            |_| panic!("revocation should block before any vault prompt"),
            &mut bytes
        )
        .is_err()
    );
    assert!(bytes.is_empty());
    Ok(())
}

#[test]
fn managed_recipient_name_requires_explicit_fingerprint() -> Result<()> {
    use app::{Recovery, test_support};
    let root = tempfile::tempdir()?;
    let _scope = test_support::managed_machine(root.path());
    let (kit, pins, device) = test_support::managed_vector();
    app::provision::install(&kit, pins, &device, 1, 1)?;
    let pass = || Some("synthetic".into());
    let employee = Profile::create(
        &root.path().join("employee"),
        "Employee",
        &Recovery::derive(&app::new_phrase()?)?,
        pass(),
    )?;
    let colleague = Profile::create(
        &root.path().join("colleague"),
        "Colleague",
        &Recovery::derive(&app::new_phrase()?)?,
        pass(),
    )?;
    let policy = employee.company_policy().unwrap();
    let who = &policy.name;
    let other = colleague.card.fingerprint();
    employee.import(
        &colleague.introduction(&colleague.unlock(pass())?)?,
        Some(who),
    )?;
    employee.confirm_device(other, colleague.card.head())?;
    assert!(employee.check_contact_edit(who).is_err());
    let input = root.path().join("test.bin");
    std::fs::write(&input, b"synthetic")?;
    let run = |selector: &str, preview: bool, stdout: &mut Vec<u8>| {
        let args = Encrypt {
            inputs: vec![input.clone()],
            out: (!preview).then(|| "-".into()),
            preview,
            to: vec![selector.into()],
            no_sender_copy: true,
            name: None,
        };
        run_with(args, &employee, |p| p.unlock(pass()), stdout)
    };
    for preview in [true, false] {
        let mut bytes = Vec::new();
        let err = run(who, preview, &mut bytes).unwrap_err();
        assert!(err.to_string().contains("full fingerprint"));
        assert!(bytes.is_empty());
    }
    let daily = colleague.unlock(pass())?;
    let reader = app::ReaderIdentity::daily(&colleague, &daily)?;
    for (selector, shared) in [(policy.recipient.as_str(), false), (other, true)] {
        let mut preview = Vec::new();
        run(selector, true, &mut preview)?;
        let audience = String::from_utf8(preview)?;
        assert!(audience.contains(&policy.recipient));
        assert_eq!(audience.contains(other), shared);
        let mut archive = Vec::new();
        run(selector, false, &mut archive)?;
        assert_eq!(reader.check_file(&archive[..]).is_ok(), shared);
    }
    Ok(())
}
