use anyhow::{Context, Result, ensure};
use mooseoft_app::{
    CURRENT_PAPER_VERSION, Device, Profile, Recovery, Report, SecretString, new_phrase,
};
use rand::seq::index;
use std::{
    fs::OpenOptions,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub fn stage(message: &str) {
    if io::stderr().is_terminal() {
        eprintln!("{message}");
    }
}

/// Count input bytes only. Verification and publication can continue after the last read.
pub fn track_input(reader: Box<dyn Read>, total: Option<u64>) -> Box<dyn Read> {
    if !io::stderr().is_terminal() {
        return reader;
    }
    Box::new(InputProgress {
        reader,
        total,
        bytes: 0,
        last_update: Instant::now(),
        width: 0,
    })
}

struct InputProgress {
    reader: Box<dyn Read>,
    total: Option<u64>,
    bytes: u64,
    last_update: Instant,
    width: usize,
}

impl Read for InputProgress {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.reader.read(buf)?;
        self.bytes += n as u64;
        if n > 0 && self.last_update.elapsed() >= Duration::from_millis(500) {
            let count = self.bytes;
            let line = match self.total {
                Some(total) => format!("{count} of {total} bytes read"),
                None => format!("{count} bytes read"),
            };
            let mut err = io::stderr().lock();
            let _ = write!(err, "\r{line}");
            let _ = err.flush();
            self.width = line.len();
            self.last_update = Instant::now();
        }
        Ok(n)
    }
}

impl Drop for InputProgress {
    fn drop(&mut self) {
        if self.width > 0 {
            let _ = write!(io::stderr().lock(), "\r{:width$}\r", "", width = self.width);
        }
    }
}

pub fn saved(what: &str, path: &Path) {
    if path == Path::new("-") {
        eprintln!("{what} written to standard output");
    } else if let Some(name) = path.to_str().filter(|s| {
        !s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    }) {
        eprintln!("{what} saved to {name}");
    } else {
        eprintln!("{what} saved to {path:?}");
    }
}

fn prompt(message: &str) -> Result<Zeroizing<String>> {
    match rpassword::prompt_password(message) {
        Err(e) if e.kind() == io::ErrorKind::Interrupted => anyhow::bail!("operation canceled"),
        result => Ok(Zeroizing::new(
            result.context("a controlling terminal is required")?,
        )),
    }
}

pub fn grouped(id: &str) -> String {
    id.as_bytes()
        .chunks(4)
        .map(|part| String::from_utf8_lossy(part))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn create_owner() -> Result<Recovery> {
    let words = new_phrase()?;
    let owner = Recovery::derive_version(&words, CURRENT_PAPER_VERSION)?;
    let mut tty = OpenOptions::new()
        .write(true)
        .open(if cfg!(windows) { "CONOUT$" } else { "/dev/tty" })
        .context("open a private terminal to record the paper backup")?;
    confirm(
        "Recovery words will appear in terminal scrollback. Use a private, unrecorded terminal. Type yes to show them: ",
    )?;
    writeln!(
        tty,
        "Mooseoft Encrypter · English recovery v{CURRENT_PAPER_VERSION}\nFingerprint  {}\nAnyone with these words controls the identity and can open its recoverable archives. Record them in order.",
        grouped(&owner.fingerprint())
    )?;
    for (i, word) in words.words().enumerate() {
        writeln!(tty, "{:2}. {}", i + 1, word)?;
    }
    tty.flush()?;
    for position in index::sample(&mut rand::rngs::OsRng, 24, 2) {
        let answer = prompt(&format!("Enter backup word {}: ", position + 1))?;
        ensure!(
            Some(answer.trim()) == words.words().nth(position),
            "backup confirmation failed"
        );
    }
    Ok(owner)
}

pub fn read_paper() -> Result<Recovery> {
    let mut phrase = prompt("Enter the 24 English recovery words: ")?;
    phrase.make_ascii_lowercase();
    Recovery::from_paper(&phrase)
}

pub fn recover_owner() -> Result<Recovery> {
    let owner = read_paper()?;
    stage(&format!(
        "Recovered fingerprint  {}",
        grouped(&owner.fingerprint())
    ));
    Ok(owner)
}

pub fn confirm(message: &str) -> Result<()> {
    ensure!(prompt(message)?.trim() == "yes", "operation canceled");
    Ok(())
}

pub fn confirm_target(
    mut report: impl Write + IsTerminal,
    details: &str,
    question: &str,
) -> Result<()> {
    if !report.is_terminal() {
        writeln!(report, "{details}")?;
    }
    confirm(&format!("{details}\n{question}"))
}

pub fn new_vault(enabled: bool) -> Result<Option<SecretString>> {
    if !enabled {
        return Ok(None);
    }
    let password = prompt("Choose a vault passphrase: ")?;
    ensure!(!password.is_empty(), "a vault passphrase is required");
    ensure!(
        *password == *prompt("Repeat the vault passphrase: ")?,
        "passphrases differ"
    );
    Ok(Some(SecretString::from(password.as_str().to_owned())))
}

pub fn vault_passphrase(profile: &Profile) -> Result<Option<SecretString>> {
    Ok(if profile.is_vault() {
        Some(SecretString::from(
            prompt("Vault passphrase: ")?.as_str().to_owned(),
        ))
    } else {
        None
    })
}

pub fn unlock(profile: &Profile) -> Result<Device> {
    profile.unlock(vault_passphrase(profile)?)
}

pub fn device_code() -> Result<String> {
    mooseoft_app::parse_fingerprint(&prompt(
        "Enter the current device code from the owner over an independent channel: ",
    )?)
}

fn sender_details(report: &Report) -> String {
    let status = if report.warnings.is_empty() {
        format!(
            "Verified sender  {}",
            report
                .trusted_name
                .as_deref()
                .unwrap_or(&report.fingerprint)
        )
    } else {
        report.warnings.join("\n")
    };
    let mut details = format!(
        "{status}\nFile encryption  {}\nSender fingerprint  {}\nSigning device  {}\nMembership head  {}",
        report.envelope.label(),
        grouped(&report.fingerprint),
        report.signing_device,
        report.head
    );
    if report.retained_copy {
        details.push_str("\nYour retained copy");
    }
    if report.requires_review()
        && let Some(name) = &report.trusted_name
    {
        details.push_str(&format!("\nKnown identity  {name}"));
    }
    details
}

fn inspection_summary(mut out: impl Write, checked: &mooseoft_app::CheckedExport) -> Result<()> {
    let report = checked.report();
    writeln!(out, "{}", sender_details(report))?;
    writeln!(out, "Signed name  {}", report.name)?;
    if let Some(tree) = checked.collection() {
        writeln!(
            out,
            "Collection  {} files · {} bytes",
            tree.file_count(),
            tree.byte_length()
        )?;
        if tree.entries().is_empty() {
            writeln!(out, "Empty folder")?;
        }
    } else {
        writeln!(out, "File size  {} bytes", report.length)?;
    }
    Ok(())
}

fn contents(
    mut out: impl Write,
    tree: &mooseoft_app::CollectionIndex,
    start: usize,
    limit: usize,
) -> Result<usize> {
    let end = start.saturating_add(limit).min(tree.entries().len());
    for entry in &tree.entries()[start..end] {
        let suffix = if entry.is_dir() { "/" } else { "" };
        writeln!(out, "  {}{suffix}", entry.path())?;
    }
    Ok(end)
}

pub fn inspect(mut out: impl Write, checked: &mooseoft_app::CheckedExport) -> Result<()> {
    inspection_summary(&mut out, checked)?;
    if let Some(tree) = checked.collection() {
        contents(&mut out, tree, 0, tree.entries().len())?;
    }
    out.flush()?;
    Ok(())
}

pub fn choose_output(
    mut terminal: rpassword::PathPrompt,
    checked: &mooseoft_app::CheckedExport,
    kind: &str,
) -> Result<PathBuf> {
    let mut display = Vec::new();
    inspection_summary(&mut display, checked)?;
    let mut next_entry = 0;
    let mut show_page = true;
    loop {
        if show_page && let Some(tree) = checked.collection() {
            next_entry = contents(&mut display, tree, next_entry, 25)?;
            if next_entry < tree.entries().len() {
                writeln!(
                    display,
                    "Showing {next_entry} of {} entries. Type :more to continue the list.",
                    tree.entries().len()
                )?;
            }
        }
        show_page = false;
        write!(display, "New {kind} path (Enter to cancel): ")?;
        let line = terminal.read_path(std::str::from_utf8(&display)?)?;
        display.clear();
        let path = Path::new(&line);
        ensure!(!path.as_os_str().is_empty(), "operation canceled");
        if path == Path::new(":more")
            && checked
                .collection()
                .is_some_and(|tree| next_entry < tree.entries().len())
        {
            show_page = true;
            continue;
        }
        if path == Path::new("-") {
            writeln!(
                display,
                "Choose a filesystem path here. Use --out - for standard output."
            )?;
            continue;
        }
        match path.symlink_metadata() {
            Ok(_) => writeln!(display, "That path already exists. Choose a new name.")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                if parent.is_dir() {
                    return Ok(path.to_owned());
                }
                writeln!(display, "Choose a path inside an existing folder.")?;
            }
            Err(e) => writeln!(display, "Cannot use that path: {e}")?,
        }
    }
}

pub fn review(report: &Report, interactive: bool) -> Result<()> {
    let needs_approval = interactive && report.requires_review();
    let mut diagnostics = io::stderr().lock();
    if !diagnostics.is_terminal() {
        for warning in &report.warnings {
            writeln!(diagnostics, "{warning}")?;
        }
    } else if !needs_approval {
        writeln!(diagnostics, "{}", sender_details(report))?;
    }
    if needs_approval {
        confirm(&format!(
            "{}\nApprove this export? Type yes to proceed: ",
            sender_details(report)
        ))
    } else {
        report.require_verified()
    }
}
