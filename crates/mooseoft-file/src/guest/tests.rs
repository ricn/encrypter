use super::writer::write_content;
use super::*;
use mooseoft_identity::{Device, Recovery, new_phrase};
use std::io::{self, Write};

#[test]
fn portable_profile_agrees_with_published_tables() -> Result<()> {
    let rules: serde_json::Value =
        serde_json::from_str(include_str!("../../../../testdata/guest/inputs-v1.json"))?;
    assert_eq!(rules["blocked_suffixes"], serde_json::json!(SUFFIXES));
    assert_eq!(
        rules["blocked_prefix_hex"],
        serde_json::json!(PREFIXES.iter().map(hex::encode).collect::<Vec<_>>())
    );
    for case in rules["files"].as_array().unwrap() {
        let bytes = hex::decode(case[2].as_str().unwrap())?;
        let source = check_file(case[0].as_str().unwrap(), &bytes);
        let signed = check_file(case[1].as_str().unwrap(), &bytes);
        assert_eq!(signed.is_ok(), case[3] != "portable");
        assert_eq!(signed.is_ok() && source.is_ok(), case[3] == "allow");
    }
    Ok(())
}

#[test]
fn limits_cover_every_permitted_file_without_reserving_the_maximum() {
    // The largest header and both signed records at their ceilings, from the specification.
    let largest = |length: usize| {
        let inner = INNER.len() + length + 4 * length.div_ceil(FRAME) + 4 + 2 * (4 + 65_536);
        let segments = (inner + HEADER).div_ceil(4080);
        FIXED + 4 * WRAP_BYTES + HEADER + inner + 16 * segments
    };
    assert_eq!(MAX_FILE, 32 * 1024 * 1024);
    assert_eq!(largest(MAX_FILE), 33_826_662);
    for length in [0, 1, FRAME, FRAME + 1, MAX_FILE - 1, MAX_FILE] {
        let bound = max_wire(length as u64);
        assert!(largest(length) as u64 <= bound && bound <= MAX_WIRE as u64);
    }
    assert!(max_wire(14) < 2 * 1024 * 1024);
}

#[test]
fn supported_roles_and_boundaries_round_trip() -> Result<()> {
    let owner = Recovery::derive(&new_phrase()?)?;
    let (device, sender) = Device::enroll(&owner, "Writer")?;
    let company = Recovery::derive(&new_phrase()?)?;
    let (_, custodian) = Device::enroll(&company, "Custodian")?;
    for (retain, company_card) in [
        (false, None),
        (true, None),
        (false, Some(&custodian)),
        (true, Some(&custodian)),
        (false, Some(&sender)),
        (true, Some(&sender)),
    ] {
        let readers = Readers {
            sender: &sender,
            device: &device,
            retain,
            company: company_card,
        };
        let lengths: &[usize] = if retain && company_card.is_none() {
            &[
                0,
                1,
                4027,
                4028,
                4029,
                FRAME - 1,
                FRAME,
                FRAME + 1,
                MAX_FILE,
            ]
        } else {
            &[137]
        };
        for &len in lengths {
            let mut input = tempfile::tempfile()?;
            input.set_len(len as u64)?;
            let mut wire = vec![];
            let staged = stage_file(&mut input, "source.txt", "signed.txt", &readers, &mut wire)?;
            assert!(wire.len() <= MAX_WIRE);
            assert!(
                staged.reference == mooseoft_identity::guest::reference(wire[10..26].try_into()?)
            );
            let checked = verify(&wire, Credential::Guest(&staged.key))?;
            assert!(checked.name() == "signed.txt" && checked.length() == len);
            assert!(checked.stage.iter().all(|b| *b == 0));
            assert!(
                matches!(checked.evidence(),Evidence::Guest(b) if b.matches(checked.signed_binding()))
            );
            let code = |card: &Card| {
                (0..2)
                    .find_map(|i| {
                        checked
                            .native(i)
                            .filter(|r| r.matches(card))
                            .map(|r| r.roles)
                    })
                    .unwrap_or(0)
            };
            let same = company_card.is_some_and(|c| c.head() == sender.head());
            assert_eq!(code(&sender), u8::from(retain) | (u8::from(same) << 1));
            assert_eq!(
                code(&custodian),
                if company_card.is_some() && !same {
                    2
                } else {
                    0
                }
            );
            for (paper, included) in [
                (&owner, retain || same),
                (&company, company_card.is_some() && !same),
            ] {
                assert_eq!(
                    verify(
                        &wire,
                        Credential::Native(&paper.signed_reading, KeyKind::Paper)
                    )
                    .is_ok(),
                    included
                );
            }
        }
    }
    Ok(())
}

#[test]
fn failed_creation_yields_no_key() -> Result<()> {
    struct FailFlush;
    impl Write for FailFlush {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush"))
        }
    }
    let owner = Recovery::derive(&new_phrase()?)?;
    let (device, sender) = Device::enroll(&owner, "Writer")?;
    let (other, changed) = Device::enroll(&owner, "Other")?;
    let readers = Readers {
        device: &device,
        sender: &sender,
        retain: false,
        company: None,
    };
    let mut input = tempfile::tempfile()?;
    assert!(stage_file(&mut input, "file.exe", "file", &readers, io::sink()).is_err());
    assert!(stage_file(&mut input, "file", "file.sh", &readers, io::sink()).is_err());
    assert!(
        stage_file(
            &mut input,
            "a",
            "a",
            &Readers {
                company: Some(&changed),
                ..readers
            },
            io::sink()
        )
        .is_err()
    );
    assert!(
        stage_file(
            &mut input,
            "a",
            "a",
            &Readers {
                device: &other,
                ..readers
            },
            io::sink()
        )
        .is_err()
    );
    assert!(stage_file(&mut input, "a", "a", &readers, FailFlush).is_err());
    let mut partial = vec![0; 1000];
    assert!(stage_file(&mut input, "a", "a", &readers, partial.as_mut_slice()).is_err());
    input.write_all(b"#!")?;
    assert!(stage_file(&mut input, "a", "a", &readers, io::sink()).is_err());
    input.set_len(MAX_FILE as u64 + 1)?;
    assert!(stage_file(&mut input, "a", "a", &readers, io::sink()).is_err());
    for reported in [2, 4] {
        assert!(write_content(&mut &b"abc"[..], reported, &mut io::sink()).is_err());
    }
    Ok(())
}

#[test]
fn malformed_headers_and_ciphertext_never_return_a_stage() -> Result<()> {
    let owner = Recovery::derive(&new_phrase()?)?;
    let (device, sender) = Device::enroll(&owner, "Writer")?;
    let readers = Readers {
        device: &device,
        sender: &sender,
        retain: true,
        company: None,
    };
    let mut input = tempfile::tempfile()?;
    input.set_len(65537)?;
    let mut wire = vec![];
    let staged = stage_file(&mut input, "a", "a", &readers, &mut wire)?;
    let refused = |bytes: &[u8]| verify(bytes, Credential::Guest(&staged.key)).err();
    assert_eq!(refused(b"MOOSECTbad"), Some(Refused::SignedArchive));
    assert_eq!(refused(&vec![0; MAX_WIRE + 1]), Some(Refused::Size));
    for n in [
        0,
        7,
        9,
        10,
        26,
        85,
        FIXED,
        FIXED + 2 * WRAP_BYTES,
        FIXED + 2 * WRAP_BYTES + HEADER,
        wire.len() - 1,
    ] {
        assert!(refused(&wire[..n]).is_some());
    }
    let mut bad = wire.clone();
    bad.push(0);
    assert_eq!(refused(&bad), Some(Refused::Integrity));
    bad.pop();
    for at in (0..wire.len()).step_by(1013).chain([
        7,
        8,
        9,
        26,
        38,
        86,
        86 + 1568,
        FIXED + 2 * WRAP_BYTES,
        wire.len() - 1,
    ]) {
        bad[at] ^= 1;
        assert!(refused(&bad).is_some());
        bad[at] ^= 1;
    }
    bad.copy_within(FIXED..FIXED + WRAP_BYTES, FIXED + WRAP_BYTES);
    assert_eq!(refused(&bad), Some(Refused::Integrity));
    Ok(())
}

#[test]
fn signed_but_invalid_contents_or_evidence_are_rejected() -> Result<()> {
    use crate::package::write_block;
    use mooseoft_identity::signed;
    let owner = Recovery::derive(&new_phrase()?)?;
    let (device, sender) = Device::enroll(&owner, "Writer")?;
    let readers = Readers {
        device: &device,
        sender: &sender,
        retain: false,
        company: None,
    };
    let mut input = tempfile::tempfile()?;
    input.write_all(b"ok")?;
    let mut wire = Vec::new();
    let staged = stage_file(&mut input, "a", "a", &readers, &mut wire)?;
    let (header, _) = Header::parse(&wire)?;
    let package = verify(&wire, Credential::Guest(&staged.key))?;
    let original = signed::encode(&package.manifest)?;
    let signer = device.signer()?;
    // Feed the authenticated inner parser directly, with valid new signatures
    // where needed. Keep the same package and exact header commitment.
    let check = |content: &[u8], record: &[u8], member: &[u8], extra: &[u8]| -> Result<()> {
        let mut inner = INNER.to_vec();
        write_block(&mut inner, content)?;
        write_block(&mut inner, &[])?;
        write_block(&mut inner, record)?;
        write_block(&mut inner, member)?;
        inner.extend_from_slice(extra);
        read_package(inner.as_slice(), MAX_FILE, &header).map(|_| ())
    };
    let valid = signed::sign(&package.manifest, &signer)?;
    check(b"ok", &valid, sender.evidence(), &[])?;
    assert!(check(b"ok", &valid, sender.evidence(), &[0]).is_err());
    let mut invalid = valid.clone();
    *invalid.last_mut().unwrap() ^= 1;
    assert!(check(b"ok", &invalid, sender.evidence(), &[]).is_err());
    let mut member = sender.evidence().to_vec();
    *member.last_mut().unwrap() ^= 1;
    assert!(check(b"ok", &valid, &member, &[]).is_err());
    for (field, reason) in [
        ("type", "invalid guest manifest type"),
        ("sender", "invalid guest signer"),
        ("head", "invalid guest signer"),
        ("device", "invalid guest signer"),
        ("length", "guest content mismatch"),
        ("hash", "guest content mismatch"),
        ("suffix", "excluded guest file type"),
        ("prefix", "excluded guest file prefix"),
        ("path", "unsafe display basename"),
    ] {
        let mut m: Manifest = signed::decode(&original)?;
        let mut data = b"ok";
        match field {
            "type" => m.kind = "mooseoft.collection.tar.mlkem1024.v1".into(),
            "sender" => m.root = digest(b"another root"),
            "head" => m.head = digest(b"another head"),
            "device" => m.device = digest(b"another device"),
            "length" => m.length += 1,
            "hash" => m.hash = digest(b"other"),
            "suffix" => m.name = "sample.exE".into(),
            "prefix" => {
                data = b"MZ";
                m.hash = digest(data);
            }
            "path" => m.name = "../bad".into(),
            _ => unreachable!(),
        }
        let record = signed::sign(&m, &signer)?;
        assert_eq!(
            check(data, &record, sender.evidence(), &[])
                .unwrap_err()
                .to_string(),
            reason
        );
    }
    let deep = signed::sign(&(KIND, vec![vec![vec![0u8]]]), &signer)?;
    assert_eq!(
        check(b"ok", &deep, sender.evidence(), &[])
            .unwrap_err()
            .to_string(),
        "unsupported guest record shape"
    );
    assert!(Card::verify_guest_membership(&deep).is_err());
    for (length, next) in [(1, 1), (FRAME, FRAME + 1), (FRAME, 1)] {
        let mut inner = INNER.to_vec();
        write_block(&mut inner, &vec![0; length])?;
        inner.extend_from_slice(&(next as u32).to_be_bytes());
        let err = read_package(inner.as_slice(), FRAME, &header)
            .err()
            .unwrap();
        assert!(matches!(
            err.to_string().as_str(),
            "invalid guest frame" | "package block exceeds limit" | "guest staging limit exceeded"
        ));
    }
    Ok(())
}

#[test]
fn native_opening_must_be_unique_and_audience_must_be_consistent() -> Result<()> {
    let owner = Recovery::derive(&new_phrase()?)?;
    let (_, sender) = Device::enroll(&owner, "Writer")?;
    let (_, other) = Device::enroll(&Recovery::derive(&new_phrase()?)?, "Other")?;
    let mut context = [0; 26];
    context[..9].copy_from_slice(MAGIC);
    context[9] = 2;
    let mut wire = context.to_vec();
    wire.extend_from_slice(&[0; 60]);
    for i in 0..2 {
        wire.extend_from_slice(
            &owner
                .signed_reading
                .to_public()
                .wrap_guest(&[1; 32], &context, i)?,
        );
    }
    wire.push(40);
    wire.extend_from_slice(&[0; 60]);
    assert!(matches!(
        verify(
            &wire,
            Credential::Native(&owner.signed_reading, KeyKind::Paper)
        ),
        Err(Refused::Opening)
    ));

    let guest = || Role::Guest(0, [0; 32]);
    let retained = || Role::Native(Native::new(&sender, 1));
    let company = || Role::Native(Native::new(&other, 2));
    let mut different = Native::new(&sender, 2);
    different.head = digest(b"other");
    for roles in [
        vec![guest(), guest()],
        vec![guest(), Role::Native(different)],
        vec![guest(), company(), company()],
        vec![guest(), Role::Native(Native::new(&sender, 0))],
        vec![guest(), Role::Native(Native::new(&sender, 4))],
        vec![guest(), retained(), Role::Native(Native::new(&sender, 2))],
        if sender.fingerprint() < other.fingerprint() {
            vec![guest(), company(), retained()]
        } else {
            vec![guest(), retained(), company()]
        },
    ] {
        assert!(check_audience(&roles, (roles.len() - 1) * 2, &sender).is_err());
    }
    assert!(check_audience(&[guest(), retained()], 0, &sender).is_err());
    Ok(())
}
