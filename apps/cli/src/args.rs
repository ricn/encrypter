use clap::builder::styling::{AnsiColor, Styles};
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

const HELP_STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().bold())
    .usage(AnsiColor::Green.on_default().bold());

const QUICK_START: &str = "Examples
  mooseoft identity create --name Alice
  mooseoft encrypt report.pdf --out report.moose
  mooseoft encrypt report.pdf --to Bob --out shared.moose
  mooseoft decrypt report.moose --out reopened.pdf";

const ENCRYPT_EXAMPLES: &str = "Examples
  mooseoft encrypt report.pdf --out report.moose
  mooseoft encrypt Photos notes.txt --to Bob --out shared.moose

Use `mooseoft contact list` to see which contacts are ready for sharing.";

const DECRYPT_EXAMPLES: &str = "Examples
  mooseoft decrypt report.moose --out reopened.pdf
  mooseoft decrypt shared.moose --out-dir restored

Choose a new output path. Use --review to inspect sender warnings before saving.";

#[derive(Parser)]
#[command(
    name = "mooseoft",
    version,
    about = "Mooseoft Encrypter · Protect, share and recover files offline",
    styles = HELP_STYLES,
    after_help = QUICK_START
)]
pub struct Cli {
    /// Use identities and contacts from this directory.
    #[arg(
        long,
        global = true,
        help_heading = "Profile options",
        env = "MOOSEOFT_HOME",
        value_name = "DIR"
    )]
    pub home: Option<PathBuf>,
    /// Choose a profile by its full fingerprint (see `identity list`).
    #[arg(
        long,
        global = true,
        help_heading = "Profile options",
        value_name = "FINGERPRINT"
    )]
    pub identity: Option<String>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show this build and its core library versions and checksums.
    #[command(display_order = 6)]
    About,
    /// Create, inspect and restore identities.
    #[command(subcommand, display_order = 3)]
    Identity(Identity),
    /// Exchange public cards and independently verify a contact.
    #[command(subcommand, display_order = 4)]
    Contact(Contact),
    /// Issue, install and inspect offline company recovery policies.
    #[command(subcommand, display_order = 5)]
    Policy(Policy),
    /// Sign and encrypt for yourself or verified contacts.
    #[command(display_order = 1, after_help = ENCRYPT_EXAMPLES)]
    Encrypt {
        /// One or more files or folders, or - alone for stdin.
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// New encrypted output file, or - for stdout.
        #[arg(long)]
        out: PathBuf,
        /// Contact name or full fingerprint. Repeat to add recipients.
        #[arg(long, value_name = "CONTACT")]
        to: Vec<String>,
        /// Omit the sender's retained copy when sharing.
        #[arg(long)]
        no_sender_copy: bool,
        /// Suggested output name to sign (defaults to the input name or Files).
        #[arg(long)]
        name: Option<String>,
    },
    /// Open a signed package after verification.
    #[command(display_order = 2, after_help = DECRYPT_EXAMPLES)]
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
        #[arg(long, help_heading = "Recovery options")]
        recovery: bool,
        /// Review sender warnings before export.
        #[arg(long)]
        review: bool,
        /// Re-encrypt the original signed package for the restored device.
        #[arg(long, requires = "recovery", help_heading = "Recovery options")]
        archive: bool,
        /// Sign a new personal copy with this fresh identity. Use after recovery words were exposed.
        #[arg(long, help_heading = "Recovery options", value_name="NEW_FINGERPRINT", requires="out", conflicts_with_all=["archive","out_dir"])]
        protect_for: Option<String>,
        /// Independently confirmed new policy issuer, when replacing a retired policy-signing identity.
        #[arg(long, help_heading = "Recovery options", requires = "protect_for", value_name = "FINGERPRINT", value_parser = mooseoft_app::parse_fingerprint)]
        replacement_authority: Option<String>,
    },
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
        /// Review sender warnings during recovery.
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
