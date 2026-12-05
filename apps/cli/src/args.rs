use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "mooseoft",
    version,
    about = "Protect, share and recover files offline"
)]
pub struct Cli {
    /// Directory containing profiles and contact pins (macOS/Linux default: ~/.mooseoft/encrypter).
    #[arg(long, global = true, env = "MOOSEOFT_HOME", value_name = "DIR")]
    pub home: Option<PathBuf>,
    /// Active identity's full fingerprint (required when several profiles exist).
    #[arg(long, global = true, value_name = "FINGERPRINT")]
    pub identity: Option<String>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show this build and its core library versions and checksums.
    About,
    /// Create, inspect and restore identities.
    #[command(subcommand)]
    Identity(Identity),
    /// Exchange public cards and independently verify a contact.
    #[command(subcommand)]
    Contact(Contact),
    /// Issue, install and inspect offline company recovery policies.
    #[command(subcommand)]
    Policy(Policy),
    /// Sign and encrypt for yourself or verified contacts.
    Encrypt {
        /// One or more files or folders, or - alone for stdin.
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// New encrypted output file, or - for stdout.
        #[arg(long)]
        out: PathBuf,
        /// Contact name or full fingerprint. Repeat to add recipients.
        #[arg(long)]
        to: Vec<String>,
        /// Omit the sender's retained copy when sharing.
        #[arg(long)]
        no_sender_copy: bool,
        /// Suggested output name to sign (defaults to the input name or Files).
        #[arg(long)]
        name: Option<String>,
    },
    /// Open a signed package after verification.
    Decrypt {
        /// Protected input file, or - for stdin.
        input: PathBuf,
        /// New output file, or - for stdout.
        #[arg(long, required_unless_present = "out_dir", conflicts_with = "out_dir")]
        out: Option<PathBuf>,
        /// Restore a collection into this new folder.
        #[arg(long, conflicts_with = "archive")]
        out_dir: Option<PathBuf>,
        #[command(flatten)]
        staging: Staging,
        /// Open with the paper words in a private prompt.
        #[arg(long)]
        recovery: bool,
        /// Review sender warnings or earlier age-wrapped signed encryption before export.
        #[arg(long)]
        review: bool,
        /// Re-encrypt the original signed package for the restored device.
        #[arg(long, requires = "recovery")]
        archive: bool,
        /// Sign a new personal copy with this fresh identity. Use after recovery words were exposed.
        #[arg(long, value_name="NEW_FINGERPRINT", requires="out", conflicts_with_all=["archive","out_dir"])]
        protect_for: Option<String>,
        /// Independently confirmed new policy issuer, when replacing a retired policy-signing identity.
        #[arg(long, requires = "protect_for", value_name = "FINGERPRINT", value_parser = mooseoft_app::parse_fingerprint)]
        replacement_authority: Option<String>,
    },
    /// Unsigned age file encryption and decryption.
    #[command(subcommand)]
    Raw(Raw),
}

#[derive(Args)]
pub struct Files {
    /// Input path, or - for stdin.
    pub input: PathBuf,
    /// New output path, or - for stdout.
    #[arg(long)]
    pub out: PathBuf,
}

#[derive(Args)]
pub struct Staging {
    /// Optional additional cap on unverified temporary bytes. Free disk space is always checked.
    #[arg(long, value_name = "BYTES", hide_default_value = true, default_value_t = mooseoft_app::DEFAULT_MAX_STAGING_BYTES)]
    pub max_staging_bytes: u64,
}

#[derive(Subcommand)]
pub enum Identity {
    /// Generate 24 words and enroll this installation.
    Create(Enroll),
    /// Restore from paper and enroll fresh device keys.
    Recover {
        /// Include a signed retirement notice in replacement cards for this lost device code.
        #[arg(long, value_name = "OLD_DEVICE_CODE")]
        replaces: Option<String>,
        #[command(flatten)]
        enroll: Enroll,
        #[command(flatten)]
        staging: Staging,
        /// Recover this signed archive during setup.
        #[arg(long, requires = "out")]
        file: Option<PathBuf>,
        /// Save a personal encrypted copy for the replacement device.
        #[arg(long, requires = "file")]
        out: Option<PathBuf>,
        /// Review sender warnings or earlier age-wrapped signed encryption during recovery.
        #[arg(long, requires = "file")]
        review: bool,
    },
    /// Mark this identity as archive-only and create fresh words after a paper backup was exposed.
    Exposed {
        /// Use a passphrase vault for the new installation.
        #[arg(long)]
        vault: bool,
    },
    /// List profiles and their full fingerprints.
    List,
    /// Show the active public identity, keys and checkpoint.
    Show,
}

#[derive(Args)]
pub struct Enroll {
    #[arg(long)]
    pub name: String,
    /// Protect this device in a passphrase vault for headless use.
    #[arg(long)]
    pub vault: bool,
}

#[derive(Subcommand)]
pub enum Contact {
    /// Export your signed public card.
    Export {
        #[arg(long)]
        out: PathBuf,
    },
    /// Import a public card. A new contact starts unverified.
    Import {
        file: PathBuf,
        #[arg(long = "as")]
        alias: Option<String>,
    },
    /// List contacts, trust status and branch checkpoints.
    List,
    /// Confirm the current device code with the owner over an independent channel.
    Verify {
        contact: String,
        #[arg(long, visible_alias = "head")]
        device_code: Option<String>,
        /// Also compare a previously recorded root fingerprint.
        #[arg(long)]
        fingerprint: Option<String>,
        /// Also compare the device's recovery generation.
        #[arg(long)]
        generation: Option<String>,
    },
    /// Immediately stop using a reported lost device or an exposed identity.
    Retire {
        contact: String,
        /// Retire the entire fingerprint after its recovery words were exposed.
        #[arg(long)]
        exposed_words: bool,
    },
}

#[derive(Subcommand)]
pub enum Raw {
    /// Encrypt original bytes for post-quantum age recipients (age1pq1…).
    Encrypt {
        #[command(flatten)]
        files: Files,
        #[arg(long, required = true)]
        recipient: Vec<String>,
    },
    /// Decrypt original bytes without checking a Mooseoft signature.
    Decrypt {
        #[command(flatten)]
        files: Files,
        #[command(flatten)]
        staging: Staging,
        /// Read one native hybrid or classic secret key from an age identity file.
        #[arg(long, conflicts_with = "recovery")]
        identity_file: Option<PathBuf>,
        /// Use the paper-derived recovery key.
        #[arg(long)]
        recovery: bool,
    },
}

#[derive(Subcommand)]
pub enum Policy {
    /// Sign a policy with this authority's paper words. Defaults to its own recovery identity.
    Issue {
        #[arg(long)]
        recipient: Option<String>,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        out: PathBuf,
    },
    /// Enroll the active profile using an independently obtained authority fingerprint.
    Install {
        file: PathBuf,
        #[arg(long)]
        authority: String,
    },
    /// Show the recovery recipient and policy authority for the active profile.
    Show,
}
