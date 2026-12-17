//! Run only under a disposable Windows user. DPAPI stores its blob in the profile.
use super::*;
use std::{
    cell::Cell,
    env,
    process::{self, Command},
};

thread_local! {
    static EXIT_AFTER_SEAL: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn after_seal() {
    if EXIT_AFTER_SEAL.get() {
        process::exit(73);
    }
}

#[test]
#[ignore = "requires a disposable Windows user"]
fn interrupted_dpapi_enrollment_reopens_and_retries() -> Result<()> {
    const WORKER: &str = "MOOSEOFT_TEST_DPAPI_HOME";
    let owner = Recovery::derive(&new_phrase()?)?;
    if let Some(home) = env::var_os(WORKER) {
        EXIT_AFTER_SEAL.set(true);
        Profile::create(Path::new(&home), "Interrupted", &owner, None)?;
        anyhow::bail!("worker completed");
    }
    let dir = tempfile::tempdir()?;
    let home = dir.path().join("home");
    eprintln!("stage=home");
    drop(lock_profile_home(&home)?);
    eprintln!("stage=interrupt");
    let status = Command::new(env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "profile::dpapi_tests::interrupted_dpapi_enrollment_reopens_and_retries",
        ])
        .env(WORKER, &home)
        .output()?
        .status;
    match status.code() {
        Some(73) => (),
        Some(101) => {
            eprintln!("stage=worker-error");
            anyhow::bail!("worker failed before DPAPI sealing")
        }
        _ => {
            eprintln!("stage=worker-exit");
            anyhow::bail!("worker did not exit after DPAPI sealing")
        }
    }
    eprintln!("stage=retry");
    assert!(Profile::list(&home)?.is_empty());
    assert!(!home.join(".native-enrollment").try_exists()?);
    let installed = Profile::create(&home, "Installed", &owner, None)?;
    let path = installed.path();
    let stored = read_stored(&path)?;
    assert!(matches!(stored.credentials, Protected::Dpapi(_)));
    eprintln!("stage=conflict");
    let (device, card) = Device::enroll(&owner, "Duplicate")?;
    {
        let _lock = lock_profile_home(&home)?;
        assert!(Profile::install(&home, device, card, None, None, None).is_err());
    }
    eprintln!("stage=encrypt");
    let current = Profile::select(&home, None)?;
    assert_eq!(current.card.head(), installed.card.head());
    let mut archive = Vec::new();
    current.encrypt(
        &current.unlock(None)?,
        &b"receipt"[..],
        Destination::Stream(&mut archive),
        "receipt",
        &[],
        false,
    )?;

    // An unavailable or damaged blob must never trigger implicit re-enrollment.
    eprintln!("stage=damaged");
    let mut damaged = read_stored(&path)?;
    let Protected::Dpapi(blob) = &mut damaged.credentials else {
        unreachable!()
    };
    blob.truncate(1);
    mooseoft_platform::replace_state(&path, &damaged.encode()?)?;
    assert!(Profile::select(&home, None)?.unlock(None).is_err());
    mooseoft_platform::replace_state(&path, &stored.encode()?)?;

    // Move the closed profile to a fresh home for the same Windows account.
    eprintln!("stage=relocate");
    let moved = dir.path().join("moved");
    std::fs::rename(&home, &moved)?;
    eprintln!("stage=decrypt");
    let reopened = Profile::select(&moved, None)?;
    let device = reopened.unlock(None)?;
    reopened.introduction(&device)?;
    let mut plain = Vec::new();
    ReaderIdentity::daily(&reopened, &device)?.decrypt(
        archive.as_slice(),
        Destination::Stream(&mut plain),
        Report::require_verified,
    )?;
    assert!(plain == b"receipt");
    eprintln!("stage=cleanup");
    dir.close()?;
    Ok(())
}
