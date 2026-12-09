use anyhow::{Context, Result, ensure};
use mooseoft_app::{
    CURRENT_PAPER_VERSION, Device, Profile, Recovery, Report, SecretString, new_phrase,
};
use rand::seq::index;
use std::{
    fs::OpenOptions,
    io::{self, IsTerminal, Write},
    path::Path,
};
use zeroize::Zeroizing;

pub fn stage(message: &str) {
    if io::stderr().is_terminal() {
        eprintln!("{message}");
    }
}

pub fn saved(what: &str, path: &Path) {
    if path == Path::new("-") {
        eprintln!("{what} written to standard output");
    } else if path.to_string_lossy().chars().any(char::is_control) {
        eprintln!("{what} saved to {path:?}");
    } else {
        eprintln!("{what} saved to {}", path.display());
    }
}

fn prompt(message: &str) -> Result<Zeroizing<String>> {
    Ok(Zeroizing::new(
        rpassword::prompt_password(message).context("a controlling terminal is required")?,
    ))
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
    let phrase = prompt("Enter the 24 English recovery words: ")?;
    Recovery::from_paper(&phrase)
}

pub fn recover_owner() -> Result<Recovery> {
    let owner = read_paper()?;
    eprintln!("Recovered fingerprint  {}", grouped(&owner.fingerprint()));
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

pub fn review(report: &Report, interactive: bool) -> Result<()> {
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

    if interactive && report.requires_review() {
        // The controlling terminal can differ from stderr. Keep redirected reports
        // available to callers and bind the decision to the details shown at the prompt.
        if !std::io::stderr().is_terminal() {
            eprintln!("{details}");
        }
        return confirm(&format!(
            "{details}\nApprove this export? Type yes to proceed: "
        ));
    }
    eprintln!("{details}");
    report.require_verified()
}
