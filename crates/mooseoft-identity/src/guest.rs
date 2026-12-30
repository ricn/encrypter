//! Credential operations for the opt-in guest candidate.
use crate::recipient::{ENCAP_BYTES, Identity, Recipient, WRAP_BYTES};
use anyhow::{Result, ensure};
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    constant_time::verify_slices_are_equal,
    signature::{ECDSA_P384_SHA384_ASN1, ParsedPublicKey},
};
use hkdf::Hkdf;
use rand::{
    TryRng,
    rngs::{SysError, SysRng},
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const WRAP: &[u8] = b"Mooseoft guest v1 wrap";
const ROLE: &[u8] = b"Mooseoft guest v1 role";
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const INVALID: &str = "invalid guest key";

pub struct GuestKey(Zeroizing<[u8; 32]>);
pub struct GuestText(Zeroizing<String>);
pub struct Binding(Zeroizing<[u8; 32]>);

impl GuestText {
    /// Exactly these 73 ASCII bytes form the QR payload.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Binding {
    pub fn matches(&self, signed: &[u8]) -> bool {
        verify_slices_are_equal(self.0.as_ref(), signed).is_ok()
    }
    pub fn for_manifest(&self) -> &[u8; 32] {
        &self.0
    }
}

pub struct Opening {
    pub file_key: Zeroizing<[u8; 32]>,
    pub binding: Binding,
}

pub struct Created {
    pub key: GuestKey,
    pub opening: Opening,
    /// Nonce, ciphertext and tag in wire order.
    pub wrap: [u8; 60],
}

// Five bytes encode exactly eight Base32 symbols. No padding or spare bits.
fn symbols(block: &[u8; 5]) -> impl Iterator<Item = char> {
    let n = block.iter().fold(0u64, |n, &b| (n << 8) | u64::from(b));
    (0..8)
        .rev()
        .map(move |i| ALPHABET[((n >> (5 * i)) & 31) as usize] as char)
}

/// A public hint only. Different packages can deliberately share this value.
pub fn reference(package: &[u8; 16]) -> String {
    symbols(package.first_chunk().unwrap()).take(4).collect()
}

impl GuestKey {
    /// Public test corpus recipe. Never used to generate a new pair.
    #[cfg(feature = "test-support")]
    pub fn public_fixture(salt: &[u8], label: &str) -> Self {
        Self(Zeroizing::new(
            Sha256::new()
                .chain_update(b"Mooseoft guest v1 public test fixture\0")
                .chain_update(salt)
                .chain_update(label)
                .finalize()
                .into(),
        ))
    }

    pub fn text(&self) -> GuestText {
        self.encode(true)
    }

    fn encode(&self, grouped: bool) -> GuestText {
        let mut bytes = Zeroizing::new([0u8; 35]);
        bytes[..32].copy_from_slice(self.0.as_ref());
        let hash = Sha256::new()
            .chain_update(b"Mooseoft guest v1 text")
            .chain_update(self.0.as_ref())
            .finalize();
        bytes[32..].copy_from_slice(&hash[..3]);
        let mut text = Zeroizing::new(String::with_capacity(73));
        text.push_str("MG1-");
        for (i, c) in bytes
            .as_chunks::<5>()
            .0
            .iter()
            .flat_map(symbols)
            .enumerate()
        {
            if grouped && i != 0 && i % 4 == 0 {
                text.push('-');
            }
            text.push(c);
        }
        GuestText(text)
    }

    pub fn parse_text(input: &str) -> Result<Self> {
        Self::parse(input.as_bytes(), false)
    }
    pub fn parse_qr(input: &[u8]) -> Result<Self> {
        Self::parse(input, true)
    }

    fn parse(input: &[u8], qr: bool) -> Result<Self> {
        let grouped = input.len() == 73;
        ensure!(
            (grouped || (!qr && input.len() == 60)) && input.starts_with(b"MG1-"),
            INVALID
        );
        let mut decoded = Zeroizing::new([0u8; 35]);
        for i in 0..56 {
            let code = input[4 + i + if grouped { i / 4 } else { 0 }];
            let value = match code {
                b'A'..=b'Z' => code - b'A',
                b'2'..=b'7' => code - b'2' + 26,
                _ => anyhow::bail!(INVALID),
            };
            for bit in 0..5 {
                let at = i * 5 + bit;
                decoded[at / 8] |= ((value >> (4 - bit)) & 1) << (7 - at % 8);
            }
        }
        let key = Self(Zeroizing::new(*decoded.first_chunk().unwrap()));
        // Re-encoding checks every separator and the checksum in the selected shape.
        ensure!(
            verify_slices_are_equal(key.encode(grouped).as_str().as_bytes(), input).is_ok(),
            INVALID
        );
        Ok(key)
    }

    pub fn create(context: &[u8; 26]) -> Result<Created> {
        Self::create_with(context, |bytes| SysRng.try_fill_bytes(bytes))
    }

    fn create_with(
        context: &[u8; 26],
        fill: impl FnOnce(&mut [u8; 76]) -> Result<(), SysError>,
    ) -> Result<Created> {
        // Disjoint random draws for credential, file key and nonce. Never retry a seal.
        let mut random = Zeroizing::new([0; 76]);
        fill(&mut random)?;
        let key = Self(Zeroizing::new(random[..32].try_into()?));
        let file_key: Zeroizing<[u8; 32]> = Zeroizing::new(random[32..64].try_into()?);
        let mut wrap = [0; 60];
        wrap[..12].copy_from_slice(&random[64..]);
        let nonce = Nonce::assume_unique_for_key(random[64..].try_into()?);
        let mut body = Zeroizing::new(Vec::with_capacity(48));
        body.extend_from_slice(file_key.as_ref());
        key.cipher(context)?
            .seal_in_place_append_tag(nonce, Aad::from(context), &mut *body)?;
        wrap[12..].copy_from_slice(&body);
        let binding = Binding(key.derive(context, ROLE));
        Ok(Created {
            key,
            opening: Opening { file_key, binding },
            wrap,
        })
    }

    pub fn open(&self, context: &[u8; 26], wrap: &[u8; 60]) -> Result<Opening> {
        let mut buffer = Zeroizing::new(*wrap);
        let nonce = Nonce::assume_unique_for_key(wrap[..12].try_into()?);
        let plain =
            self.cipher(context)?
                .open_in_place(nonce, Aad::from(context), &mut buffer[12..])?;
        Ok(Opening {
            file_key: Zeroizing::new(plain.try_into()?),
            binding: Binding(self.derive(context, ROLE)),
        })
    }

    fn derive(&self, context: &[u8; 26], purpose: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut bytes = Zeroizing::new([0; 32]);
        Hkdf::<Sha256>::new(Some(&context[10..]), self.0.as_ref())
            .expand_multi_info(&[purpose, context], bytes.as_mut())
            .expect("32-byte output");
        bytes
    }

    fn cipher(&self, context: &[u8; 26]) -> Result<LessSafeKey> {
        Ok(LessSafeKey::new(UnboundKey::new(
            &AES_256_GCM,
            self.derive(context, WRAP).as_ref(),
        )?))
    }
}

/// Check the uncompressed point on the curve even for a slot we won't open.
pub fn check_slot(slot: &[u8]) -> Result<()> {
    ensure!(
        slot.len() == WRAP_BYTES && slot[ENCAP_BYTES - 97] == 4,
        "invalid guest slot"
    );
    ParsedPublicKey::new(
        &ECDSA_P384_SHA384_ASN1,
        &slot[ENCAP_BYTES - 97..ENCAP_BYTES],
    )?;
    Ok(())
}

fn native_info(context: &[u8; 26], index: u8) -> Vec<u8> {
    [b"Mooseoft guest v1 native".as_slice(), context, &[index]].concat()
}

impl Recipient {
    pub fn wrap_guest(&self, key: &[u8; 32], context: &[u8; 26], index: u8) -> Result<Vec<u8>> {
        self.wrap_with_info(key, &native_info(context, index))
    }
}

impl Identity {
    pub fn unwrap_guest(
        &self,
        slot: &[u8],
        context: &[u8; 26],
        index: u8,
    ) -> Option<Zeroizing<[u8; 32]>> {
        self.unwrap_with_info(slot, &native_info(context, index))
    }
}

#[cfg(test)]
mod tests;
