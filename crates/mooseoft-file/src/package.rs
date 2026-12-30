use crate::{Collection, CollectionIndex, encrypt_signed};
use anyhow::{Context, Result, ensure};
use mooseoft_identity::{Card, Device, check_hex, digest, signed};
use rand::{TryRng, rngs::SysRng};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
};

const PACKAGE_MAGIC_V1: &[u8; 8] = b"MOOSEPK\x01";
enum PackageFormat {
    V1,
}

impl PackageFormat {
    fn read(source: &mut impl Read) -> Result<Self> {
        let mut header = [0; 8];
        source.read_exact(&mut header)?;
        ensure!(
            header[..7] == PACKAGE_MAGIC_V1[..7],
            "expected a signed Mooseoft package"
        );
        match &header {
            PACKAGE_MAGIC_V1 => Ok(Self::V1),
            _ => anyhow::bail!("Unsupported Mooseoft package version {}.", header[7]),
        }
    }
}

pub(crate) const FRAME: usize = 65536;
const KIND: &str = "mooseoft.file.mlkem1024.v1";
const COLLECTION_KIND: &str = "mooseoft.collection.tar.mlkem1024.v1";
const MAX_AUDIENCE: usize = 32;

#[derive(Clone, Serialize_tuple, Deserialize_tuple)]
pub struct Audience {
    pub root: String,
    pub head: String,
    pub reading: String,
    pub recovery: String,
    pub retained: bool,
}

impl Audience {
    /// A restored device can have a new daily key. The paper recipient must
    /// still match the original signed audience across device generations.
    pub fn matches_card(&self, card: &Card) -> bool {
        let [reading, recovery] = card.signed_keys();
        let (reading, recovery) = (digest(&reading.bytes()), digest(&recovery.bytes()));
        self.root == card.fingerprint()
            && self.recovery == recovery
            && (self.head != card.head() || self.reading == reading)
    }

    pub(crate) fn new(card: &Card, retained: bool) -> Self {
        let [reading, recovery] = card.signed_keys();
        Self {
            root: card.fingerprint().into(),
            head: card.head().into(),
            reading: digest(&reading.bytes()),
            recovery: digest(&recovery.bytes()),
            retained,
        }
    }
}

pub fn check_basename(name: &str) -> Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    ensure!(
        !name.is_empty()
            && name.len() <= 255
            && !name.ends_with([' ', '.'])
            && !name.chars().any(|c| c.is_control()
                || "/\\:*?\"<>|".contains(c)
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !["COM", "LPT"].iter().any(|prefix| stem
                .strip_prefix(prefix)
                .is_some_and(|s| "123456789¹²³".contains(s) && s.chars().count() == 1)),
        "unsafe display basename"
    );
    Ok(())
}

#[derive(Serialize_tuple, Deserialize_tuple)]
pub struct Manifest {
    kind: String,
    package_id: String,
    sender: String,
    signing: String,
    head: String,
    audience: Vec<Audience>,
    pub name: String,
    pub length: u64,
    hash: String,
}

pub struct VerifiedPackage {
    pub sender: Card,
    pub manifest: Manifest,
}

impl VerifiedPackage {
    pub fn is_collection(&self) -> bool {
        self.manifest.kind == COLLECTION_KIND
    }

    /// Inspect the payload from the intact, already verified inner framing during rewrap.
    pub fn archive_collection(&self, mut inner: impl Read) -> Result<Option<CollectionIndex>> {
        if !self.is_collection() {
            return Ok(None);
        }
        match PackageFormat::read(&mut inner)? {
            PackageFormat::V1 => Ok(Some(CollectionIndex::read(
                ContentFrames::new(inner),
                self.manifest.length,
            )?)),
        }
    }

    pub fn role(&self, root: &str) -> Option<&Audience> {
        self.manifest.audience.iter().find(|a| a.root == root)
    }
}

/// Minimum signed output size before the sender evidence and manifest are available.
pub fn signed_content_size(content: u64) -> u64 {
    let frames = content.div_ceil(FRAME as u64);
    let framed = content
        .saturating_add(frames.saturating_mul(4))
        .saturating_add((PACKAGE_MAGIC_V1.len() + 12) as u64);
    crate::signed_envelope_size(framed, 1)
}

pub fn protect(
    mut source: impl Read,
    out: impl Write,
    name: &str,
    sender: &Card,
    device: &Device,
    intended: &[Card],
    keep_copy: bool,
) -> Result<()> {
    protect_payload(
        PackageSource::File(&mut source),
        out,
        name,
        sender,
        device,
        intended,
        keep_copy,
    )
    .map(|_| ())
}

pub enum PackageSource<'a> {
    File(&'a mut dyn Read),
    Collection(&'a Collection),
    /// A signed tar payload already verified and indexed by the caller.
    VerifiedCollection(&'a mut dyn Read),
}

#[derive(Debug)]
pub struct EncryptionRecipient {
    pub name: String,
    pub fingerprint: String,
}

impl From<&Card> for EncryptionRecipient {
    fn from(card: &Card) -> Self {
        Self {
            name: card.state().name.clone(),
            fingerprint: card.fingerprint().to_owned(),
        }
    }
}

/// The canonical recipient list, including whether each card is a retained sender copy.
pub fn package_audience<'a>(
    sender: &'a Card,
    intended: &'a [Card],
    keep_copy: bool,
) -> Result<Vec<(&'a Card, bool)>> {
    ensure!(
        !intended.is_empty() && intended.len() <= MAX_AUDIENCE,
        "expected 1 to 32 recipients"
    );
    let mut audience = BTreeMap::new();
    for card in intended {
        if let Some((previous, _)) = audience.insert(card.fingerprint(), (card, false)) {
            ensure!(
                previous.head() == card.head(),
                "conflicting recipient snapshots"
            );
        }
    }
    if keep_copy {
        audience
            .entry(sender.fingerprint())
            .or_insert((sender, true));
    }
    ensure!(
        audience.len() <= MAX_AUDIENCE,
        "too many recipients including retained copy"
    );
    Ok(audience.into_values().collect())
}

pub fn protect_payload(
    source: PackageSource<'_>,
    out: impl Write,
    name: &str,
    sender: &Card,
    device: &Device,
    intended: &[Card],
    keep_copy: bool,
) -> Result<Vec<EncryptionRecipient>> {
    device.validate(sender)?;
    check_basename(name)?;
    let audience = package_audience(sender, intended, keep_copy)?;
    let mut recipients = Vec::new();
    for (card, _) in &audience {
        for key in card.signed_keys() {
            if !recipients.contains(key) {
                recipients.push(key.clone());
            }
        }
    }
    let signed_audience = audience
        .iter()
        .map(|&(card, retained)| Audience::new(card, retained))
        .collect::<Vec<_>>();
    encrypt_signed(&recipients, out, |stream| {
        stream.write_all(PACKAGE_MAGIC_V1)?;
        let mut frames = FrameWriter {
            out: stream,
            hash: Sha256::new(),
            length: 0,
        };
        let mut buffered = io::BufWriter::with_capacity(FRAME, &mut frames);
        let kind = match source {
            PackageSource::File(reader) => {
                io::copy(reader, &mut buffered)?;
                KIND
            }
            PackageSource::VerifiedCollection(reader) => {
                io::copy(reader, &mut buffered)?;
                COLLECTION_KIND
            }
            PackageSource::Collection(selection) => {
                selection.write_to(&mut buffered)?;
                COLLECTION_KIND
            }
        };
        buffered.flush()?;
        drop(buffered);
        let FrameWriter { hash, length, .. } = frames;
        write_block(stream, &[])?;
        let mut id = [0u8; 16];
        SysRng.try_fill_bytes(&mut id)?;
        let manifest = Manifest {
            kind: kind.into(),
            package_id: hex::encode(id),
            sender: sender.fingerprint().into(),
            signing: sender.signing_device_id(),
            head: sender.head().into(),
            audience: signed_audience,
            name: name.into(),
            length,
            hash: hex::encode(hash.finalize()),
        };
        write_block(stream, &signed::sign(&manifest, &device.signer()?)?)?;
        write_block(stream, sender.evidence())
    })?;
    Ok(audience.into_iter().map(|(card, _)| card.into()).collect())
}

struct FrameWriter<'a> {
    out: &'a mut dyn Write,
    hash: Sha256,
    length: u64,
}

impl Write for FrameWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let data = &data[..data.len().min(FRAME)];
        self.out.write_all(&(data.len() as u32).to_be_bytes())?;
        self.out.write_all(data)?;
        self.hash.update(data);
        self.length = self
            .length
            .checked_add(data.len() as u64)
            .ok_or_else(|| io::Error::other("file too large"))?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
pub(crate) fn write_block(out: &mut dyn Write, data: &[u8]) -> Result<()> {
    out.write_all(&u32::try_from(data.len())?.to_be_bytes())?;
    Ok(out.write_all(data)?)
}
pub(crate) fn size(source: &mut impl Read, max: usize) -> Result<usize> {
    let mut len = [0; 4];
    source.read_exact(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    ensure!(n <= max, "package block exceeds limit");
    Ok(n)
}
pub(crate) fn record(source: &mut impl Read) -> Result<Vec<u8>> {
    let mut bytes = vec![0; size(source, signed::MAX_RECORD)?];
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}

struct ContentFrames<R> {
    source: R,
    remaining: usize,
    done: bool,
}

impl<R: Read> ContentFrames<R> {
    fn new(source: R) -> Self {
        Self {
            source,
            remaining: 0,
            done: false,
        }
    }
}

impl<R: Read> Read for ContentFrames<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.done || buffer.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            self.remaining = size(&mut self.source, FRAME).map_err(io::Error::other)?;
            if self.remaining == 0 {
                self.done = true;
                return Ok(0);
            }
        }
        let n = self.remaining.min(buffer.len());
        self.source.read_exact(&mut buffer[..n])?;
        self.remaining -= n;
        Ok(n)
    }
}

/// The sink must be private staging. Its bytes are untrusted until this function
/// succeeds and the caller authorizes the signed audience and sender.
pub fn verify_into_staging(mut source: impl Read, staging: impl Write) -> Result<VerifiedPackage> {
    match PackageFormat::read(&mut source)? {
        PackageFormat::V1 => verify_v1_into_staging(source, staging),
    }
}

fn verify_v1_into_staging(
    mut source: impl Read,
    mut staging: impl Write,
) -> Result<VerifiedPackage> {
    let mut frames = ContentFrames::new(&mut source);
    let mut hash = Sha256::new();
    let mut length = 0u64;
    let mut frame = vec![0; FRAME];
    loop {
        let n = frames.read(&mut frame)?;
        if n == 0 {
            break;
        }
        length = length.checked_add(n as u64).context("file too large")?;
        hash.update(&frame[..n]);
        staging.write_all(&frame[..n])?;
    }
    let signed_manifest = signed::Signed::parse(&record(&mut source)?)?;
    let sender = Card::verify(&record(&mut source)?)?;
    ensure!(source.read(&mut [0])? == 0, "trailing package data");
    signed_manifest.verify(sender.signing_public_key())?;
    let manifest: Manifest = signed_manifest.payload_for(&[KIND, COLLECTION_KIND])?;
    ensure!(
        manifest.sender == sender.fingerprint()
            && manifest.head == sender.head()
            && manifest.signing == sender.signing_device_id(),
        "invalid sender authorization"
    );
    ensure!(
        manifest.length == length && manifest.hash == hex::encode(hash.finalize()),
        "file digest or length mismatch"
    );
    check_hex::<16>(&manifest.package_id)?;
    check_basename(&manifest.name)?;
    ensure!(
        !manifest.audience.is_empty()
            && manifest.audience.len() <= MAX_AUDIENCE
            && manifest.audience.windows(2).all(|w| w[0].root < w[1].root),
        "invalid audience"
    );
    ensure!(
        manifest.audience.iter().any(|a| !a.retained),
        "missing intended recipient"
    );
    for a in &manifest.audience {
        check_hex::<32>(&a.root)?;
        check_hex::<32>(&a.head)?;
        for addr in [&a.reading, &a.recovery] {
            check_hex::<32>(addr)?;
        }
        ensure!(
            a.reading != a.recovery && (!a.retained || a.root == manifest.sender),
            "invalid signed recipient role"
        );
        if a.root == manifest.sender {
            ensure!(
                a.head == sender.head() && a.matches_card(&sender),
                "invalid sender recipient snapshot"
            );
        }
    }
    Ok(VerifiedPackage { sender, manifest })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_signed;
    use mooseoft_identity::{Recovery, new_phrase};
    use std::io::Cursor;

    #[test]
    fn empty_and_chunk_boundaries_verify_with_both_keys() -> Result<()> {
        let owner = Recovery::derive(&new_phrase()?)?;
        let (device, card) = Device::enroll(&owner, "Alice")?;
        for n in [0, 1, FRAME - 1, FRAME, FRAME + 1, FRAME * 2] {
            let data = vec![83; n];
            let encrypt = || {
                let mut out = Vec::new();
                protect(
                    &data[..],
                    &mut out,
                    "document",
                    &card,
                    &device,
                    std::slice::from_ref(&card),
                    true,
                )?;
                Ok::<_, anyhow::Error>(out)
            };
            let out = encrypt()?;
            assert_ne!(out, encrypt()?);
            for key in [&device.signed_reading(), &owner.signed_reading] {
                let mut recovered = Vec::new();
                let package = verify_into_staging(open_signed(&out[..], key)?, &mut recovered)?;
                assert_eq!(recovered, data);
                assert!(
                    package
                        .role(card.fingerprint())
                        .is_some_and(|r| !r.retained)
                );
            }
            assert!(
                verify_into_staging(
                    open_signed(&out[..out.len() - 1], &owner.signed_reading)?,
                    io::sink()
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn largest_audience_fits_header_and_signed_record_limits() -> Result<()> {
        let sender = Recovery::derive(&new_phrase()?)?;
        let (device, card) = Device::enroll(&sender, "First")?;
        let mut intended = vec![card.clone()];
        let mut last = sender;
        for _ in 1..MAX_AUDIENCE {
            last = Recovery::derive(&new_phrase()?)?;
            intended.push(Device::enroll(&last, "Recipient")?.1);
        }
        let mut bytes = Vec::new();
        protect(
            &b"test"[..],
            &mut bytes,
            "test",
            &card,
            &device,
            &intended,
            true,
        )?;
        assert_eq!(&bytes[..10], b"MOOSECT\x01\x01\x40");
        let package =
            verify_into_staging(open_signed(&bytes[..], &last.signed_reading)?, io::sink())?;
        assert_eq!(package.manifest.audience.len(), MAX_AUDIENCE);
        Ok(())
    }

    #[test]
    fn malformed_packages_and_substituted_evidence_are_rejected() -> Result<()> {
        let owner = Recovery::derive(&new_phrase()?)?;
        let (device, card) = Device::enroll(&owner, "Alice")?;
        let mut out = Vec::new();
        protect(
            &b"invoice"[..],
            &mut out,
            "a.txt",
            &card,
            &device,
            std::slice::from_ref(&card),
            true,
        )?;
        let mut inner = Vec::new();
        open_signed(&out[..], &owner.signed_reading)?.read_to_end(&mut inner)?;
        let reject = |bytes: &[u8]| assert!(verify_into_staging(bytes, io::sink()).is_err());
        for offset in [0, 8, 12, inner.len() - 1] {
            let mut damaged = inner.clone();
            damaged[offset] ^= 0x40;
            reject(&damaged);
        }
        let mut extra = inner.clone();
        extra.push(0);
        reject(&extra);
        reject(&inner[..inner.len() - 1]);
        reject(b"ordinary unframed plaintext");

        let prefix = &inner[..8 + 4 + 7 + 4]; // magic, frame, content, end marker
        let mut tail = Cursor::new(&inner[prefix.len()..]);
        let record = record(&mut tail)?;
        let other = Device::enroll(&owner, "Other")?.1;
        for kind in [
            "mooseoft.file.v99",
            "mooseoft.collection.tar.v99",
            "mooseoft.contact.v1",
        ] {
            let mut future = prefix.to_vec();
            write_block(&mut future, &signed::sign(&(kind, 7), &device.signer()?)?)?;
            write_block(&mut future, card.evidence())?;
            let error = verify_into_staging(&future[..], io::sink())
                .err()
                .expect("unsupported manifest accepted");
            assert!(error.to_string().contains(kind));
        }
        for case in 0..7 {
            let mut m: Manifest =
                signed::Signed::parse(&record)?.payload_for(&[KIND, COLLECTION_KIND])?;
            let mut evidence = card.evidence();
            match case {
                0 => m.length += 1,
                1 => m.hash = "00".repeat(32),
                2 => m.name = "../outside".into(),
                3 => m.signing = other.signing_device_id(),
                4 => m.audience[0].reading = digest(&other.signed_keys()[0].bytes()),
                5 => evidence = other.evidence(),
                _ => m.audience[0].retained = true,
            }
            let mut modified = prefix.to_vec();
            write_block(&mut modified, &signed::sign(&m, &device.signer()?)?)?;
            write_block(&mut modified, evidence)?;
            reject(&modified);
        }
        Ok(())
    }
}
