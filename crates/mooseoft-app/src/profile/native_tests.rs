use super::*;
use std::{cell::Cell, env, os::unix::process::ExitStatusExt, process::Command};

const WORKER_HOME: &str = "MOOSE_NATIVE_ENROLLMENT_TEST_HOME";
const TEST: &str = "profile::native_tests::unpublished_native_enrollments_are_reconciled";

thread_local! {
    static AFTER_SEAL: Cell<Option<fn(&Card)>> = const { Cell::new(None) };
}

pub(super) fn after_native_seal(card: &Card) {
    if let Some(action) = AFTER_SEAL.take() {
        action(card);
    }
}

fn interrupt_worker(_: &Card) {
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

struct TestAccount(Card);

impl Drop for TestAccount {
    fn drop(&mut self) {
        if Protected::remove_system_entry(&store_id(&self.0)).is_err() {
            eprintln!("Disposable native account cleanup failed");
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
            _ => anyhow::bail!("Keychain query failed"),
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
        ensure!(result.status.success(), "Secret Service query failed");
        // SearchItems returns two arrays of object paths, for unlocked and locked items.
        Ok(std::str::from_utf8(&result.stdout)?.contains('/'))
    }
}

fn interrupted_enrollment(home: &Path) -> Result<TestAccount> {
    let status = Command::new(env::current_exe()?)
        .args(["--ignored", "--exact", TEST, "--nocapture"])
        .env(WORKER_HOME, home)
        .output()?
        .status;
    assert_eq!(status.signal(), Some(9));
    let bytes = bounded_read(open_state(&home.join(".native-enrollment"))?, 160 * 1024)?;
    let intent: serde_json::Value = serde_json::from_slice(&bytes)?;
    let pending = Card::verify(&hex::decode(intent["evidence"].as_str().unwrap())?)?;
    let guard = TestAccount(pending);
    assert!(native_entry(&guard.0)?);
    Ok(guard)
}

#[test]
#[ignore = "uses the real macOS Keychain or an unlocked Linux Secret Service"]
fn unpublished_native_enrollments_are_reconciled() -> Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(home) = env::var_os("MOOSE_TEST_OFFLINE_BUS_HOME") {
        assert!(Profile::discover(Path::new(&home)).is_err());
        return Ok(());
    }
    let owner = Recovery::derive(&new_phrase()?)?;
    if let Some(home) = env::var_os(WORKER_HOME) {
        AFTER_SEAL.set(Some(interrupt_worker));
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
    let duplicate = TestAccount(card.clone());
    AFTER_SEAL.set(Some(|candidate| {
        assert!(native_entry(candidate).expect("check the unpublished credential"));
    }));
    assert!(Profile::install(home, device, card, None, None, None).is_err());
    assert!(
        AFTER_SEAL.take().is_none(),
        "enrollment failed before the duplicate credential was stored"
    );
    assert!(!native_entry(&duplicate.0)?);
    assert!(!home.join(".native-enrollment").try_exists()?);
    assert!(native_entry(&installed.0)?);
    drop(duplicate);
    drop(_lock);

    // Abrupt termination leaves a durable intent. Reopening the home reconciles it.
    let pending = interrupted_enrollment(home)?;
    #[cfg(target_os = "linux")]
    {
        // A separate process cannot reuse the original session's cached connection.
        let result = Command::new(env::current_exe()?)
            .args(["--ignored", "--exact", TEST])
            .env("MOOSE_TEST_OFFLINE_BUS_HOME", home)
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/nonexistent/mooseoft-test-bus",
            )
            .output()?;
        ensure!(
            result.status.success()
                && String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"),
            "offline cleanup did not fail safely"
        );
        assert!(home.join(".native-enrollment").try_exists()?);
        assert!(native_entry(&pending.0)?);
    }
    let restored_copy = tempfile::tempdir()?;
    std::fs::copy(
        home.join(".native-enrollment"),
        restored_copy.path().join(".native-enrollment"),
    )?;
    Profile::discover(restored_copy.path())?;
    assert!(native_entry(&pending.0)?);
    Profile::discover(home)?;
    assert!(!native_entry(&pending.0)?);
    assert!(native_entry(&installed.0)?);
    assert!(!home.join(".native-enrollment").try_exists()?);

    // Migration must finish cleanup in the original home before opening the copy.
    let pending = interrupted_enrollment(home)?;
    let destination = tempfile::tempdir()?;
    let migrated = destination.path().join("encrypter");
    mooseoft_platform::migrate_home(home, &migrated, enrollment::reconcile_legacy)?;
    assert!(!native_entry(&pending.0)?);
    assert!(native_entry(&installed.0)?);
    assert!(!home.join(".native-enrollment").try_exists()?);
    let current = Profile::select(&migrated, None)?;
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
    assert!(plain == b"receipt");
    drop(installed);
    assert!(!native_entry(&current.card)?);
    Ok(())
}
