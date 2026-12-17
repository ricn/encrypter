use anyhow::Result;
use mooseoft_platform::Protected;
use secrecy::SecretString;

#[test]
fn retained_v1_credentials_open_with_the_original_settings() -> Result<()> {
    // Independent synthetic record. Never regenerate it with the current writer.
    let vault: Protected =
        serde_json::from_slice(include_bytes!("../../../testdata/identity/vault-v1.json"))?;
    let id = "fixture/generation";
    let pass = || Some(SecretString::from("disposable test vault"));
    assert!(matches!(vault, Protected::Aes256VaultV1(_)));
    assert!(vault.open(id, Some(SecretString::from("wrong"))).is_err());
    assert!(vault.open("fixture/other", pass()).is_err());
    assert!(vault.open(id, pass())?.as_slice() == b"synthetic device record");
    Ok(())
}

#[test]
fn interrupted_profile_update_keeps_the_installed_vault_usable() -> Result<()> {
    use mooseoft_app::{Destination, Profile, ReaderIdentity, Recovery, new_phrase};

    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let owner = Recovery::derive(&new_phrase()?)?;
    let pass = || Some(SecretString::from("disposable test vault"));
    let profile = Profile::create(&home, "Owner", &owner, pass())?;
    let policy = profile.issue_company_policy(&owner, None, 1)?;
    let mut archive = Vec::new();
    profile.encrypt(
        &profile.unlock(pass())?,
        &b"example"[..],
        Destination::Stream(&mut archive),
        "example",
        &[],
        false,
    )?;
    drop(profile);

    // Reconstruct the state left by a process that exited during a staged write.
    let orphan = home.join(".mooseoft-0123456789abcdef0123456789abcdef");
    mooseoft_platform::create_state(&orphan, b"{")?;
    let mut profile = Profile::load(&home, &owner.fingerprint())?;
    assert!(profile.company_policy().is_none());
    profile.install_company_policy(&policy, &owner.fingerprint())?;
    drop(profile);
    let reopened = Profile::load(&home, &owner.fingerprint())?;
    assert_eq!(reopened.company_policy().unwrap().revision, 1);
    let device = reopened.unlock(pass())?;
    reopened.introduction(&device)?;
    let mut bytes = Vec::new();
    ReaderIdentity::daily(&reopened, &device)?.decrypt(
        archive.as_slice(),
        Destination::Stream(&mut bytes),
        |_| Ok(()),
    )?;
    assert!(bytes == b"example");
    Ok(())
}
