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
    path::{Path, PathBuf},
    process::ExitCode,
};
use zeroize::Zeroizing;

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

fn identity(action: Identity, home: &Path, active_id: Option<&str>) -> Result<()> {
    match action {
        Identity::List => {
            for p in Profile::list(home)? {
                println!("{}  {}", p.card.fingerprint(), p.card.state().name);
            }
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
                ReaderIdentity::recovery(owner, Some(&profile))?
                    .with_staging_limit(staging.max_staging_bytes)
                    .recover_archive(input(&path)?, &out, &device, |r| terminal::review(r, review))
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
        Command::Identity(action) => identity(action, &home()?, active_id.as_deref())?,
        Command::Contact(action) => contacts(action, &active()?)?,
        Command::Encrypt {
            files,
            to,
            no_sender_copy,
            name,
        } => {
            let profile = active()?;
            let name = name
                .as_deref()
                .or_else(|| {
                    files
                        .input
                        .file_name()
                        .and_then(|s| s.to_str())
                        .filter(|s| *s != "-")
                })
                .unwrap_or("document");
            profile.encrypt(
                &terminal::unlock(&profile)?,
                input(&files.input)?,
                destination(&files.out, &mut stdout.lock()),
                name,
                &to,
                !no_sender_copy,
            )?;
            if !to.is_empty() && !no_sender_copy {
                eprintln!(
                    "Your identity can also open this file through its retained sender copy."
                );
            }
        }
        Command::Decrypt {
            files,
            staging,
            recovery,
            review,
            archive,
        } => {
            let owner = recovery.then(terminal::recover_owner).transpose()?;
            let profile = if let Some(owner) = &owner {
                let id = owner.fingerprint();
                ensure!(
                    active_id.as_ref().is_none_or(|selected| *selected == id),
                    "recovery words differ from --identity"
                );
                Profile::find(&home()?, &id)?
            } else {
                Some(active()?)
            };
            let reader = if let Some(owner) = owner {
                ReaderIdentity::recovery(owner, profile.as_ref())?
            } else {
                let daily = profile.as_ref().context("no active identity")?;
                ReaderIdentity::daily(daily, &terminal::unlock(daily)?)?
            }
            .with_staging_limit(staging.max_staging_bytes);
            if archive {
                ensure!(
                    files.out != Path::new("-"),
                    "choose a new archive file path"
                );
                let p = profile.as_ref().context("run identity recover first")?;
                reader.recover_archive(
                    input(&files.input)?,
                    &files.out,
                    &terminal::unlock(p)?,
                    |r| terminal::review(r, review),
                )?;
            } else {
                reader.decrypt(
                    input(&files.input)?,
                    destination(&files.out, &mut stdout.lock()),
                    |r| terminal::review(r, review),
                )?;
            }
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
                external_key(path)?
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

fn external_key(path: PathBuf) -> Result<Box<dyn app::AgeIdentity>> {
    let bytes = Zeroizing::new(app::bounded_read(File::open(path)?, 8192)?);
    let mut lines = std::str::from_utf8(&bytes)?
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    let encoded = lines.next().context("missing age identity")?;
    let key: Box<dyn app::AgeIdentity> = if encoded.starts_with("AGE-SECRET-KEY-PQ-1") {
        Box::new(
            encoded
                .parse::<app::hybrid::Identity>()
                .map_err(anyhow::Error::msg)?,
        )
    } else {
        Box::new(
            encoded
                .parse::<app::x25519::Identity>()
                .map_err(anyhow::Error::msg)?,
        )
    };
    ensure!(
        lines.next().is_none(),
        "expected a single native age identity"
    );
    Ok(key)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mooseoft: {e:#}");
            ExitCode::from(match e.downcast_ref::<app::FileError>() {
                Some(app::FileError::WrongKey) => 3,
                Some(app::FileError::WrongAudience) => 4,
                Some(app::FileError::ReviewRequired) => 5,
                None => 1,
            })
        }
    }
}
