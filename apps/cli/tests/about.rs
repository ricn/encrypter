use std::process::Command;

#[test]
fn about_works_without_a_profile_and_reports_locked_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("unused");
    let result = Command::new(env!("CARGO_BIN_EXE_mooseoft"))
        .env("MOOSEOFT_HOME", &home)
        .arg("about")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert!(!home.exists());
    let report = String::from_utf8(result.stdout).unwrap();
    assert_eq!(
        report,
        mooseoft_app::about::report("CLI", env!("CARGO_PKG_VERSION"))
    );
    assert!(report.contains("mooseoft-identity"));
    let hpke = report
        .lines()
        .map(str::split_whitespace)
        .find(|fields| fields.clone().next() == Some("hpke"))
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(hpke.len(), 3);
    assert!(hpke[2].len() == 64 && hpke[2].bytes().all(|b| b.is_ascii_hexdigit()));
}
