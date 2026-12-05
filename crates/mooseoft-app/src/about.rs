//! Public build details embedded in both clients.
use std::fmt::Write;

pub const BUILD_NUMBER: &str = env!("MOOSEOFT_BUILD_NUMBER");
pub const BUILD_DETAILS: &[(&str, &str)] = &[
    ("Source revision", env!("MOOSEOFT_REVISION")),
    ("Target", env!("MOOSEOFT_TARGET")),
    ("Profile", env!("MOOSEOFT_PROFILE")),
    ("Compiler", env!("MOOSEOFT_COMPILER")),
];

pub struct Library {
    pub name: &'static str,
    pub version: &'static str,
    pub checksum: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/libraries.rs"));

pub fn report(client: &str, version: &str) -> String {
    let mut report = format!("Mooseoft Encrypter {client}\n");
    for (label, value) in [("Version", version), ("Build", BUILD_NUMBER)]
        .iter()
        .chain(BUILD_DETAILS)
    {
        writeln!(report, "{label:<16} {value}").unwrap();
    }
    writeln!(report, "\nMooseoft core · build {BUILD_NUMBER}").unwrap();
    for (name, version) in CORE_COMPONENTS {
        writeln!(report, "  {name:<20} {version}").unwrap();
    }
    writeln!(report, "\nCore libraries · version and package SHA-256").unwrap();
    for lib in LIBRARIES {
        writeln!(
            report,
            "  {:<20} {:<9} {}",
            lib.name, lib.version, lib.checksum
        )
        .unwrap();
    }
    report
}
