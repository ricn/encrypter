//! Read-only browser feasibility experiment using the public v1 test identity.
//! No guest wire format, trust decision or plaintext export.
use anyhow::{Result, ensure};
use mooseoft_file::{open_signed, verify_into_staging};
use mooseoft_identity::Recovery;
use std::io::Read;
use zeroize::Zeroizing;

const LIMIT: usize = 16 * 1024 * 1024;

fn public_reader() -> Result<Recovery> {
    Recovery::from_paper(&format!("{}art", "abandon ".repeat(23)))
}

fn verify(input: impl Read, size: usize) -> Result<()> {
    ensure!(size <= LIMIT + 1024 * 1024, "probe input too large");
    let reader = public_reader()?;
    let stream = open_signed(input, &reader.signed_reading)?;
    let mut stage = Zeroizing::new(vec![0; size.min(LIMIT)]);
    #[cfg(target_os = "emscripten")]
    println!("opened");
    // A slice writer fails if a frame would exceed the fixed staging budget.
    let package = verify_into_staging(stream, stage.as_mut_slice())?;
    ensure!(!package.is_collection(), "single file required");
    Ok(())
}

#[cfg(target_os = "emscripten")]
fn main() -> Result<()> {
    let file = std::fs::File::open("probe.moose")?;
    let size = usize::try_from(file.metadata()?.len())?;
    if verify(file, size).is_ok() {
        println!("verified");
    } else {
        println!("rejected");
    }
    Ok(())
}

#[cfg(not(target_os = "emscripten"))]
fn main() -> Result<()> {
    use anyhow::Context;
    use std::{fs::File, io::Write, path::PathBuf};
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("supply a new test directory")?,
    );
    verify(fixtures::FILE, fixtures::FILE.len())?;
    std::fs::create_dir(&root)?;
    for (name, data) in fixtures::corruptions()? {
        File::create_new(root.join(name))?.write_all(&data)?;
    }
    for n in [0, 4096, 65537, 1 << 20, 4 << 20, LIMIT, LIMIT + 1] {
        File::create_new(root.join(n.to_string()))?.write_all(&fixtures::synthetic(n)?)?;
    }
    Ok(())
}

#[cfg(not(target_os = "emscripten"))]
mod fixtures {
    use super::*;
    use mooseoft_file::{encrypt_signed, protect};
    use mooseoft_identity::Device;
    use std::io;

    pub const FILE: &[u8] = include_bytes!("../../../testdata/packages/signed-v1.moose");

    pub fn synthetic(size: usize) -> Result<Vec<u8>> {
        let owner = public_reader()?;
        let (device, card) = Device::enroll(&owner, "Probe")?;
        let mut bytes = Vec::new();
        protect(
            io::repeat(42).take(size as u64),
            &mut bytes,
            "synthetic.bin",
            &card,
            &device,
            std::slice::from_ref(&card),
            false,
        )?;
        Ok(bytes)
    }

    pub fn corruptions() -> Result<Vec<(&'static str, Vec<u8>)>> {
        let reader = public_reader()?;
        let mut inner = Vec::new();
        open_signed(FILE, &reader.signed_reading)?.read_to_end(&mut inner)?;
        // This fixture has one content frame, then a zero length, then two
        // length-prefixed signed records. Re-encrypt each change so it reaches
        // the intended check under an intact authenticated stream.
        let word = |at| u32::from_be_bytes(inner[at..at + 4].try_into().unwrap()) as usize;
        let manifest = 12 + word(8) + 4;
        let signature_end = manifest + 4 + word(manifest);
        let mut cases = vec![("truncated", FILE[..FILE.len() - 1].to_vec())];
        for (name, at) in [
            ("digest", 12),
            ("signature", signature_end - 1),
            ("membership", inner.len() - 1),
        ] {
            let mut changed = inner.clone();
            changed[at] ^= 1;
            let mut bytes = Vec::new();
            encrypt_signed(&[reader.signed_reading.to_public()], &mut bytes, |out| {
                Ok(out.write_all(&changed)?)
            })?;
            cases.push((name, bytes));
        }
        Ok(cases)
    }
}

#[cfg(all(test, not(target_os = "emscripten")))]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn public_fixture_and_corruptions() -> anyhow::Result<()> {
        verify(FILE, FILE.len())?;
        for (_, changed) in corruptions()? {
            assert!(verify(&changed[..], changed.len()).is_err());
        }
        Ok(())
    }

    #[test]
    fn staging_is_bounded_even_for_valid_signed_input() -> anyhow::Result<()> {
        assert!(verify(FILE, LIMIT + 1024 * 1024 + 1).is_err());
        let collection = include_bytes!("../../../testdata/packages/collection-v1.moose");
        assert!(verify(&collection[..], collection.len()).is_err());
        for size in [0, 4096, 65537, LIMIT, LIMIT + 1] {
            let input = synthetic(size)?;
            assert_eq!(verify(&input[..], input.len()).is_ok(), size <= LIMIT);
        }
        Ok(())
    }
}
