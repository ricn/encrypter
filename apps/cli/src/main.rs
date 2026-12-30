mod args;
mod encrypt;
mod provision;
mod terminal;

use anyhow::{Context, Result, ensure};
use app::{Destination, Profile, ReaderIdentity};
use args::*;
use clap::{CommandFactory, Parser};
use mooseoft_app as app;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};

fn input(path: &Path) -> Result<Box<dyn Read>> {
    if path == Path::new("-") {
        Ok(Box::new(io::stdin().lock()))
    } else {
        Ok(Box::new(
            File::open(path).with_context(|| format!("open {}", path.display()))?,
        ))
    }
}

/// Use the actual opened file for the size hint. Pipes are checked as data arrives.
fn file_input(
    path: &Path,
    out: Option<&Path>,
    operation: app::FileOperation,
) -> Result<Box<dyn Read>> {
    if path == Path::new("-") {
        return Ok(terminal::track_input(input(path)?, None));
    }
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let meta = file.metadata()?;
    if meta.is_file() {
        operation.check_space(meta.len(), out.filter(|p| *p != Path::new("-")))?;
    }
    Ok(terminal::track_input(
        Box::new(file),
        meta.is_file().then_some(meta.len()),
    ))
}

fn check_input(
    source: OpenInput,
    home: &Path,
    active_id: Option<&str>,
    out: Option<&Path>,
    archive: bool,
) -> Result<app::CheckedExport> {
    let owner = source.recovery.then(terminal::recover_owner).transpose()?;
    let profile = if let Some(owner) = &owner {
        let id = owner.fingerprint();
        ensure!(
            active_id.is_none_or(|selected| selected == id),
            "recovery words differ from --identity"
        );
        Profile::find_for_recovery(home, &id)?
    } else {
        Some(Profile::select(home, active_id)?)
    };
    let reader = if let Some(owner) = owner {
        ReaderIdentity::recovery(owner, profile.as_ref())?.with_recovery_home(Some(home))
    } else {
        let daily = profile.as_ref().context("no active identity")?;
        ReaderIdentity::daily(daily, &terminal::unlock(daily)?)?
    }
    .with_staging_limit(source.staging.max_staging_bytes);
    let input = || file_input(&source.input, out, app::FileOperation::Decrypt);
    if archive {
        let profile = profile.as_ref().context("run identity recover first")?;
        report_company_access(profile)?;
        let device = terminal::unlock(profile)?;
        terminal::stage("Checking the encrypted archive and its signature…");
        reader.check_archive(input()?, &device)
    } else {
        terminal::stage("Checking the encrypted file and its signature…");
        reader.check_file(input()?).inspect_err(|error| {
            if !source.recovery
                && matches!(error.downcast_ref(), Some(app::FileError::WrongKey))
            {
                eprintln!(
                    "This device could not open the archive. If you replaced your device, try `mooseoft decrypt INPUT --recovery --review` for one-time access. Add `--archive` to save an encrypted copy for daily use."
                );
            }
        })
    }
}

fn check_output_path(path: &Path) -> Result<()> {
    let name = path.file_name().context("choose a new output path")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Check the entry publication will use. A trailing slash on the original path
    // would follow a dangling link and make its name appear available.
    match parent.join(name).symlink_metadata() {
        Ok(_) => anyhow::bail!("destination already exists"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    ensure!(
        parent
            .metadata()
            .context("choose a path inside an existing folder")?
            .is_dir(),
        "choose a path inside an existing folder"
    );
    Ok(())
}

fn destination<'a>(path: &'a Path, stdout: &'a mut dyn Write) -> Destination<'a> {
    if path == Path::new("-") {
        Destination::Stream(stdout)
    } else {
        Destination::File(path)
    }
}

fn card_details(card: &app::Card) -> String {
    format!(
        "{}\nFingerprint  {}\nGeneration   {}\nDevice code  {}",
        card.state().name,
        card.fingerprint(),
        card.state().generation,
        card.head()
    )
}

fn show(card: &app::Card) -> io::Result<()> {
    writeln!(io::stdout(), "{}", card_details(card))
}

fn save_checked(
    mut checked: app::CheckedExport,
    path: &Path,
    directory: bool,
    review: bool,
) -> Result<()> {
    if let Some(tree) = checked.collection() {
        eprintln!(
            "{} · {} files · {} bytes",
            checked.report().name,
            tree.file_count(),
            tree.byte_length()
        );
    }
    retry_review(|| {
        let mut stdout = io::stdout().lock();
        let out = if directory {
            Destination::Directory(path)
        } else {
            destination(path, &mut stdout)
        };
        checked.save(out, |r| terminal::review(r, review))
    })
}

fn retry_review(mut save: impl FnMut() -> Result<()>) -> Result<()> {
    loop {
        let result = save();
        if let Err(error) = &result
            && matches!(error.downcast_ref(), Some(app::FileError::ReviewChanged))
        {
            eprintln!("{error}");
            continue;
        }
        return result;
    }
}

fn identity(action: Identity, home: &Path, active_id: Option<&str>) -> Result<()> {
    let mut stdout = io::stdout();
    match action {
        Identity::List => {
            let inventory = Profile::discover(home)?;
            if inventory.available.is_empty() && inventory.unavailable.is_empty() {
                terminal::stage(
                    "No identities yet. Create one with `mooseoft identity create --name NAME`, or restore one with `mooseoft identity recover --name NAME`.",
                );
            }
            let only_unavailable =
                inventory.available.is_empty() && !inventory.unavailable.is_empty();
            for p in inventory.available {
                writeln!(stdout, "{}  {}", p.card.fingerprint(), p.card.state().name)?;
            }
            for issue in inventory.unavailable {
                eprintln!("{}: {:#}", issue.path.display(), issue.error);
            }
            ensure!(!only_unavailable, "no usable identities in this folder");
        }
        Identity::Show => {
            let profile = Profile::select(home, active_id)?;
            show(&profile.card)?;
            writeln!(
                stdout,
                "Device storage  {}",
                if profile.is_vault() {
                    "Passphrase vault"
                } else {
                    "System secure store"
                }
            )?;
            if profile
                .contacts()?
                .by_root(profile.card.fingerprint())
                .is_some_and(|c| c.retired())
            {
                writeln!(
                    stdout,
                    "Archive-only identity · recovery words were reported exposed"
                )?;
            }
            writeln!(
                stdout,
                "Profile file  {}",
                std::path::absolute(profile.path())?.display()
            )?;
        }
        Identity::Create(args) => {
            ensure!(active_id.is_none(), "select an identity after creating it");
            let owner = terminal::create_owner()?;
            show(
                &Profile::create(home, &args.name, &owner, terminal::new_vault(args.vault)?)?.card,
            )?;
        }
        Identity::Exposed { name, vault } => {
            let old = Profile::select(home, active_id)?;
            let name = name.as_deref().unwrap_or(&old.card.state().name);
            app::check_name(name)?;
            let steps = old.replacement_setup_guidance();
            terminal::confirm_target(
                io::stdout(),
                &card_details(&old.card),
                if steps.is_some() {
                    "Retire this fingerprint for new sharing before setting up a replacement company policy? Type yes: "
                } else {
                    "Retire this fingerprint for new sharing and create fresh recovery words? Type yes: "
                },
            )?;
            old.retire_exposed_identity()?;
            eprintln!(
                "Old identity retired locally. Ask contacts to retire its fingerprint. Old copies can still be opened with the exposed words."
            );
            if let Some(steps) = steps {
                eprintln!("{steps}");
                return Ok(());
            }
            let owner = terminal::create_owner()?;
            let fresh = old.create_after_exposure(name, &owner, terminal::new_vault(vault)?)?;
            show(&fresh.card)?;
            if fresh.company_policy().is_some() && !fresh.is_managed() {
                eprintln!(
                    "Company policy carried forward. Import and verify the recovery contact for this new identity."
                );
            }
            eprintln!(
                "Export the new contact card and confirm its device code independently with each contact. Protect fresh copies of archives you still control."
            );
        }
        Identity::Recover {
            replaces,
            enroll,
            staging,
            file,
            out,
            review,
        } => {
            if let Some(path) = &out {
                ensure!(path != Path::new("-"), "choose a new archive file path");
                check_output_path(path)?;
            }
            let owner = terminal::read_paper()?;
            let fingerprint = owner.fingerprint();
            if let Some(id) = active_id {
                ensure!(
                    fingerprint == id,
                    "recovered fingerprint differs from --identity"
                );
            }
            Profile::ensure_new(home, &fingerprint)?;
            terminal::confirm_target(
                io::stderr(),
                &format!("Recovered fingerprint  {}", terminal::grouped(&fingerprint)),
                "Compare with your paper fingerprint. Type yes to enroll a replacement: ",
            )?;
            let pass = terminal::new_vault(enroll.vault)?;
            let profile = Profile::create_replacement(
                home,
                &enroll.name,
                &owner,
                pass.clone(),
                replaces.as_deref(),
            )?;
            show(&profile.card)?;
            eprintln!(
                "Send contacts your replacement card. Have them retire the lost device and confirm this new device code independently."
            );
            if let (Some(path), Some(out)) = (file, out) {
                let recover_archive = || {
                    report_company_access(&profile)?;
                    let device = profile.unlock(pass)?;
                    let reader = ReaderIdentity::recovery(owner, Some(&profile))?
                        .with_staging_limit(staging.max_staging_bytes);
                    let input = file_input(&path, Some(&out), app::FileOperation::Decrypt)?;
                    let checked = reader.check_archive(input, &device)?;
                    save_checked(checked, &out, false, review)
                };
                recover_archive().context(
                    "Identity restored. Keep the same profile and --home setting. Retry only the archive with `mooseoft decrypt INPUT --recovery --archive --review --out NEW_FILE`",
                )?;
                terminal::saved("Encrypted archive", &out);
            }
        }
    }
    Ok(())
}

fn contacts(action: Contact, profile: &Profile) -> Result<()> {
    let mut stdout = io::stdout();
    match action {
        Contact::Export { out } => {
            let bytes = profile.introduction(&terminal::unlock(profile)?)?;
            app::publish(&out, |w| Ok(w.write_all(&bytes)?))?;
        }
        Contact::Import { file, alias } => {
            let card =
                profile.import(&app::read_signed_record(input(&file)?)?, alias.as_deref())?;
            show(&card)?;
            let book = profile.contacts()?;
            let imported = book
                .by_root(card.fingerprint())
                .context("imported contact missing")?;
            if imported.retired() {
                eprintln!("This fingerprint was retired. Import a card from the new identity.");
            } else if imported.device_retired(card.head()) {
                eprintln!("This card belongs to a retired device.");
            } else if imported.conflicted() {
                eprintln!(
                    "Sending paused. Ask the owner for the current device code over an independent channel."
                );
            } else if !imported.pinned() {
                eprintln!(
                    "Unverified contact. Compare the current device code with the owner before use."
                );
            }
        }
        Contact::List { query, ready } => {
            let book = profile.contacts()?;
            if !profile.is_managed() && book.entries().next().is_none() {
                terminal::stage(
                    "No contacts yet. Import a contact card with `mooseoft contact import FILE`.",
                );
            }
            let query = query.as_deref().unwrap_or("").trim().to_lowercase();
            let prefix: String = query.split_ascii_whitespace().collect();
            let now = app::now()?;
            let managed = app::provision::status(Some(profile));
            if let (Some(name), Some(id)) = (&managed.custodian, &managed.recipient)
                && (!ready || managed.ready)
                && (id.starts_with(&prefix) || name.to_lowercase().contains(&query))
            {
                writeln!(
                    stdout,
                    "{name}  {id}  locked company recovery · {}",
                    managed.summary()
                )?;
            }
            for (id, c) in book.entries().filter(|(id, c)| {
                managed.recipient.as_ref() != Some(*id)
                    && (id.starts_with(&prefix) || c.alias.to_lowercase().contains(&query))
            }) {
                let issue = c.sending_issue_at(now);
                if ready && issue.is_some() {
                    continue;
                }
                let status = match issue {
                    None => "confirmed",
                    Some(app::ContactIssue::Retired) => "retired identity",
                    Some(app::ContactIssue::Conflict) => "sending paused",
                    Some(app::ContactIssue::Unverified) => "unverified",
                    Some(app::ContactIssue::ConfirmationExpired) => "confirm the device again",
                    Some(app::ContactIssue::UpdateCard(_)) => "update contact card",
                };
                writeln!(stdout, "{}  {}  {}", c.alias, id, status)?;
                if let Some(at) = c.last_confirmation() {
                    let days = now.saturating_sub(at) / 86_400;
                    writeln!(stdout, "  independently confirmed {days} days ago")?;
                }
                for card in c.branches()? {
                    writeln!(
                        stdout,
                        "  generation {}  device code {}{}",
                        card.state().generation,
                        card.head(),
                        if c.device_retired(card.head()) {
                            " (retired)"
                        } else {
                            ""
                        }
                    )?;
                }
            }
        }
        Contact::Verify {
            contact,
            device_code,
            fingerprint,
            generation,
        } => {
            profile.check_contact_edit(&contact)?;
            let code = match device_code {
                Some(code) => code,
                None => terminal::device_code()?,
            };
            profile.confirm_checkpoint(
                &contact,
                &code,
                fingerprint.as_deref(),
                generation.as_deref(),
            )?;
            writeln!(stdout, "Current device confirmed for 30 days.")?;
        }
        Contact::Retire {
            contact,
            exposed_words,
        } => {
            profile.check_contact_edit(&contact)?;
            let book = profile.contacts()?;
            let (id, person) = book.resolve(&contact)?;
            let head = person.selected_head().context("missing device")?;
            let details = format!("{} · fingerprint {id} · device {head}", person.alias);
            terminal::confirm_target(
                io::stderr(),
                &details,
                if exposed_words {
                    "Permanently retire this entire fingerprint? Type yes: "
                } else {
                    "Permanently retire this lost device? Type yes: "
                },
            )?;
            let scope = if exposed_words {
                app::Retirement::ExposedIdentity
            } else {
                app::Retirement::LostDevice
            };
            profile.retire_checked(id, head, scope)?;
            writeln!(
                stdout,
                "Sending to the reported credentials is blocked on this installation."
            )?;
        }
    }
    Ok(())
}

fn policy_details(p: &app::CompanyPolicy) -> String {
    format!(
        "Company recovery  {}\nRecipient  {}\nAuthority  {}\nRevision  {}",
        p.name, p.recipient, p.issuer, p.revision
    )
}

fn policy_authority(explicit: Option<&str>, profile: &Profile) -> Result<String> {
    explicit
        .or_else(|| profile.company_policy().map(|p| p.issuer.as_str()))
        .map(str::to_owned)
        .context(
            "supply --authority with the independently obtained fingerprint for the first policy",
        )
}

fn show_policy(profile: &Profile) -> Result<()> {
    let mut stdout = io::stdout();
    if profile.is_managed() {
        return provision::show(Some(profile), false);
    }
    if let Some(p) = profile.company_policy() {
        writeln!(stdout, "{}", policy_details(p))?;
        match profile.company_recovery_device()? {
            app::CompanyRecoveryDevice::ThisProfile => {
                writeln!(
                    stdout,
                    "Recovery device code (this profile)  {}",
                    profile.card.head()
                )?;
            }
            app::CompanyRecoveryDevice::VerifiedContact { code, renew_before } => {
                writeln!(stdout, "Locally verified recovery device code  {code}")?;
                writeln!(
                    stdout,
                    "Renew card and device confirmation before {renew_before}"
                )?;
            }
            app::CompanyRecoveryDevice::NeedsConfirmation => {
                writeln!(stdout, "Recovery contact needs attention. Sending paused.")?;
                writeln!(
                    stdout,
                    "Ask the custodian for the current device code over an independent channel."
                )?;
                writeln!(
                    stdout,
                    "Run this command with the same --home and --identity options."
                )?;
                writeln!(stdout, "  mooseoft contact verify -- {}", p.recipient)?;
            }
            app::CompanyRecoveryDevice::Unavailable(error) => {
                writeln!(
                    stdout,
                    "Recovery contact needs attention · {}",
                    error.root_cause()
                )?;
            }
        }
    } else {
        writeln!(
            stdout,
            "Personal profile. No company recovery policy installed."
        )?;
    }
    Ok(())
}

fn report_company_access(profile: &Profile) -> Result<()> {
    profile.check_managed_encryption()?;
    if let Some(p) = profile.company_policy() {
        eprintln!(
            "Required company recovery recipient  {} · {}",
            p.name, p.recipient
        );
    }
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    // Commands that only use external keys do not need to open or migrate profiles.
    let home = || cli.home.clone().map_or_else(app::default_home, Ok);
    let active_id = cli
        .identity
        .as_deref()
        .map(app::parse_fingerprint)
        .transpose()?;
    let active = || Profile::select(&home()?, active_id.as_deref());
    let stdout = io::stdout();
    if matches!(
        cli.command,
        Command::Identity(Identity::Create(_) | Identity::Recover { .. })
    ) {
        let managed = app::provision::status(None);
        if managed.managed {
            eprintln!("{}", managed.summary());
        }
    }
    match cli.command {
        Command::Provision(action) => provision::run(action, active, active_id.is_some())?,
        Command::About => {
            stdout
                .lock()
                .write_all(app::about::report("CLI", env!("CARGO_PKG_VERSION")).as_bytes())?;
        }
        Command::Identity(action) => identity(action, &home()?, active_id.as_deref())?,
        Command::Contact(action) => contacts(action, &active()?)?,
        Command::Policy(action) => match action {
            Policy::Issue {
                recipient,
                revision,
                out,
            } => {
                let profile = active()?;
                let bytes = profile.issue_company_policy(
                    &terminal::recover_owner()?,
                    recipient.as_deref(),
                    revision,
                )?;
                app::publish(&out, |file| Ok(file.write_all(&bytes)?))?;
                eprintln!(
                    "Signed policy saved. Confirm the authority fingerprint independently: {}",
                    profile.card.fingerprint()
                );
            }
            Policy::Inspect(source) => {
                let authority = match source.authority {
                    Some(id) => id,
                    None => policy_authority(None, &active().context(
                        "supply --authority to inspect a policy without selecting an enrolled profile",
                    )?)?,
                };
                let bytes = app::read_signed_record(input(&source.file)?)?;
                let policy = app::CompanyPolicy::verify_authority(&bytes, &authority)?;
                writeln!(
                    stdout.lock(),
                    "Verified policy\n{}",
                    policy_details(&policy)
                )?;
            }
            Policy::Install { source, review } => {
                let mut profile = active()?;
                profile.check_policy_install()?;
                let authority = policy_authority(source.authority.as_deref(), &profile)?;
                let bytes = app::read_signed_record(input(&source.file)?)?;
                if review {
                    let policy = app::CompanyPolicy::verify_authority(&bytes, &authority)?;
                    terminal::confirm_target(
                        io::stderr(),
                        &format!(
                            "Install for {} ({})\n{}",
                            profile.card.state().name,
                            profile.card.fingerprint(),
                            policy_details(&policy)
                        ),
                        "Install this recovery policy? Type yes to proceed: ",
                    )?;
                }
                profile.install_company_policy(&bytes, &authority)?;
                show_policy(&profile)?;
            }
            Policy::Show => {
                if active_id.is_none() && app::provision::status(None).managed && cli.home.is_none()
                {
                    provision::show(None, false)?;
                } else {
                    show_policy(&active()?)?;
                }
            }
        },
        Command::Encrypt(args) => encrypt::run(args, &active()?)?,
        Command::Inspect(source) => {
            let checked = check_input(source, &home()?, active_id.as_deref(), None, false)?;
            terminal::inspect(stdout.lock(), &checked)?;
            checked.report().require_verified()?;
        }
        Command::Decrypt {
            source,
            out,
            out_dir,
            review,
            archive,
            protect_for,
            replacement_authority,
        } => {
            let encrypted = archive || protect_for.is_some();
            let explicit_dir = out_dir.is_some();
            let requested = out.or(out_dir);
            if requested.as_deref() == Some(Path::new("-")) {
                ensure!(!explicit_dir, "choose a new output folder");
                ensure!(!encrypted, "choose a new archive file path");
            } else if let Some(path) = &requested {
                check_output_path(path)?;
            }
            let folder = home()?;
            let target = protect_for
                .as_deref()
                .map(|id| Profile::load(&folder, id))
                .transpose()?;
            // A pipe may be the user's only copy. Open the required terminal before reading it.
            let prompt = requested
                .is_none()
                .then(rpassword::PathPrompt::open)
                .transpose()
                .context(
                    "choosing an output requires a controlling terminal; supply --out or --out-dir",
                )?;
            let mut checked = check_input(
                source,
                &folder,
                active_id.as_deref(),
                requested.as_deref(),
                archive,
            )?;
            let directory =
                explicit_dir || (prompt.is_some() && !encrypted && checked.collection().is_some());
            let kind = if encrypted {
                "Encrypted archive"
            } else if directory {
                "Decrypted folder"
            } else {
                "Decrypted file"
            };
            let dest = match prompt {
                Some(prompt) => {
                    terminal::choose_output(prompt, &checked, &kind.to_ascii_lowercase())?
                }
                None => requested.context("choose --out or --out-dir")?,
            };
            if let Some(fresh) = target {
                eprintln!(
                    "Signing identity for the new archive  {} ({})",
                    fresh.card.state().name,
                    fresh.card.fingerprint()
                );
                report_company_access(&fresh)?;
                let device = terminal::unlock(&fresh)?;
                retry_review(|| {
                    checked.protect_for(
                        &fresh,
                        &device,
                        &dest,
                        replacement_authority.as_deref(),
                        |r| terminal::review(r, review),
                    )
                })?;
            } else {
                save_checked(checked, &dest, directory, review)?;
            }
            terminal::saved(kind, &dest);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let result = if std::env::args_os().len() == 1 {
        Cli::command().print_help().map_err(Into::into)
    } else {
        run(Cli::parse())
    };
    finish(result)
}

fn finish(result: Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if let Some(code) = e.downcast_ref::<provision::Attention>() {
                return ExitCode::from(code.0);
            }
            eprintln!("mooseoft: {e:#}");
            if let Some(conflict) = e.downcast_ref::<app::OwnDeviceConflict>() {
                let signer = &conflict.fingerprint;
                eprintln!(
                    "Keep the same --home option. Check the signing identity on your trusted device.\n  \
                     mooseoft --identity {signer} identity show\n  \
                     mooseoft --identity {signer} contact list {signer}\n\
                     If you can explain the conflict, enter the current device code when prompted.\n  \
                     mooseoft --identity {signer} contact verify {signer}"
                );
            }
            if let Some(contact) = e.downcast_ref::<app::DeviceConfirmationRequired>()
                && app::check_name(&contact.verification_target).is_ok()
            {
                eprintln!(
                    "Ask the owner for their current device code over an independent channel. Keep the same --home and --identity options when running `mooseoft contact verify -- \"{}\"`.",
                    contact.verification_target
                );
            }
            ExitCode::from(match e.downcast_ref::<app::FileError>() {
                Some(app::FileError::WrongKey | app::FileError::WrongGuestKey) => 3,
                Some(app::FileError::WrongAudience) => 4,
                Some(app::FileError::ReviewRequired | app::FileError::ReviewChanged) => 5,
                None => 1,
            })
        }
    }
}

#[test]
fn locked_recovery_actions_explain_the_restriction_before_prompting() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let _scope = app::test_support::managed_machine(dir.path());
    let (kit, pins, device) = app::test_support::managed_vector();
    app::provision::install(&kit, pins, &device, 1, 1)?;
    let home = dir.path().join("employee");
    Profile::create(
        &home,
        "Employee",
        &app::Recovery::derive(&app::new_phrase()?)?,
        Some("synthetic".into()),
    )?;
    let employee = |args: &[&str]| -> Result<()> {
        let cli = Cli::try_parse_from(
            ["mooseoft", "--home", home.to_str().unwrap()]
                .into_iter()
                .chain(args.iter().copied()),
        )?;
        run(cli)
    };
    let status = app::provision::status(None);
    for who in [status.recipient.unwrap(), status.custodian.unwrap()] {
        employee(&["contact", "list", "--ready", &who])?;
        for action in ["retire", "verify"] {
            let message = employee(&["contact", action, &who])
                .unwrap_err()
                .to_string();
            assert!(
                message.contains("read only") && message.contains("IT"),
                "{message}"
            );
        }
    }
    let message = employee(&["policy", "install", "unused.policy", "--review"])
        .unwrap_err()
        .to_string();
    assert!(message.contains("Only IT"), "{message}");
    Ok(())
}

#[test]
fn provision_machine_without_employee_or_vault() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let _scope = app::test_support::managed_machine(dir.path());
    let (kit, pins, device) = app::test_support::managed_vector();
    let kit = kit.to_str().unwrap();
    let cli = |args: &[&str]| {
        run(Cli::try_parse_from(
            std::iter::once("mooseoft").chain(args.iter().copied()),
        )?)
    };
    cli(&[
        "provision",
        "install",
        kit,
        "--organization",
        &pins.organization,
        "--authority",
        &pins.authority,
        "--signer",
        &pins.signer,
        "--device",
        &device,
        "--revision",
        "1",
        "--sequence",
        "1",
    ])?;
    cli(&["provision", "status", "--json"])?;
    cli(&["provision", "update", kit])?;
    cli(&["policy", "show"])?;
    assert!(app::provision::status(None).managed);
    cli(&["provision", "revoke"])?;
    assert!(cli(&["provision", "status", "--json"]).is_err());
    cli(&["provision", "remove"])?;
    assert!(!app::provision::status(None).managed);
    Ok(())
}
