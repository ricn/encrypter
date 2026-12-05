mod args;
mod terminal;

use anyhow::{Context, Result, ensure};
use app::{Destination, Profile, ReaderIdentity};
use args::*;
use clap::Parser;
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
fn file_input(path: &Path, out: &Path, operation: app::FileOperation) -> Result<Box<dyn Read>> {
    if path == Path::new("-") {
        return input(path);
    }
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let meta = file.metadata()?;
    if meta.is_file() {
        operation.check_space(meta.len(), (out != Path::new("-")).then_some(out))?;
    }
    Ok(Box::new(file))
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

fn show(card: &app::Card) {
    println!("{}", card_details(card));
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
    loop {
        let mut stdout = io::stdout().lock();
        let out = if directory {
            Destination::Directory(path)
        } else {
            destination(path, &mut stdout)
        };
        let result = checked.save(out, |r| terminal::review(r, review));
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
    match action {
        Identity::List => {
            let inventory = Profile::discover(home)?;
            let only_unavailable =
                inventory.available.is_empty() && !inventory.unavailable.is_empty();
            for p in inventory.available {
                println!("{}  {}", p.card.fingerprint(), p.card.state().name);
            }
            for issue in inventory.unavailable {
                eprintln!("{}: {:#}", issue.path.display(), issue.error);
            }
            ensure!(!only_unavailable, "no usable identities in this folder");
        }
        Identity::Show => {
            let profile = Profile::select(home, active_id)?;
            show(&profile.card);
            if profile
                .contacts()?
                .by_root(profile.card.fingerprint())
                .is_some_and(|c| c.retired())
            {
                println!("Archive-only identity · recovery words were reported exposed");
            }
            if profile.card.needs_encryption_upgrade() {
                println!(
                    "Upgrade signed encryption with your existing 24 words using identity recover."
                );
            }
            println!(
                "Plain age reading address  {}\nPlain age recovery address {}",
                profile.card.state().reading,
                profile.card.state().recovery
            );
            println!(
                "Profile file  {}",
                std::path::absolute(profile.path())?.display()
            );
        }
        Identity::Create(args) => {
            ensure!(active_id.is_none(), "select an identity after creating it");
            let owner = terminal::create_owner()?;
            show(
                &Profile::create(home, &args.name, &owner, terminal::new_vault(args.vault)?)?.card,
            );
        }
        Identity::Exposed { vault } => {
            let old = Profile::select(home, active_id)?;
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
            let fresh = old.create_after_exposure(
                &old.card.state().name,
                &owner,
                terminal::new_vault(vault)?,
            )?;
            show(&fresh.card);
            if fresh.company_policy().is_some() {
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
            ensure!(
                out.as_deref() != Some(Path::new("-")),
                "choose a new archive file path"
            );
            let owner = terminal::read_paper()?;
            let fingerprint = owner.fingerprint();
            if let Some(id) = active_id {
                ensure!(
                    fingerprint == id,
                    "recovered fingerprint differs from --identity"
                );
            }
            let existing = Profile::find(home, &fingerprint)?;
            let recovered = format!("Recovered fingerprint  {}", terminal::grouped(&fingerprint));
            let pass = if let Some(old) = &existing {
                ensure!(
                    old.card.needs_encryption_upgrade(),
                    "this identity already exists in this home"
                );
                ensure!(
                    replaces.is_none(),
                    "For a lost device, recover in a new profile folder."
                );
                terminal::confirm_target(
                    io::stderr(),
                    &format!(
                        "{recovered}\nInstalled profile  {}\nCurrent device code  {}",
                        old.card.state().name,
                        terminal::grouped(old.card.head())
                    ),
                    "This in-place upgrade keeps this device’s plain age address. To replace a lost device, recover in a new folder with --home. Compare with your paper fingerprint. Type yes to upgrade this installation: ",
                )?;
                if old.is_vault() {
                    terminal::vault_passphrase(old)?
                } else {
                    terminal::new_vault(enroll.vault)?
                }
            } else {
                terminal::confirm_target(
                    io::stderr(),
                    &recovered,
                    "Compare with your paper fingerprint. Type yes to enroll a replacement: ",
                )?;
                terminal::new_vault(enroll.vault)?
            };
            let profile = match &existing {
                Some(old) => old.upgrade_encryption(&enroll.name, &owner, pass.clone())?,
                None => Profile::create_replacement(
                    home,
                    &enroll.name,
                    &owner,
                    pass.clone(),
                    replaces.as_deref(),
                )?,
            };
            show(&profile.card);
            if existing.is_some() {
                eprintln!(
                    "Signed encryption upgraded. Share the updated contact card and confirm its new device code with each contact."
                );
            } else {
                eprintln!(
                    "Send contacts your replacement card. Have them retire the lost device and confirm this new device code independently."
                );
            }
            if let (Some(path), Some(out)) = (file, out) {
                let device = profile.unlock(pass)?;
                report_company_access(&profile);
                let reader = ReaderIdentity::recovery(owner, Some(&profile))?
                    .with_staging_limit(staging.max_staging_bytes);
                reader.check_archive(file_input(&path, &out, app::FileOperation::Decrypt)?, &device)
                    .and_then(|checked| save_checked(checked, &out, false, review))
                    .context("identity restored; retry archive recovery with decrypt --recovery --archive")?;
            }
        }
    }
    Ok(())
}

fn contacts(action: Contact, profile: &Profile) -> Result<()> {
    match action {
        Contact::Export { out } => {
            let bytes = profile.introduction(&terminal::unlock(profile)?)?;
            app::publish(&out, |w| Ok(w.write_all(&bytes)?))?;
        }
        Contact::Import { file, alias } => {
            let card =
                profile.import(&app::bounded_read(input(&file)?, 65536)?, alias.as_deref())?;
            show(&card);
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
        Contact::List => {
            for (id, c) in profile.contacts()?.entries() {
                let status = if c.retired() {
                    "retired identity"
                } else if c.conflicted() {
                    "sending paused"
                } else if !c.pinned() {
                    "unverified"
                } else if !c.device_confirmed(app::now()?) {
                    "confirm the device again"
                } else if c.for_encryption().is_ok() {
                    "confirmed"
                } else {
                    "update contact card"
                };
                println!("{}  {}  {}", c.alias, id, status);
                if let Some(at) = c.last_confirmation() {
                    let days = app::now()?.saturating_sub(at) / 86_400;
                    println!("  independently confirmed {days} days ago");
                }
                for card in c.branches()? {
                    println!(
                        "  generation {}  device code {}{}",
                        card.state().generation,
                        card.head(),
                        if c.device_retired(card.head()) {
                            " (retired)"
                        } else {
                            ""
                        }
                    );
                }
            }
        }
        Contact::Verify {
            contact,
            device_code,
            fingerprint,
            generation,
        } => {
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
            println!("Current device confirmed for 30 days.");
        }
        Contact::Retire {
            contact,
            exposed_words,
        } => {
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
            println!("Sending to the reported credentials is blocked on this installation.");
        }
    }
    Ok(())
}

fn show_policy(profile: &Profile) -> Result<()> {
    if let Some(p) = profile.company_policy() {
        println!(
            "Company recovery  {}\nRecipient  {}\nAuthority  {}\nRevision  {}",
            p.name, p.recipient, p.issuer, p.revision
        );
        if p.recipient != profile.card.fingerprint() {
            if let Some(contact) = profile.contacts()?.by_root(&p.recipient) {
                if let Err(e) = contact.for_encryption() {
                    println!("Recovery contact needs attention · {e}");
                } else {
                    println!(
                        "Renew card and device confirmation before {}",
                        contact.renew_before()?
                    );
                }
            } else {
                println!("Import and verify the company recovery contact before protecting files.");
            }
        }
    } else {
        println!("Personal profile. No company recovery policy installed.");
    }
    Ok(())
}

fn report_company_access(profile: &Profile) {
    if let Some(p) = profile.company_policy() {
        eprintln!(
            "Required company recovery recipient  {} · {}",
            p.name, p.recipient
        );
    }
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
    match cli.command {
        Command::About => {
            stdout
                .lock()
                .write_all(app::about::report("CLI", env!("CARGO_PKG_VERSION")).as_bytes())?;
        }
        Command::Identity(action) => identity(action, &home()?, active_id.as_deref())?,
        Command::Contact(action) => contacts(action, &active()?)?,
        Command::Policy(action) => {
            let mut profile = active()?;
            match action {
                Policy::Issue {
                    recipient,
                    revision,
                    out,
                } => {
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
                Policy::Install { file, authority } => {
                    profile.install_company_policy(
                        &app::bounded_read(File::open(file)?, 65536)?,
                        &authority,
                    )?;
                    show_policy(&profile)?;
                }
                Policy::Show => show_policy(&profile)?,
            }
        }
        Command::Encrypt {
            inputs,
            out,
            to,
            no_sender_copy,
            name,
        } => {
            let profile = active()?;
            report_company_access(&profile);
            let mut stdout = stdout.lock();
            let dest = destination(&out, &mut stdout);
            if let [path] = inputs.as_slice()
                && (path == Path::new("-") || !path.is_dir())
            {
                let name = name
                    .as_deref()
                    .or_else(|| path.file_name()?.to_str().filter(|s| *s != "-"))
                    .unwrap_or("document");
                profile.encrypt(
                    &terminal::unlock(&profile)?,
                    file_input(path, &out, app::FileOperation::Protect)?,
                    dest,
                    name,
                    &to,
                    !no_sender_copy,
                )?;
            } else {
                ensure!(
                    !inputs.iter().any(|p| p == Path::new("-")),
                    "standard input must be the only input"
                );
                let collection = app::Collection::from_paths(&inputs)?;
                eprintln!(
                    "{} files · {} bytes",
                    collection.file_count(),
                    collection.byte_length()
                );
                profile.encrypt_collection(
                    &terminal::unlock(&profile)?,
                    &collection,
                    dest,
                    name.as_deref().unwrap_or(collection.suggested_name()),
                    &to,
                    !no_sender_copy,
                )?;
            }
            if !to.is_empty() && !no_sender_copy {
                eprintln!(
                    "Your identity can also open this file through its retained sender copy."
                );
            }
        }
        Command::Decrypt {
            input: path,
            out,
            out_dir,
            staging,
            recovery,
            review,
            archive,
            protect_for,
            replacement_authority,
        } => {
            let owner = recovery.then(terminal::recover_owner).transpose()?;
            let folder = home()?;
            let profile = if let Some(owner) = &owner {
                let id = owner.fingerprint();
                ensure!(
                    active_id.as_ref().is_none_or(|selected| *selected == id),
                    "recovery words differ from --identity"
                );
                Profile::find(&folder, &id)?
            } else {
                Some(Profile::select(&folder, active_id.as_deref())?)
            };
            let reader = if let Some(owner) = owner {
                ReaderIdentity::recovery(owner, profile.as_ref())?.with_recovery_home(Some(&folder))
            } else {
                let daily = profile.as_ref().context("no active identity")?;
                ReaderIdentity::daily(daily, &terminal::unlock(daily)?)?
            }
            .with_staging_limit(staging.max_staging_bytes);
            if archive && let Some(p) = &profile {
                report_company_access(p);
            }
            let directory = out_dir.is_some();
            let dest = out.or(out_dir).context("choose --out or --out-dir")?;
            ensure!(
                !directory || dest != Path::new("-"),
                "choose a new output folder"
            );
            let checked = if archive {
                ensure!(dest != Path::new("-"), "choose a new archive file path");
                let p = profile.as_ref().context("run identity recover first")?;
                reader.check_archive(
                    file_input(&path, &dest, app::FileOperation::Decrypt)?,
                    &terminal::unlock(p)?,
                )?
            } else {
                reader.check_file(file_input(&path, &dest, app::FileOperation::Decrypt)?)?
            };
            if let Some(id) = protect_for {
                ensure!(dest != Path::new("-"), "choose a new archive file path");
                let fresh = Profile::load(&folder, &app::parse_fingerprint(&id)?)?;
                let mut checked = checked;
                eprintln!(
                    "New personal archive signed by {} ({})",
                    fresh.card.state().name,
                    fresh.card.fingerprint()
                );
                report_company_access(&fresh);
                checked.protect_for(
                    &fresh,
                    &terminal::unlock(&fresh)?,
                    &dest,
                    replacement_authority.as_deref(),
                    |r| terminal::review(r, review),
                )?;
            } else {
                save_checked(checked, &dest, directory, review)?;
            }
        }
        Command::Raw(Raw::Encrypt { files, recipient }) => {
            eprintln!(
                "Plain age encryption uses only the listed age recipients. Company policy applies to signed Mooseoft archives."
            );
            app::raw_encrypt(
                file_input(&files.input, &files.out, app::FileOperation::EncryptAge)?,
                destination(&files.out, &mut stdout.lock()),
                &recipient,
            )?;
        }
        Command::Raw(Raw::Decrypt {
            files,
            staging,
            identity_file,
            recovery,
        }) => {
            let key = if let Some(path) = identity_file {
                app::read_age_identity(&path)?
            } else if recovery {
                let owner = terminal::recover_owner()?;
                ensure!(
                    active_id
                        .as_ref()
                        .is_none_or(|id| id == &owner.fingerprint()),
                    "recovery words differ from --identity"
                );
                Box::new(owner.reading)
            } else {
                Box::new(terminal::unlock(&active()?)?.reading())
            };
            app::raw_decrypt_with_limit(
                file_input(&files.input, &files.out, app::FileOperation::Decrypt)?,
                destination(&files.out, &mut stdout.lock()),
                key.as_ref(),
                staging.max_staging_bytes,
            )?;
            eprintln!("Raw age decryption complete. Sender unverified.");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mooseoft: {e:#}");
            ExitCode::from(match e.downcast_ref::<app::FileError>() {
                Some(app::FileError::WrongKey) => 3,
                Some(app::FileError::WrongAudience) => 4,
                Some(app::FileError::ReviewRequired | app::FileError::ReviewChanged) => 5,
                None => 1,
            })
        }
    }
}
