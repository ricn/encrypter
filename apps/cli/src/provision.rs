use crate::{
    app::{
        self, Profile,
        provision::{self, Pins},
    },
    terminal,
};
use anyhow::{Result, ensure};
use clap::{Args, Subcommand};
use std::{io::Write, path::PathBuf};

#[derive(Args)]
pub struct Approval {
    /// Directory containing company.policy and company.contact.
    directory: PathBuf,
    /// Organization label pinned through IT deployment.
    #[arg(long)]
    organization: String,
    /// Independently trusted company policy authority fingerprint.
    #[arg(long)]
    authority: String,
    /// Device code of the dedicated IT renewal signer.
    #[arg(long)]
    signer: String,
    /// Independently confirmed recovery device code.
    #[arg(long)]
    device: String,
    /// Increasing IT confirmation sequence.
    #[arg(long)]
    sequence: u64,
}
impl Approval {
    fn pins(&self) -> Pins {
        Pins {
            organization: self.organization.clone(),
            authority: self.authority.clone(),
            signer: self.signer.clone(),
        }
    }
}

#[derive(Subcommand)]
pub enum Provision {
    /// On IT's signing machine, approve a fresh card and write company.renewal.
    Approve(Approval),
    /// Install a verified public kit and pin its independently confirmed values.
    Install {
        #[command(flatten)]
        approval: Approval,
        /// Expected policy revision in the initial deployment.
        #[arg(long)]
        revision: u64,
    },
    /// Apply a new signed public kit without accessing employee profiles.
    Update {
        directory: PathBuf,
        /// Independently approve this device for a policy change or device replacement.
        #[arg(long)]
        approve_device: Option<String>,
    },
    /// Show machine status. Exit 6 for blocked writes or 7 for IT attention.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Stop new encryption immediately until IT approves a replacement device.
    Revoke,
    /// Explicitly deprovision the machine. Per-profile policies remain in force.
    Remove,
}

#[derive(Debug)]
pub struct Attention(pub u8);
impl std::fmt::Display for Attention {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Company recovery needs IT attention.")
    }
}
impl std::error::Error for Attention {}

pub fn show(profile: Option<&Profile>, json: bool) -> Result<()> {
    let status = provision::status(profile);
    write_status(&status, json, std::io::stdout().lock())
}

fn write_status(status: &provision::Status, json: bool, mut out: impl Write) -> Result<()> {
    if json {
        writeln!(out, "{}", status.json()?)?;
    } else {
        writeln!(out, "{}", status.summary())?;
        if let Some(id) = &status.recipient {
            writeln!(out, "Recovery identity    {id}")?;
        }
        if let Some(id) = &status.authority {
            writeln!(out, "Policy authority     {id}")?;
        }
        if let Some(device) = &status.device {
            writeln!(out, "IT-confirmed device  {device}")?;
        }
        if let (Some(revision), Some(sequence)) = (status.revision, status.sequence) {
            writeln!(
                out,
                "Policy revision      {revision} · IT approval sequence {sequence}"
            )?;
        }
        if let Some(until) = status.renewal_deadline()? {
            writeln!(out, "IT renewal deadline  {until}")?;
        }
        if status.last_update_failed {
            writeln!(out, "Last update failed. IT should retry the deployment.")?;
        }
        if status.renew_soon {
            writeln!(out, "IT renewal due within seven days.")?;
        }
    }
    ensure!(status.exit_code() == 0, Attention(status.exit_code()));
    Ok(())
}

#[test]
fn readable_deadlines_keep_the_machine_report_and_attention_code() -> Result<()> {
    let status = provision::Status {
        managed: true,
        ready: true,
        effective_expiry: Some(1802592000),
        last_update_failed: true,
        renew_soon: true,
        ..Default::default()
    };
    for json in [true, false] {
        let mut bytes = vec![];
        let err = write_status(&status, json, &mut bytes).unwrap_err();
        assert_eq!(err.downcast::<Attention>()?.0, 7);
        let text = String::from_utf8(bytes)?;
        if json {
            assert_eq!(text.trim(), status.json()?);
        } else {
            assert!(text.contains("2027-02-14 08:00 UTC"));
            assert!(text.contains("within seven days"));
            assert!(text.contains("Last update failed"));
        }
    }
    Ok(())
}

pub fn run(
    action: Provision,
    active: impl FnOnce() -> Result<Profile>,
    selected: bool,
) -> Result<()> {
    match action {
        Provision::Approve(a) => {
            let signer = active()?;
            let renewal = signer.issue_renewal(
                &terminal::unlock(&signer)?,
                &a.directory,
                &a.pins(),
                &a.device,
                a.sequence,
            )?;
            app::publish(&a.directory.join("company.renewal"), |out| {
                Ok(out.write_all(&renewal)?)
            })
        }
        Provision::Install {
            approval: a,
            revision,
        } => provision::install(&a.directory, a.pins(), &a.device, revision, a.sequence),
        Provision::Update {
            directory,
            approve_device,
        } => provision::update(&directory, approve_device.as_deref()),
        Provision::Status { json } => show(selected.then(active).transpose()?.as_ref(), json),
        Provision::Revoke => provision::revoke(),
        Provision::Remove => provision::remove(),
    }
}
