use std::process::Command;

#[test]
fn bare_command_shows_examples_without_opening_a_profile() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("unused");
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mooseoft"))
            .env("MOOSEOFT_HOME", &home)
            .env("NO_COLOR", "1")
            .args(args)
            .output()
            .unwrap()
    };

    let welcome = cli(&[]);
    assert!(welcome.status.success() && welcome.stderr.is_empty());
    let help = String::from_utf8(welcome.stdout).unwrap();
    assert!(help.contains("mooseoft encrypt report.pdf --to Bob"));
    assert!(!help.contains('\x1b'));

    let incomplete = cli(&["encrypt"]);
    assert_eq!(incomplete.status.code(), Some(2));
    assert!(incomplete.stdout.is_empty() && !incomplete.stderr.is_empty());
    assert!(!home.exists());
}
