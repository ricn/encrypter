use super::*;
use crate::package::write_block;
use mooseoft_identity::{Device, guest::reference, signed};
use rand::{TryRng, rngs::SysRng};
use std::{
    fs::File,
    io::{self, Seek, Write},
};

/// Snapshots supplied by the caller. No mixed contact list or collection.
pub struct Readers<'a> {
    pub sender: &'a Card,
    pub device: &'a Device,
    pub retain: bool,
    pub company: Option<&'a Card>,
}

impl Readers<'_> {
    fn native(&self) -> Result<Vec<(&Card, u8)>> {
        let mut entries = Vec::with_capacity(2);
        if let Some(company) = self.company {
            if company.fingerprint() == self.sender.fingerprint() {
                ensure!(
                    company.head() == self.sender.head(),
                    "conflicting company membership"
                );
                entries.push((company, 2 | u8::from(self.retain)));
                return Ok(entries);
            }
            entries.push((company, 2));
        }
        if self.retain {
            entries.push((self.sender, 1));
        }
        entries.sort_by_key(|(card, _)| card.fingerprint());
        Ok(entries)
    }
}

/// Keep private until the application has published the complete stage.
pub struct StagedKey {
    pub key: GuestKey,
    pub reference: String,
    pub length: u64,
}

struct Limited<W> {
    out: W,
    remaining: usize,
}

impl<W: Write> Write for Limited<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > self.remaining {
            return Err(io::Error::other("guest output exceeds limit"));
        }
        let written = self.out.write(data)?;
        self.remaining = self
            .remaining
            .checked_sub(written)
            .ok_or_else(|| io::Error::other("invalid write length"))?;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// The caller pins and checks platform attributes before handing over the
/// regular file and a private staging sink. This function never publishes.
pub fn stage_file(
    input: &mut File,
    selected_name: &str,
    name: &str,
    readers: &Readers<'_>,
    out: impl Write,
) -> Result<StagedKey> {
    let metadata = input.metadata()?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_FILE as u64,
        "expected one bounded regular file"
    );
    input.rewind()?;
    check_file(selected_name, &[])?;
    check_file(name, &[])?;
    readers.device.validate(readers.sender)?;
    let entries = readers.native()?;
    let count = entries.len() * 2;
    let mut context = [0; 26];
    context[..9].copy_from_slice(MAGIC);
    context[9] = count as u8;
    SysRng.try_fill_bytes(&mut context[10..])?;
    let created = GuestKey::create(&context)?;
    let mut audience = vec![Role::Guest(0, *created.opening.binding.for_manifest())];
    let mut header = Vec::with_capacity(FIXED + count * WRAP_BYTES);
    header.extend_from_slice(&context);
    header.extend_from_slice(&created.wrap);
    for (i, (card, roles)) in entries.into_iter().enumerate() {
        audience.push(Role::Native(Native::new(card, roles)));
        for (j, key) in card.signed_keys().iter().enumerate() {
            let slot = key.wrap_guest(&created.opening.file_key, &context, (2 * i + j) as u8)?;
            header.extend_from_slice(&slot);
        }
    }
    check_audience(&audience, count, readers.sender)?;
    let out = Limited {
        out,
        remaining: MAX_WIRE,
    };
    envelope::encrypt_stream(
        created.opening.file_key,
        &header,
        out,
        |stream, stream_header| {
            stream.write_all(INNER)?;
            let hash = write_content(input, metadata.len() as usize, stream)?;
            let manifest = Manifest {
                kind: KIND.into(),
                package: hex::encode(&context[10..]),
                commitment: commitment(&header, stream_header),
                root: readers.sender.fingerprint().into(),
                device: readers.sender.signing_device_id(),
                head: readers.sender.head().into(),
                audience,
                name: name.into(),
                length: metadata.len(),
                hash,
            };
            write_block(stream, &signed::sign(&manifest, &readers.device.signer()?)?)?;
            write_block(stream, readers.sender.evidence())
        },
    )?;
    ensure!(
        input.metadata()?.len() == metadata.len(),
        "guest source size changed"
    );
    Ok(StagedKey {
        key: created.key,
        length: metadata.len(),
        reference: reference(context[10..].try_into()?),
    })
}

pub(super) fn write_content(
    input: &mut impl Read,
    length: usize,
    stream: &mut dyn Write,
) -> Result<String> {
    ensure!(length <= MAX_FILE, "guest input exceeds limit");
    let mut buffer = Zeroizing::new(vec![0; FRAME]);
    let mut hash = Sha256::new();
    for offset in (0..length).step_by(FRAME) {
        let frame = &mut buffer[..(length - offset).min(FRAME)];
        input.read_exact(frame)?;
        if offset == 0 {
            check_prefix(frame)?;
        }
        hash.update(&*frame);
        write_block(stream, frame)?;
    }
    ensure!(input.read(&mut [0])? == 0, "guest source grew");
    write_block(stream, &[])?;
    Ok(hex::encode(hash.finalize()))
}
