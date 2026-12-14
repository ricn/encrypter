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
