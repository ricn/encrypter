//! Public HPKE working group example. The sender's info and AAD differ from Mooseoft.
use anyhow::{Context, Result, ensure};
use hpke::{
    Deserializable, Kem, OpModeR, Serializable, aead::AesGcm256, kdf::HkdfSha384,
    kem::MlKem1024P384 as Hybrid,
};
use mooseoft_identity::{digest, recipient::Identity};
use serde_json::Value;

#[test]
#[ignore = "requires the digest-pinned draft-04 vectors"]
fn draft_four_base_receiver() -> Result<()> {
    let path =
        std::env::var_os("MOOSEOFT_HPKE_VECTORS").context("provide the draft-04 vector file")?;
    let data = std::fs::read(path)?;
    ensure!(
        digest(&data) == "ba1f90672903e0df25610a1eef84b5f157e44d34849c0a72a2f9b164f3213888",
        "incorrect vector file"
    );
    let vectors: Vec<Value> = serde_json::from_slice(&data)?;
    let matches: Vec<_> = vectors
        .iter()
        .filter(|v| v["mode"] == 0 && v["kem_id"] == 81 && v["kdf_id"] == 2 && v["aead_id"] == 2)
        .collect();
    let [v] = matches.as_slice() else {
        anyhow::bail!("expected exactly one matching suite")
    };
    let bytes =
        |x: &Value| -> Result<_> { Ok(hex::decode(x.as_str().context("missing vector field")?)?) };
    let seed: [u8; 32] = bytes(&v["skRm"])?.as_slice().try_into()?;
    let public = bytes(&v["pkRm"])?;
    assert!(Identity::from_seed(&seed).to_public().bytes() == public);
    let (sk, pk) = Hybrid::derive_keypair(&bytes(&v["ikmR"])?);
    assert!(sk.to_bytes().as_slice() == seed && pk.to_bytes().as_slice() == public);
    let enc = <Hybrid as Kem>::EncappedKey::from_bytes(&bytes(&v["enc"])?)?;
    let shared = Hybrid::decap(&sk, None, &enc)?;
    assert!(shared.0.as_slice() == bytes(&v["shared_secret"])?);
    let mut receiver = hpke::setup_receiver::<AesGcm256, HkdfSha384, Hybrid>(
        &OpModeR::Base,
        &sk,
        &enc,
        &bytes(&v["info"])?,
    )?;
    let cases = v["encryptions"].as_array().context("missing encryptions")?;
    assert_eq!(cases.len(), 10);
    for case in cases {
        assert!(receiver.open(&bytes(&case["ct"])?, &bytes(&case["aad"])?)? == bytes(&case["pt"])?);
    }
    Ok(())
}
