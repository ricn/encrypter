use age::{DecryptError, Identity, Recipient, x25519};
use age_core::format::{FileKey, Stanza};
use anyhow::{Result, ensure};
use std::{
    cell::Cell,
    io::{self, BufReader, Read, Write},
    rc::Rc,
};

pub const MAX_KEYS: usize = 64;
const HEADER_BYTES: usize = 32 * 1024;

pub fn encrypt_age<T>(
    keys: &[x25519::Recipient],
    out: impl Write,
    write: impl FnOnce(&mut dyn Write) -> Result<T>,
) -> Result<T> {
    ensure!(
        !keys.is_empty() && keys.len() <= MAX_KEYS,
        "expected 1 to 64 age recipients"
    );
    for key in keys {
        mooseoft_identity::recipient_bytes(&key.to_string())?;
    }
    let encryptor = age::Encryptor::with_recipients(keys.iter().map(|k| k as &dyn Recipient))?;
    let mut stream = encryptor.wrap_output(out)?;
    let result = write(&mut stream)?;
    stream.finish()?.flush()?;
    Ok(result)
}

struct Budget<R> {
    source: R,
    remaining: Rc<Cell<Option<usize>>>,
}
impl<R: Read> Read for Budget<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let Some(left) = self.remaining.get() else {
            return self.source.read(bytes);
        };
        if left == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "age header exceeds limit",
            ));
        }
        let limit = bytes.len().min(left);
        let n = self.source.read(&mut bytes[..limit])?;
        self.remaining.set(Some(left - n));
        Ok(n)
    }
}

struct LimitedKey<'a>(&'a x25519::Identity);

impl Identity for LimitedKey<'_> {
    fn unwrap_stanza(&self, stanza: &Stanza) -> Option<Result<FileKey, DecryptError>> {
        self.0.unwrap_stanza(stanza)
    }
    fn unwrap_stanzas(&self, stanzas: &[Stanza]) -> Option<Result<FileKey, DecryptError>> {
        // age implementations may add a grease stanza to the real recipients.
        if stanzas.len() > MAX_KEYS + 1 {
            return Some(Err(DecryptError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "too many age stanzas",
            ))));
        }
        self.0.unwrap_stanzas(stanzas)
    }
}

pub fn open_age(source: impl Read, key: &x25519::Identity) -> Result<impl Read> {
    let remaining = Rc::new(Cell::new(Some(HEADER_BYTES)));
    let input = BufReader::new(Budget {
        source,
        remaining: remaining.clone(),
    });
    let decryptor = age::Decryptor::new_buffered(input)?;
    remaining.set(None);
    ensure!(
        !decryptor.is_scrypt(),
        "expected a recipient-encrypted age file"
    );
    let key = LimitedKey(key);
    Ok(decryptor.decrypt(std::iter::once(&key as &dyn Identity))?)
}
