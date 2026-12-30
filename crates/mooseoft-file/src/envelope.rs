//! Signed v1 outer envelope. Anonymous HPKE slots carry the 256-bit input
//! key for a Tink AES256_GCM_HKDF_4KB stream. Its associated data commits to
//! the complete serialized recipient header including format, suite and order.
use anyhow::{Result, ensure};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use hkdf::Hkdf;
use mooseoft_identity::recipient::{Identity, Recipient, WRAP_BYTES};
use rand::{TryRng, rngs::SysRng};
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, BufReader, Read, Write};
use zeroize::{Zeroize, Zeroizing};

pub const ENVELOPE_PREFIX: &[u8; 7] = b"MOOSECT";
const MAGIC: &[u8; 9] = b"MOOSECT\x01\x01"; // envelope version, then suite
const MAX_SLOTS: usize = 64;
const SEGMENT: usize = 4096;
pub(crate) const HEADER: usize = 40;
const TAG: usize = 16;

#[derive(Debug, thiserror::Error)]
#[error("this identity cannot decrypt the file")]
pub struct NoMatchingRecipient;

struct StreamKey {
    aes: LessSafeKey,
    prefix: [u8; 7],
    index: u32,
}

impl StreamKey {
    fn new(secret: &[u8; 32], recipients: &[u8], header: &[u8; HEADER]) -> Result<Self> {
        ensure!(header[0] == HEADER as u8, "invalid streaming header");
        let mut key = Zeroizing::new([0; 32]);
        Hkdf::<Sha256>::new(Some(&header[1..33]), secret)
            .expand(&Sha256::digest(recipients), key.as_mut())
            .expect("32-byte output");
        Ok(Self {
            aes: LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key.as_ref())?),
            prefix: header[33..].try_into()?,
            index: 0,
        })
    }

    fn nonce(&mut self, last: bool) -> io::Result<Nonce> {
        let mut nonce = [0; 12];
        nonce[..7].copy_from_slice(&self.prefix);
        nonce[7..11].copy_from_slice(&self.index.to_be_bytes());
        nonce[11] = u8::from(last);
        if !last {
            self.index = self
                .index
                .checked_add(1)
                .ok_or_else(|| io::Error::other("signed file exceeds the v1 segment limit"))?;
        }
        Ok(Nonce::assume_unique_for_key(nonce))
    }

    fn capacity(&self) -> usize {
        SEGMENT - TAG - if self.index == 0 { HEADER } else { 0 }
    }
}

struct SegmentWriter<W> {
    out: W,
    key: StreamKey,
    buffer: Zeroizing<Vec<u8>>,
}

impl<W: Write> SegmentWriter<W> {
    fn emit(&mut self, last: bool) -> io::Result<()> {
        let nonce = self.key.nonce(last)?;
        self.key
            .aes
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut *self.buffer)
            .map_err(io::Error::other)?;
        self.out.write_all(&self.buffer)?;
        self.buffer.clear();
        Ok(())
    }
}

impl<W: Write> Write for SegmentWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        if self.buffer.len() == self.key.capacity() {
            self.emit(false)?;
        }
        let count = data.len().min(self.key.capacity() - self.buffer.len());
        self.buffer.extend_from_slice(&data[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Serialized bytes for a signed envelope around an inner package of known length.
pub fn signed_envelope_size(inner: u64, keys: usize) -> u64 {
    let segments = inner
        .saturating_add(HEADER as u64)
        .div_ceil((SEGMENT - TAG) as u64);
    inner
        .saturating_add((MAGIC.len() + 1 + HEADER) as u64)
        .saturating_add((keys as u64).saturating_mul(WRAP_BYTES as u64))
        .saturating_add(segments.saturating_mul(TAG as u64))
}

pub fn encrypt_signed<T>(
    keys: &[Recipient],
    out: impl Write,
    write: impl FnOnce(&mut dyn Write) -> Result<T>,
) -> Result<T> {
    ensure!(
        (1..=MAX_SLOTS).contains(&keys.len()),
        "invalid signed recipient count"
    );
    let mut secret = Zeroizing::new([0; 32]);
    SysRng.try_fill_bytes(secret.as_mut())?;
    let mut header = MAGIC.to_vec();
    header.push(keys.len() as u8);
    for key in keys {
        header.extend_from_slice(&key.wrap(&secret)?);
    }
    encrypt_stream(secret, &header, out, |stream, _| write(stream))
}

pub(crate) fn encrypt_stream<T>(
    secret: Zeroizing<[u8; 32]>,
    header: &[u8],
    mut out: impl Write,
    write: impl FnOnce(&mut dyn Write, &[u8; HEADER]) -> Result<T>,
) -> Result<T> {
    let mut stream_header = [0; HEADER];
    stream_header[0] = HEADER as u8;
    SysRng.try_fill_bytes(&mut stream_header[1..])?;
    let key = StreamKey::new(&secret, header, &stream_header)?;
    drop(secret);
    out.write_all(header)?;
    out.write_all(&stream_header)?;
    let mut stream = SegmentWriter {
        out,
        key,
        buffer: Zeroizing::new(Vec::with_capacity(SEGMENT)),
    };
    let value = write(&mut stream, &stream_header)?;
    stream.emit(true)?;
    stream.flush()?;
    Ok(value)
}

struct SegmentReader<R> {
    source: BufReader<R>,
    key: StreamKey,
    plain: Zeroizing<Vec<u8>>,
    position: usize,
    done: bool,
    failed: bool,
}

impl<R: Read> Read for SegmentReader<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        if self.failed {
            return Err(io::Error::other(
                "signed stream failed authentication or input",
            ));
        }
        if self.position == self.plain.len() {
            if self.done {
                return Ok(0);
            }
            self.failed = true;
            self.plain.zeroize();
            self.position = 0;
            let max = self.key.capacity() + TAG;
            self.source
                .by_ref()
                .take(max as u64)
                .read_to_end(&mut self.plain)?;
            let last = self.source.fill_buf()?.is_empty();
            if self.key.index > 0 && self.plain.len() <= TAG {
                return Err(io::Error::other("empty or missing final segment"));
            }
            let nonce = self.key.nonce(last)?;
            let plain = self
                .key
                .aes
                .open_in_place(nonce, Aad::empty(), &mut self.plain)
                .map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "invalid signed-file ciphertext")
                })?;
            let len = plain.len();
            self.plain.truncate(len);
            self.done = last;
            self.failed = false;
        }
        let n = (&self.plain[self.position..]).read(bytes)?;
        self.position += n;
        Ok(n)
    }
}

pub fn open_signed<R: Read>(mut source: R, identity: &Identity) -> Result<impl Read + use<R>> {
    let mut fixed = [0; 10];
    source.read_exact(&mut fixed)?;
    ensure!(
        &fixed[..7] == ENVELOPE_PREFIX,
        "expected a signed Mooseoft envelope"
    );
    ensure!(
        fixed[7] == MAGIC[7],
        "Unsupported Mooseoft envelope version {}.",
        fixed[7]
    );
    ensure!(
        fixed[8] == MAGIC[8],
        "Unsupported Mooseoft v1 encryption suite {}.",
        fixed[8]
    );
    let count = usize::from(fixed[9]);
    ensure!(
        (1..=MAX_SLOTS).contains(&count),
        "invalid signed recipient count"
    );
    let mut header = fixed.to_vec();
    header.resize(fixed.len() + count * WRAP_BYTES, 0);
    source.read_exact(&mut header[fixed.len()..])?;
    let secret = header[fixed.len()..]
        .as_chunks::<WRAP_BYTES>()
        .0
        .iter()
        .find_map(|slot| identity.unwrap(slot))
        .ok_or(NoMatchingRecipient)?;
    let mut stream_header = [0; HEADER];
    source.read_exact(&mut stream_header)?;
    open_stream(source, secret, &header, &stream_header)
}

pub(crate) fn open_stream<R: Read>(
    source: R,
    secret: Zeroizing<[u8; 32]>,
    header: &[u8],
    stream_header: &[u8; HEADER],
) -> Result<impl Read + use<R>> {
    let key = StreamKey::new(&secret, header, stream_header)?;
    Ok(SegmentReader {
        source: BufReader::new(source),
        key,
        plain: Zeroizing::new(Vec::with_capacity(SEGMENT)),
        position: 0,
        done: false,
        failed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decrypt(bytes: &[u8], key: &Identity) -> Result<Vec<u8>> {
        let mut plain = Vec::new();
        open_signed(bytes, key)?.read_to_end(&mut plain)?;
        Ok(plain)
    }

    struct ShortReads<'a>(&'a [u8]);

    impl Read for ShortReads<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let count = out.len().min(13);
            self.0.read(&mut out[..count])
        }
    }

    #[test]
    fn short_reads_and_writes_at_segment_boundaries() -> Result<()> {
        let key = Identity::from_seed(&[81; 32]);
        let first = SEGMENT - HEADER - TAG;
        for len in [
            0,
            1,
            first - 1,
            first,
            first + 1,
            first + SEGMENT - TAG,
            first + SEGMENT - TAG + 1,
        ] {
            let input = vec![47; len];
            let mut out = Vec::new();
            encrypt_signed(&[key.to_public()], &mut out, |w| {
                for part in input.chunks(19) {
                    w.write_all(part)?;
                    w.flush()?;
                }
                Ok(())
            })?;
            assert_eq!(out.len() as u64, signed_envelope_size(len as u64, 1));
            let mut plain = Vec::new();
            open_signed(ShortReads(&out), &key)?.read_to_end(&mut plain)?;
            assert_eq!(plain, input);
            out.pop();
            assert!(decrypt(&out, &key).is_err());
        }
        Ok(())
    }

    #[test]
    fn damaged_slots_versions_and_segment_sequences_fail_closed() -> Result<()> {
        let a = Identity::from_seed(&[28; 32]);
        let b = Identity::from_seed(&[29; 32]);
        let mut bytes = Vec::new();
        encrypt_signed(&[a.to_public(), b.to_public()], &mut bytes, |w| {
            Ok(w.write_all(&vec![91; SEGMENT * 4])?)
        })?;
        let header = 10 + 2 * WRAP_BYTES;
        for (index, value) in [(7, 2), (8, 2), (9, 0), (9, 65), (header, 24)] {
            let mut changed = bytes.clone();
            changed[index] = value;
            assert!(decrypt(&changed, &a).is_err());
        }
        for index in [
            10,
            10 + WRAP_BYTES,
            header + 1,
            header + 33,
            header + SEGMENT,
            bytes.len() - 1,
        ] {
            let mut changed = bytes.clone();
            changed[index] ^= 1;
            assert!(decrypt(&changed, &a).is_err());
            assert!(decrypt(&changed, &b).is_err());
        }
        let mut swapped = bytes.clone();
        let (left, right) = swapped[10..header].split_at_mut(WRAP_BYTES);
        left.swap_with_slice(right);
        assert!(decrypt(&swapped, &a).is_err());
        let next = header + SEGMENT;
        let mut reordered = bytes.clone();
        let (left, right) = reordered[next..next + 2 * SEGMENT].split_at_mut(SEGMENT);
        left.swap_with_slice(right);
        assert!(decrypt(&reordered, &b).is_err());
        let mut broken = open_signed(&reordered[..], &a)?;
        let mut discarded = Vec::new();
        assert!(broken.read_to_end(&mut discarded).is_err());
        assert!(broken.read(&mut [0; 1]).is_err());
        assert!(decrypt(&bytes[..next], &a).is_err());
        bytes.push(0);
        assert!(decrypt(&bytes, &a).is_err());
        Ok(())
    }
}
