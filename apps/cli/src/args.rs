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
        /// Interactively review a valid file with sender trust warnings.
        #[arg(long)]
        review: bool,
        /// Re-encrypt the original signed package for the restored device.
        #[arg(long, requires = "recovery")]
        archive: bool,
    },
    /// Unsigned native hybrid or classic age interoperability.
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
    /// Maximum temporary bytes for unverified data (archive recovery includes framing and signatures).
    #[arg(long, value_name = "BYTES", default_value_t = mooseoft_app::DEFAULT_MAX_STAGING_BYTES)]
    pub max_staging_bytes: u64,
}

#[derive(Subcommand)]
pub enum Identity {
    /// Generate 24 words and enroll this installation.
    Create(Enroll),
    /// Restore from paper and enroll fresh device keys.
    Recover {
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
        /// Interactively review the sender when recovering a file.
        #[arg(long, requires = "file")]
        review: bool,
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
    /// Compare the fingerprint independently and pin this contact.
    Verify {
        contact: String,
        /// Independently obtained full root fingerprint (prompted if omitted).
        #[arg(long)]
        fingerprint: Option<String>,
        /// Independently confirmed generation for a conflicting contact.
        #[arg(long, requires = "head")]
        generation: Option<String>,
        /// Independently confirmed membership head.
        #[arg(long, requires = "generation")]
        head: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum Raw {
    /// Encrypt original bytes for native age recipients (all hybrid or all classic).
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
