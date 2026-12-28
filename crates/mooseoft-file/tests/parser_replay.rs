//! Bounded mutation tests using only the public v1 fixtures and synthetic data.
use anyhow::Result;
use mooseoft_file::{CollectionIndex, open_signed, verify_into_staging};
use mooseoft_identity::Recovery;
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::io::{Cursor, Read};
use tar::EntryType::{Directory, Fifo, Link, Symlink, XHeader};

const FILE: &[u8] = include_bytes!("../../../testdata/packages/signed-v1.moose");
const COLLECTION: &[u8] = include_bytes!("../../../testdata/packages/collection-v1.moose");

fn campaign(mut check: impl FnMut(&mut StdRng)) {
    let seed = std::env::var("MOOSEOFT_FUZZ_SEED")
        .map_or(0, |s| s.parse::<u64>().expect("expected a decimal seed"));
    let cases = std::env::var("MOOSEOFT_FUZZ_CASES")
        .map_or(64, |s| s.parse::<usize>().expect("expected a case count"));
    assert!((1..=4096).contains(&cases));
    eprintln!("seed={seed} cases={cases}");
    let mut rng = StdRng::seed_from_u64(seed);
    for _ in 0..cases {
        check(&mut rng);
    }
}

fn mutate(input: &[u8], rng: &mut StdRng) -> Vec<u8> {
    let mut bytes = input.to_vec();
    let at = rng.random_range(0..bytes.len());
    match rng.random_range(0..5) {
        0 => bytes.truncate(at),
        1 => bytes.push(rng.random()),
        2 => {
            bytes.remove(at);
        }
        3 => bytes.insert(at, rng.random()),
        _ => bytes[at] ^= 1 << rng.random_range(0..8),
    }
    bytes
}

fn public_reader() -> Result<Recovery> {
    Recovery::from_paper(&format!("{}art", "abandon ".repeat(23)))
}

fn open(bytes: &[u8], owner: &Recovery) -> Result<Vec<u8>> {
    // Constructing the reader only checks the header. Require authenticated EOF.
    let mut inner = Vec::new();
    open_signed(bytes, &owner.signed_reading)?.read_to_end(&mut inner)?;
    Ok(inner)
}

#[test]
fn envelope() -> Result<()> {
    let owner = public_reader()?;
    for bytes in [FILE, COLLECTION] {
        assert!(open(bytes, &owner).is_ok());
    }
    campaign(|rng| {
        let bytes = if rng.random_bool(0.5) {
            FILE
        } else {
            COLLECTION
        };
        assert!(open(&mutate(bytes, rng), &owner).is_err());
    });
    Ok(())
}

#[test]
fn package() -> Result<()> {
    let owner = public_reader()?;
    let file = open(FILE, &owner)?;
    let collection = open(COLLECTION, &owner)?;
    let mut tar = Vec::new();
    assert!(verify_into_staging(&collection[..], &mut tar)?.is_collection());
    let mut content = Vec::new();
    assert!(!verify_into_staging(&file[..], &mut content)?.is_collection());
    assert!(content == include_bytes!("../../../testdata/packages/message.txt"));
    // Both fixtures have one content frame after the eight-byte package header.
    let fixtures = [(&file, &content), (&collection, &tar)];
    for (original, body) in fixtures {
        assert!(original[8..12] == (body.len() as u32).to_be_bytes());
        assert!(original[12..12 + body.len()] == *body);
    }
    campaign(|rng| {
        let (original, body) = fixtures[rng.random_range(0..fixtures.len())];
        let changed = mutate(original, rng);
        assert!(verify_into_staging(&changed[..], std::io::sink()).is_err());

        // Splitting the content preserves its signed digest. Changing the final byte must fail.
        let mut reframed = original[..8].to_vec();
        for part in body.chunks(rng.random_range(1..body.len())) {
            reframed.extend_from_slice(&(part.len() as u32).to_be_bytes());
            reframed.extend_from_slice(part);
        }
        let last_byte = reframed.len() - 1;
        reframed.extend_from_slice(&original[12 + body.len()..]);
        let mut staged = Vec::new();
        assert!(verify_into_staging(&reframed[..], &mut staged).is_ok());
        assert!(staged == *body);
        reframed[last_byte] ^= 1;
        assert!(verify_into_staging(&reframed[..], std::io::sink()).is_err());
    });
    Ok(())
}

fn indexes_agree(bytes: &[u8]) -> bool {
    let len = bytes.len() as u64;
    let streaming = CollectionIndex::read(bytes, len);
    let seekable = CollectionIndex::read_seekable(Cursor::new(bytes), len);
    match (streaming, seekable) {
        (Ok(a), Ok(b)) => {
            assert_eq!(a.file_count(), b.file_count());
            assert_eq!(a.byte_length(), b.byte_length());
            assert_eq!(a.entries().len(), b.entries().len());
            for (a, b) in a.entries().iter().zip(b.entries()) {
                assert!(a.path() == b.path() && a.is_dir() == b.is_dir());
            }
            true
        }
        (Err(_), Err(_)) => false,
        _ => panic!("collection indexers disagree"),
    }
}

// Both indexers share validation. Check known outcomes with a correct checksum
// so that the header reaches the name and entry type checks.
fn check_member_header(tar: &[u8], rng: &mut StdRng) {
    let mut changed = tar.to_vec();
    let mut header = tar::Header::from_byte_slice(&tar[..512]).clone();
    let mut accepted = |header: &mut tar::Header| {
        header.set_cksum();
        changed[..512].copy_from_slice(header.as_bytes());
        indexes_agree(&changed)
    };

    let at = rng.random_range(0..header.path_bytes().len());
    header.as_old_mut().name[at] = b'?';
    assert!(!accepted(&mut header), "accepted a nonportable name");
    header.as_old_mut().name[at] = rng.random_range(b'a'..=b'z');
    assert!(accepted(&mut header), "rejected a portable name");

    // The fixture has a nonempty body, so a directory is also invalid here.
    let invalid = [Directory, Fifo, Link, Symlink, XHeader];
    let kind = invalid[rng.random_range(0..invalid.len())];
    header.set_entry_type(kind);
    assert!(!accepted(&mut header), "accepted entry type {kind:?}");
}

#[test]
fn collection() -> Result<()> {
    let inner = open(COLLECTION, &public_reader()?)?;
    let mut tar = Vec::new();
    assert!(verify_into_staging(&inner[..], &mut tar)?.is_collection());
    assert!(indexes_agree(&tar));
    // Both changes preserve a readable tar, but the signature covers the header and body.
    let mut header = tar::Header::from_byte_slice(&tar[..512]).clone();
    header.set_path("café.txt")?;
    header.set_cksum();
    let mut renamed = tar.clone();
    renamed[..512].copy_from_slice(header.as_bytes());
    let mut changed_body = tar.clone();
    changed_body[512] ^= 1;
    let mut package = inner;
    for changed in [renamed, changed_body] {
        assert!(indexes_agree(&changed));
        package[12..12 + tar.len()].copy_from_slice(&changed);
        assert!(verify_into_staging(&package[..], std::io::sink()).is_err());
    }

    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(1);
    builder.append_data(&mut header, "x".repeat(120), &[42][..])?;
    let synthetic = builder.into_inner()?;
    assert!(indexes_agree(&synthetic));
    campaign(|rng| {
        let original = if rng.random_bool(0.5) {
            &tar
        } else {
            &synthetic
        };
        indexes_agree(&mutate(original, rng));
        check_member_header(&tar, rng);
    });
    Ok(())
}
