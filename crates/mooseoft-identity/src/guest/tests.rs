use super::*;
use crate::{digest, recipient::Identity};
use serde_json::Value;

#[test]
fn public_vectors_match_text_qr_reference_wrap_and_binding() -> Result<()> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/packages/guest-v1");
    let index: Value = serde_json::from_slice(&std::fs::read(dir.join("vectors.json"))?)?;
    let salt = hex::decode(index["salt"].as_str().unwrap())?;
    for case in index["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let fields = &case["fields"];
        let seed = |label: &str| -> [u8; 32] {
            Sha256::new()
                .chain_update(b"Mooseoft guest v1 public test fixture\0")
                .chain_update(&salt)
                .chain_update(format!("{label}/{id}"))
                .finalize()
                .into()
        };
        let wire = std::fs::read(dir.join(format!("{id}.mguest")))?;
        let context = wire[..26].try_into()?;
        let key = GuestKey(Zeroizing::new(seed("guest")));
        let grouped = key.text();
        let compact = format!("MG1-{}", grouped.as_str()[4..].replace('-', ""));
        assert!(digest(grouped.as_str().as_bytes()) == fields["text_sha256"]);
        assert!(digest(compact.as_bytes()) == fields["compact_sha256"]);
        assert!(reference(wire[10..26].try_into()?) == fields["reference"]);
        assert!(GuestKey::parse_qr(compact.as_bytes()).is_err());
        for parsed in [
            GuestKey::parse_text(&compact)?,
            GuestKey::parse_text(grouped.as_str())?,
            GuestKey::parse_qr(grouped.as_str().as_bytes())?,
        ] {
            let opened = parsed.open(context, wire[26..86].try_into()?)?;
            assert!(*opened.file_key == seed("file"));
            assert!(opened.binding.matches(&key.derive(context, ROLE)[..]));
        }
        let wrong = GuestKey(Zeroizing::new(seed("wrong")));
        assert!(wrong.open(context, wire[26..86].try_into()?).is_err());
    }
    Ok(())
}

#[test]
fn strict_shapes_and_nonrevealing_errors() {
    // Use fixed mutations. A random typo can occasionally pass a short checksum.
    let text = GuestKey(Zeroizing::new([3; 32])).text();
    let valid = text.as_str();
    for bad in [
        String::new(),
        valid[..72].into(),
        valid.to_lowercase(),
        valid.replacen('-', " ", 2),
        valid.replacen("MG1-", "MG2-", 1),
        format!("{valid}\n"),
        format!("{}=", &valid[..72]),
        "X".repeat(100_000),
        "abandon ".repeat(24),
        "https://example.test/".into(),
    ] {
        assert!(GuestKey::parse_text(&bad).is_err());
        assert!(GuestKey::parse_qr(bad.as_bytes()).is_err());
    }
    for i in 0..valid.len() {
        let mut bad = valid.as_bytes().to_vec();
        bad[i] = if bad[i] == b'A' { b'B' } else { b'A' };
        assert!(GuestKey::parse_qr(&bad).is_err_and(|e| e.to_string() == "invalid guest key"));
        bad[i] = 0xff;
        assert!(GuestKey::parse_qr(&bad).is_err());
    }
}

#[test]
fn fresh_pairs_and_context_separation() -> Result<()> {
    let context = [1; 26];
    let a = GuestKey::create(&context)?;
    let b = GuestKey::create(&context)?;
    assert!(a.key.0 != b.key.0 && a.opening.file_key != b.opening.file_key);
    assert!(a.key.0 != a.opening.file_key);
    assert!(a.key.open(&context, &b.wrap).is_err());
    let mut changed = context;
    changed[9] ^= 2;
    assert!(a.key.open(&changed, &a.wrap).is_err());
    let mut wrap = a.wrap;
    wrap[0] ^= 1;
    assert!(a.key.open(&context, &wrap).is_err());
    let identity = Identity::from_seed(&[4; 32]);
    let slot = identity
        .to_public()
        .wrap_guest(&a.opening.file_key, &context, 0)?;
    check_slot(&slot)?;
    assert!(identity.unwrap(&slot).is_none());
    assert!(identity.unwrap_guest(&slot, &context, 1).is_none());
    assert!(identity.unwrap_guest(&slot, &changed, 0).is_none());
    assert!(
        identity
            .unwrap_guest(&slot, &context, 0)
            .is_some_and(|k| k == a.opening.file_key)
    );
    let mut bad = slot;
    bad[1569..1665].fill(0);
    assert!(check_slot(&bad).is_err());
    assert!(check_slot(&bad[..40]).is_err());
    Ok(())
}

#[test]
fn generation_failure_propagates_even_after_partial_fill() {
    assert!(
        GuestKey::create_with(&[1; 26], |bytes| {
            bytes[..38].fill(1);
            Err(rand::rngs::SysError::UNSUPPORTED)
        })
        .is_err_and(|e| e.is::<rand::rngs::SysError>())
    );
}
