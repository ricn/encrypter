use crate::{args::Encrypt, destination, file_input, report_company_access, terminal};
use anyhow::{Context, Result, ensure};
use mooseoft_app::{self as app, Collection, EncryptionRecipient, Profile};
use std::{
    io::{self, Write},
    path::Path,
};

pub fn run(args: Encrypt, profile: &Profile) -> Result<()> {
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
        let mut report = io::stdout().lock();
        writeln!(report, "Signed name  {name}\nInput  {size}")?;
        for path in &args.inputs {
            writeln!(report, "  {path:?}")?;
        }
        return write_audience(&mut report, profile, &audience);
    }

    let out = args.out.as_deref().context("choose --out or --preview")?;
    report_company_access(profile);
    let mut stdout = io::stdout().lock();
    let dest = destination(out, &mut stdout);
    let audience = if let Some(tree) = &collection {
        eprintln!("{} files · {} bytes", tree.file_count(), tree.byte_length());
        let device = terminal::unlock(profile)?;
        terminal::stage("Encrypting and signing the collection…");
        profile.encrypt_collection(&device, tree, dest, name, &args.to, keep_copy)?
    } else {
        let device = terminal::unlock(profile)?;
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
