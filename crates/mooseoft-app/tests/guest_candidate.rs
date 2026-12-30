#![cfg(feature = "guest-candidate")]
//! Compare the externally produced decisions, including the refusal phase.
use anyhow::Result;
use mooseoft_app::{
    Card, Device, Recovery,
    guest::{self, Refused},
};
use mooseoft_identity::{Credentials, digest, guest::GuestKey};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Person {
    card: Card,
    device: Device,
    paper: Recovery,
}

fn person(dir: &Path, salt: &[u8], name: &str, phrase: &str) -> Result<Person> {
    let seed = |purpose: &str| {
        hex::decode(digest(
            &[
                b"Mooseoft guest v1 public test fixture\0".as_slice(),
                salt,
                format!("{name}/{purpose}").as_bytes(),
            ]
            .concat(),
        ))
        .unwrap()
    };
    let card = Card::verify(&fs::read(dir.join(format!("{name}.cose")))?)?;
    let credentials: Credentials = serde_json::from_value(json!({
        "signed_reading": seed("daily"), "signing": seed("signing"),
        "management": seed("management"), "endpoint": seed("endpoint")
    }))?;
    let device = credentials.open(&card)?;
    Ok(Person {
        card,
        device,
        paper: Recovery::from_paper(phrase)?,
    })
}

fn phase<T>(result: &Result<T, Refused>) -> &'static str {
    match result {
        Ok(_) => "review",
        Err(Refused::Opening) => "unwrap",
        Err(Refused::Role) => "role",
        Err(Refused::Integrity) => "integrity",
        Err(_) => "other",
    }
}

#[test]
fn six_paths_per_attachment() -> Result<()> {
    let dir = std::env::var_os("MOOSEOFT_GUEST_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/packages/guest-v1")
        });
    let index: Value = serde_json::from_slice(&fs::read(dir.join("vectors.json"))?)?;
    let salt = hex::decode(index["salt"].as_str().unwrap())?;
    let sender = person(
        &dir,
        &salt,
        "sender",
        &format!("{}art", "abandon ".repeat(23)),
    )?;
    let company = person(
        &dir,
        &salt,
        "company",
        &format!("{}vote", "zoo ".repeat(23)),
    )?;
    for case in index["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let mut wire = fs::read(dir.join(format!("{id}.mguest")))?;
        assert!(digest(&wire) == case["sha256"]);
        let expected = &case["expect"];
        for (person, name) in [(&sender, "sender"), (&company, "company")] {
            let daily = guest::verify_daily(&wire, &person.device, &person.card);
            let paper = guest::verify_paper(&wire, &person.paper, None);
            assert_eq!(
                phase(&daily),
                expected[format!("{name}-daily")],
                "{id} {name} daily"
            );
            assert_eq!(
                phase(&paper),
                expected[format!("{name}-paper")],
                "{id} {name} paper"
            );
            let local = guest::verify_paper(&wire, &person.paper, Some(&person.card));
            if id == "wrong-daily" && name == "company" {
                assert_eq!(phase(&local), "role");
                let (_, restored) = Device::enroll(&person.paper, "Restored")?;
                assert!(guest::verify_paper(&wire, &person.paper, Some(&restored)).is_ok());
            } else {
                assert_eq!(phase(&local), phase(&paper));
            }
        }
        let wrong = GuestKey::public_fixture(&salt, &format!("wrong/{id}"));
        assert_eq!(
            phase(&guest::review(&wire, &wrong)),
            expected["wrong-guest"]
        );
        let key = GuestKey::public_fixture(&salt, &format!("guest/{id}"));
        let checked = guest::review(&wire, &key);
        assert_eq!(phase(&checked), expected["guest"], "{id} guest");
        if let Ok(review) = checked {
            assert!(review.name() == case["name"]);
            assert!(review.signing_name() == "sender");
            assert!(review.length() as u64 == case["content_length"]);
            wire.fill(0);
            let stage = review.approve();
            assert!(digest(&stage) == case["content_sha256"]);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires the pinned Python interoperability environment"]
fn python_reads_rust_copies() -> Result<()> {
    use mooseoft_file::guest::{MAX_FILE, Readers, stage_file};
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("testdata/packages/guest-v1");
    let index: Value = serde_json::from_slice(&fs::read(dir.join("vectors.json"))?)?;
    let salt = hex::decode(index["salt"].as_str().unwrap())?;
    let sender = person(
        &dir,
        &salt,
        "sender",
        &format!("{}art", "abandon ".repeat(23)),
    )?;
    let company = Card::verify(&fs::read(dir.join("company.cose"))?)?;
    let mut child = Command::new("python3")
        .arg("-B")
        .arg(root.join("tests/guest/check_rust.py"))
        .stdin(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    let mut input = tempfile::tempfile()?;
    let pattern: Vec<_> = (0..=255u8).cycle().take(MAX_FILE).collect();
    input.write_all(&pattern)?;
    for (retain, custodian, length) in [
        (true, Some(&company), MAX_FILE),
        (false, Some(&company), 65537),
        (true, Some(&sender.card), 65536),
        (false, Some(&sender.card), 65535),
        (true, None, 4029),
        (false, None, 4028),
        (false, None, 4027),
        (false, None, 1),
        (false, None, 0),
    ] {
        input.set_len(length as u64)?;
        let readers = Readers {
            sender: &sender.card,
            device: &sender.device,
            retain,
            company: custodian,
        };
        let mut wire = vec![];
        let pair = stage_file(&mut input, "sample.bin", "sample.bin", &readers, &mut wire)?;
        let review = guest::review(&wire, &pair.key)?;
        assert!(review.approve().as_slice() == &pattern[..length]);
        // Pass synthetic pairs only through a private pipe. No arguments, logs or key files.
        pipe.write_all(&(wire.len() as u32).to_be_bytes())?;
        pipe.write_all(pair.key.text().as_str().as_bytes())?;
        pipe.write_all(pair.reference.as_bytes())?;
        pipe.write_all(&wire)?;
    }
    drop(pipe);
    assert!(child.wait()?.success());
    Ok(())
}

#[test]
fn credential_path_and_header_dispatch_are_final() -> Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/packages/guest-v1");
    let index: Value = serde_json::from_slice(&fs::read(dir.join("vectors.json"))?)?;
    let salt = hex::decode(index["salt"].as_str().unwrap())?;
    let mut sender = person(
        &dir,
        &salt,
        "sender",
        &format!("{}art", "abandon ".repeat(23)),
    )?;
    let company = person(
        &dir,
        &salt,
        "company",
        &format!("{}vote", "zoo ".repeat(23)),
    )?;
    let wire = fs::read(dir.join("retained-sender.mguest"))?;
    let key = GuestKey::public_fixture(&salt, "guest/guest-only");
    assert!(matches!(guest::review(&wire, &key), Err(Refused::Opening)));
    assert!(matches!(
        guest::review(b"MOOSECTbad", &key),
        Err(Refused::SignedArchive)
    ));
    assert!(matches!(
        guest::review(b"unrecognized", &key),
        Err(Refused::Unsupported)
    ));
    assert!(matches!(
        guest::review(&vec![0; mooseoft_file::guest::MAX_WIRE + 1], &key),
        Err(Refused::Size)
    ));
    assert_eq!(
        guest::verify_daily(&wire, &sender.device, &company.card),
        Err(Refused::Role)
    );
    assert_eq!(
        guest::verify_paper(&wire, &sender.paper, Some(&company.card)),
        Err(Refused::Role)
    );
    // The slot opens with this key, but it is a daily slot, never a paper role.
    sender.paper.signed_reading = sender.device.signed_reading();
    assert_eq!(
        guest::verify_paper(&wire, &sender.paper, None),
        Err(Refused::Role)
    );
    Ok(())
}
