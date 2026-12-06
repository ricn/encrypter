use super::*;
use std::{cell::Cell, env, os::unix::process::ExitStatusExt, process::Command};

const WORKER_HOME: &str = "MOOSE_NATIVE_ENROLLMENT_TEST_HOME";
const TEST: &str = "profile::native_tests::unpublished_native_enrollments_are_reconciled";

thread_local! {
    static INTERRUPT: Cell<Option<&'static str>> = const { Cell::new(None) };
}

pub(super) fn interrupt_at(phase: &str) {
    if INTERRUPT.get() == Some(phase) {
        Command::new("sh")
            .args([
                "-c",
                "kill -KILL \"$1\"",
                "sh",
                &std::process::id().to_string(),
            ])
            .status()
            .expect("signal the disposable enrollment worker");
        panic!("enrollment worker survived SIGKILL");
    }
}

struct TestAccount(Card);

impl Drop for TestAccount {
    fn drop(&mut self) {
        if let Err(error) = Protected::remove_system_entry(&store_id(&self.0)) {
            eprintln!("Disposable native account cleanup failed: {error:#}");
        }
    }
}

// Query the OS separately from the Rust keyring backend. Neither probe requests secret values.
fn native_entry(card: &Card) -> Result<bool> {
    let account = store_id(card);
    let service = "com.mooseoft.encrypter.device.v1";
    #[cfg(target_os = "macos")]
    {
        let result = Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", service, "-a", &account])
            .output()?;
        match result.status.code() {
            Some(0) => Ok(true),
            Some(44) => Ok(false), // errSecItemNotFound
            _ => anyhow::bail!(
                "Keychain query failed: {}",
                String::from_utf8_lossy(&result.stderr)
            ),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let result = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.secrets",
                "--object-path",
                "/org/freedesktop/secrets",
                "--method",
                "org.freedesktop.Secret.Service.SearchItems",
                &format!("{{'service':'{service}', 'username':'{account}'}}"),
            ])
            .output()?;
        ensure!(
            result.status.success(),
            "Secret Service query failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        // SearchItems returns two arrays of object paths, for unlocked and locked items.
        Ok(std::str::from_utf8(&result.stdout)?.contains('/'))
    }
}

#[test]
#[ignore = "uses the real macOS Keychain or an unlocked Linux Secret Service"]
fn unpublished_native_enrollments_are_reconciled() -> Result<()> {
    let owner = Recovery::derive(&new_phrase()?)?;
    if let Some(home) = env::var_os(WORKER_HOME) {
        INTERRUPT.set(Some("after native seal"));
        Profile::create(Path::new(&home), "Interrupted", &owner, None)?;
        anyhow::bail!("worker was not interrupted");
    }
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let profile = Profile::create(home, "Installed", &owner, None)?;
    let installed = TestAccount(profile.card.clone());
    // An ordinary no-clobber publication failure must remove only the new entry.
    let (device, card) = Device::enroll(&owner, "Duplicate")?;
    let _lock = lock_profile_home(home)?;
    assert!(Profile::install(home, device, card.clone(), None, None, None).is_err());
    assert!(!native_entry(&card)?);
    assert!(native_entry(&installed.0)?);
    drop(_lock);

    // Abrupt termination leaves a durable intent. Reopening the home reconciles it.
    let status = Command::new(env::current_exe()?)
        .args(["--ignored", "--exact", TEST, "--nocapture"])
        .env(WORKER_HOME, home)
        .status()?;
    assert_eq!(status.signal(), Some(9));
    let bytes = bounded_read(open_state(&home.join(".native-enrollment"))?, 160 * 1024)?;
    let intent: serde_json::Value = serde_json::from_slice(&bytes)?;
    let pending = Card::verify(&hex::decode(intent["evidence"].as_str().unwrap())?)?;
    assert!(native_entry(&pending)?);
    let restored_copy = tempfile::tempdir()?;
    std::fs::write(restored_copy.path().join(".native-enrollment"), bytes)?;
    Profile::discover(restored_copy.path())?;
    assert!(native_entry(&pending)?);
    Profile::discover(home)?;
    assert!(!native_entry(&pending)?);
    assert!(native_entry(&installed.0)?);
    assert!(!home.join(".native-enrollment").try_exists()?);
    let current = Profile::select(home, None)?;
    assert_eq!(current.card.head(), installed.0.head());
    let device = current.unlock(None)?;
    let mut cipher = Vec::new();
    current.encrypt(
        &device,
        &b"receipt"[..],
        Destination::Stream(&mut cipher),
        "receipt",
        &[],
        false,
    )?;
    let mut plain = Vec::new();
    ReaderIdentity::daily(&current, &device)?.decrypt(
        &cipher[..],
        Destination::Stream(&mut plain),
        Report::require_verified,
    )?;
    assert_eq!(plain, b"receipt");
    drop(installed);
    assert!(!native_entry(&current.card)?);
    Ok(())
}
