use anyhow::Result;
use mooseoft_app::{Profile, Recovery, new_phrase};
use std::process::Command;

#[test]
fn policy_show_tracks_the_locally_verified_device_across_replacement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let pass = || Some("disposable vault".into());
    let owner = Recovery::derive(&new_phrase()?)?;
    let original = dir.path().join("old");
    let mut old = Profile::create(&original, "Recovery", &owner, pass())?;
    let new = Profile::create_replacement(
        &dir.path().join("new"),
        "Recovery",
        &owner,
        pass(),
        Some(old.card.head()),
    )?;
    let home = dir.path().join("work");
    let mut work = Profile::create(&home, "Work", &Recovery::derive(&new_phrase()?)?, pass())?;
    let show = |home: &std::path::Path| -> Result<String> {
        let output = Command::new(env!("CARGO_BIN_EXE_mooseoft"))
            .arg("--home")
            .arg(home)
            .args(["policy", "show"])
            .output()?;
        assert!(output.status.success());
        Ok(String::from_utf8(output.stdout)?)
    };

    old.install_company_policy(
        &owner.sign_company_policy(&old.card, 1)?,
        &owner.fingerprint(),
    )?;
    assert!(show(&original)?.contains(&format!(
        "Recovery device code (this profile)  {}",
        old.card.head()
    )));

    work.import(&old.introduction(&old.unlock(pass())?)?, None)?;
    work.confirm_device("Recovery", old.card.head())?;
    for (revision, recipient) in [(1, &old), (2, &new)] {
        let policy = owner.sign_company_policy(&recipient.card, revision)?;
        work.install_company_policy(&policy, &owner.fingerprint())?;
        let status = show(&home)?;
        assert!(status.contains(&format!("Revision  {revision}")));
        assert!(status.contains(&format!(
            "Locally verified recovery device code  {}",
            old.card.head()
        )));
        assert!(status.contains("Renew card and device confirmation before"));
    }

    work.import(&new.introduction(&new.unlock(pass())?)?, None)?;
    let pending = show(&home)?;
    assert!(pending.contains("Recovery contact needs attention"));
    assert!(pending.contains(&format!(
        "mooseoft contact verify -- {}",
        owner.fingerprint()
    )));
    assert!(!pending.contains(old.card.head()) && !pending.contains(new.card.head()));

    work.confirm_device("Recovery", new.card.head())?;
    let confirmed = show(&home)?;
    assert!(confirmed.contains("Revision  2"));
    assert!(confirmed.contains(&format!(
        "Locally verified recovery device code  {}",
        new.card.head()
    )));
    assert!(!confirmed.contains(old.card.head()));
    std::fs::remove_file(work.path().with_extension("contacts"))?;
    let missing = show(&home)?;
    assert!(missing.contains("import and verify"));
    assert!(!missing.contains("Locally verified"));
    Ok(())
}
