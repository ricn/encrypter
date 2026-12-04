use super::*;
use aws_lc_rs::{hkdf, rand, signature};
use mooseoft_identity::signed;
use std::{cell::Cell, env, os::unix::process::ExitStatusExt, process::Command};

const WORKER_HOME: &str = "MOOSE_NATIVE_UPGRADE_TEST_HOME";
const WORKER_PHASE: &str = "MOOSE_NATIVE_UPGRADE_TEST_PHASE";
const TEST: &str = "profile::native_tests::native_store_upgrade";
const MESSAGE: &[u8] = b"Signed with the upgraded native device";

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
            .expect("signal the disposable upgrade worker");
        panic!("upgrade worker survived SIGKILL");
    }
}

fn fixture_words() -> Result<String> {
    let vector: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../testdata/identity/recovery-v1.json"
    ))?;
    Ok(vector["mnemonic"].as_str().unwrap().into())
}

struct Installation {
    home: tempfile::TempDir,
    old: Card,
}

impl Installation {
    fn new() -> Result<Self> {
        let home = tempfile::tempdir()?;
        let mut stored: Stored = PROFILE_V1.decode(include_bytes!(
            "../../../../testdata/identity/legacy-v1.profile"
        ))?;
        let original = Card::verify(&hex::decode(&stored.evidence)?)?;
        let credentials = stored
            .credentials
            .open(&store_id(&original), Some("public fixture".into()))?;

        // Give the public legacy fixture a fresh, root-signed generation for each run.
        // This keeps both account names unique in the real user's native store.
        let mut state = original.state().clone();
        let mut generation = [0; 16];
        rand::fill(&mut generation)?;
        state.generation = hex::encode(generation);
        let seed = parse_phrase(&fixture_words()?)?.to_seed_normalized("");
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"Mooseoft Encrypter identity v1");
        let mut root_seed = [0; 32];
        salt.extract(&seed)
            .expand(&[b"root-signing-ml-dsa-87"], hkdf::HKDF_SHA256)?
            .fill(&mut root_seed)?;
        let signer = signature::PqdsaKeyPair::from_seed(&signature::ML_DSA_87_SIGNING, &root_seed)?;
        let evidence = signed::sign(&state, &signer)?;
        let old = Card::verify(&evidence)?;
        let account = store_id(&old);
        ensure!(
            !Protected::system_entry_exists(&account)?,
            "test account already exists"
        );
        let installation = Self { home, old };
        stored.evidence = hex::encode(evidence);
        stored.credentials = Protected::seal(&account, &credentials, None)?;
        let path = profile_path(installation.home.path(), installation.old.fingerprint());
        mooseoft_platform::replace_state(&path, &PROFILE_V1.encode(&stored)?)?;
        Ok(installation)
    }

    fn cleanup(&self) -> Result<()> {
        if let Some(new) = Profile::find(self.home.path(), self.old.fingerprint())?
            && new.is_own_predecessor(&self.old)?
        {
            Protected::remove_system_entry(&store_id(&new.card))?;
        }
        Protected::remove_system_entry(&store_id(&self.old))
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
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

fn worker(home: &Path, phase: &str) -> Result<()> {
    let profile = Profile::select(home, None)?;
    if phase == "resume" {
        let device = profile.unlock(None)?;
        profile.encrypt(
            &device,
            MESSAGE,
            Destination::File(&home.join("signed.moose")),
            "receipt",
            &[],
            false,
        )?;
        return Ok(());
    }
    INTERRUPT.set(match phase {
        "after native seal" => Some("after native seal"),
        "before removal" => Some("before removal"),
        "after removal" => Some("after removal"),
        "uninterrupted" => None,
        _ => anyhow::bail!("unknown test phase"),
    });
    profile.upgrade_encryption("Upgraded", &Recovery::from_paper(&fixture_words()?)?, None)?;
    Ok(())
}

fn run_worker(home: &Path, phase: &str) -> Result<std::process::ExitStatus> {
    Ok(Command::new(env::current_exe()?)
        .args(["--ignored", "--exact", TEST, "--nocapture"])
        .env(WORKER_HOME, home)
        .env(WORKER_PHASE, phase)
        .status()?)
}

#[test]
#[ignore = "uses the real macOS Keychain or an unlocked Linux Secret Service"]
fn native_store_upgrade() -> Result<()> {
    if let Some(home) = env::var_os(WORKER_HOME) {
        return worker(Path::new(&home), &env::var(WORKER_PHASE)?);
    }
    for phase in ["uninterrupted", "before removal", "after removal"] {
        let installation = Installation::new()?;
        let home = installation.home.path();
        assert!(native_entry(&installation.old)?);
        let status = run_worker(home, phase)?;
        let new = Profile::select(home, None)?;
        assert!(new.is_own_predecessor(&installation.old)?);
        assert_ne!(
            new.card.signing_device_id(),
            installation.old.signing_device_id()
        );
        assert_ne!(
            new.card.state().generation,
            installation.old.state().generation
        );
        assert_eq!(new.card.state().reading, installation.old.state().reading);
        assert!(native_entry(&new.card)?);
        if phase == "uninterrupted" {
            assert!(status.success());
            assert!(matches!(
                new.system_retirement,
                Some(SystemRetirement::Complete)
            ));
        } else {
            assert_eq!(status.signal(), Some(9), "{phase}");
            assert!(matches!(
                new.system_retirement,
                Some(SystemRetirement::Pending(_))
            ));
        }
        assert_eq!(
            native_entry(&installation.old)?,
            phase == "before removal",
            "{phase}"
        );
        ensure!(run_worker(home, "resume")?.success(), "resume failed");
        let current = Profile::select(home, None)?;
        assert!(matches!(
            current.system_retirement,
            Some(SystemRetirement::Complete)
        ));
        assert!(!native_entry(&installation.old)?);
        assert!(native_entry(&current.card)?);
        let device = current.unlock(None)?;
        let mut plain = Vec::new();
        let report = ReaderIdentity::daily(&current, &device)?.decrypt(
            File::open(home.join("signed.moose"))?,
            Destination::Stream(&mut plain),
            Report::require_verified,
        )?;
        assert_eq!(report.head, current.card.head());
        assert_eq!(report.envelope, EnvelopeSuite::MlKem1024P384Aes256);
        assert_eq!(plain, MESSAGE);
        let old = installation.old.clone();
        drop(installation);
        assert!(!native_entry(&old)?);
        assert!(!native_entry(&current.card)?);
        eprintln!(
            "{phase}: old credential absent, new device signed and decrypted, test entries removed"
        );
    }
    Ok(())
}

#[test]
#[ignore = "uses the real macOS Keychain or an unlocked Linux Secret Service"]
fn unpublished_native_enrollments_are_reconciled() -> Result<()> {
    let installation = Installation::new()?;
    let home = installation.home.path();
    // An ordinary no-clobber publication failure must remove only the new entry.
    let owner = Recovery::from_paper(&fixture_words()?)?;
    let (device, card) = Device::enroll(&owner, "Duplicate")?;
    let _lock = lock_profile_home(home)?;
    assert!(Profile::install(home, device, card.clone(), None, None, None, None).is_err());
    assert!(!native_entry(&card)?);
    assert!(native_entry(&installation.old)?);
    drop(_lock);

    // Abrupt termination leaves a durable intent. Reopening the home reconciles it.
    assert_eq!(run_worker(home, "after native seal")?.signal(), Some(9));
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
    assert!(native_entry(&installation.old)?);
    assert!(!home.join(".native-enrollment").try_exists()?);
    Ok(())
}
