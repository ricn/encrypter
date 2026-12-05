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

fn destination<'a>(path: &'a Path, stdout: &'a mut dyn Write) -> Destination<'a> {
    if path == Path::new("-") {
        Destination::Stream(stdout)
    } else {
        Destination::File(path)
    }
}

fn show(card: &app::Card) {
    println!(
        "{}\nFingerprint  {}\nGeneration   {}\nHead         {}",
        card.state().name,
        card.fingerprint(),
        card.state().generation,
        card.head()
    );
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
            println!(
                "Reading key  {}\nRecovery key {}",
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
        Identity::Recover {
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
            let owner = terminal::recover_owner()?;
            if let Some(id) = active_id {
                ensure!(
                    owner.fingerprint() == id,
                    "recovered fingerprint differs from --identity"
                );
            }
            terminal::confirm(
                "Compare with your paper fingerprint. Type yes to enroll a replacement: ",
            )?;
            let pass = terminal::new_vault(enroll.vault)?;
            let profile = Profile::create(home, &enroll.name, &owner, pass.clone())?;
            show(&profile.card);
            if let (Some(path), Some(out)) = (file, out) {
                let device = profile.unlock(pass)?;
                let reader = ReaderIdentity::recovery(owner, Some(&profile))?
                    .with_staging_limit(staging.max_staging_bytes);
                reader.check_archive(input(&path)?, &device)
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
            if imported.conflicted() {
                eprintln!(
                    "Conflicting membership. Compare the owner's generation and head before sending."
                );
            } else if !imported.pinned() {
                eprintln!("Unverified contact. Compare the owner's fingerprint before use.");
            }
        }
        Contact::List => {
            for (id, c) in profile.contacts()?.entries() {
                let status = if c.conflicted() {
                    "conflicted"
                } else if c.pinned() {
                    "pinned"
                } else {
                    "unverified"
                };
                println!("{}  {}  {}", c.alias, id, status);
                for card in c.branches()? {
                    println!(
                        "  generation {}  head {}",
                        card.state().generation,
                        card.head()
                    );
                }
            }
        }
        Contact::Verify {
            contact,
            fingerprint,
            generation,
            head,
        } => {
            let id = match fingerprint {
                Some(s) => app::parse_fingerprint(&s)?,
                None => terminal::fingerprint()?,
            };
            profile.verify_contact(&contact, &id, generation.as_deref().zip(head.as_deref()))?;
            println!("Verified contact  {id}");
        }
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
    match cli.command {
        Command::About => {
            stdout
                .lock()
                .write_all(app::about::report("CLI", env!("CARGO_PKG_VERSION")).as_bytes())?;
        }
        Command::Identity(action) => identity(action, &home()?, active_id.as_deref())?,
        Command::Contact(action) => contacts(action, &active()?)?,
        Command::Encrypt {
            inputs,
            out,
            to,
            no_sender_copy,
            name,
        } => {
            let profile = active()?;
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
                    input(path)?,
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
                if collection.staging_bytes() > app::DEFAULT_MAX_STAGING_BYTES {
                    eprintln!(
                        "Opening this collection requires --max-staging-bytes {} or higher.",
                        collection.staging_bytes()
                    );
                }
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
            let directory = out_dir.is_some();
            let dest = out.or(out_dir).context("choose --out or --out-dir")?;
            ensure!(
                !directory || dest != Path::new("-"),
                "choose a new output folder"
            );
            let checked = if archive {
                ensure!(dest != Path::new("-"), "choose a new archive file path");
                let p = profile.as_ref().context("run identity recover first")?;
                reader.check_archive(input(&path)?, &terminal::unlock(p)?)?
            } else {
                reader.check_file(input(&path)?)?
            };
            save_checked(checked, &dest, directory, review)?;
        }
        Command::Raw(Raw::Encrypt { files, recipient }) => {
            app::raw_encrypt(
                input(&files.input)?,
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
                input(&files.input)?,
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
