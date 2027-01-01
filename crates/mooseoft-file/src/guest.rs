//! Candidate 1 interoperability only. The application must authorize the
//! opening evidence against the signed audience before presenting any review.
use crate::{
    check_basename,
    envelope::{self, HEADER},
    package::{FRAME, record, size},
};
use anyhow::{Result, ensure};
use mooseoft_identity::{
    Card, check_hex, digest,
    guest::{Binding, GuestKey, check_slot},
    recipient::{Identity, WRAP_BYTES},
    signed::Signed,
};
use serde::{Deserialize, Serialize};
use serde_tuple::{Deserialize_tuple, Serialize_tuple};
use sha2::{Digest, Sha256};
use std::io::Read;
use zeroize::Zeroizing;

const MAGIC: &[u8; 9] = b"MOOSEGT\x01\x01";
const INNER: &[u8; 8] = b"MOOSEGP\x01";
const KIND: &str = "mooseoft.guest.file.v1";
const FIXED: usize = 86;
pub const MAX_FILE: usize = 32 * 1024 * 1024;
pub const MAX_WIRE: usize = 33 * 1024 * 1024;

/// Upper bound for an attachment holding `length` original bytes.
/// The allowance above the original covers the header, framing, records and tags.
pub fn max_wire(length: u64) -> u64 {
    length.min(MAX_FILE as u64) + (MAX_WIRE - MAX_FILE) as u64
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Refused {
    #[error("request a guest copy of this signed archive")]
    SignedArchive,
    #[error("unsupported guest attachment")]
    Unsupported,
    #[error("guest attachment exceeds the size limit")]
    Size,
    #[error("could not open guest attachment")]
    Opening,
    #[error("invalid guest attachment")]
    Integrity,
    #[error("invalid signed audience")]
    Audience,
}

#[derive(Serialize_tuple, Deserialize_tuple)]
struct Manifest {
    kind: String,
    package: String,
    commitment: String,
    root: String,
    device: String,
    head: String,
    audience: Vec<Role>,
    name: String,
    length: u64,
    hash: String,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Role {
    Guest(u8, #[serde(with = "serde_bytes")] [u8; 32]),
    Native(Native),
}

#[derive(Serialize_tuple, Deserialize_tuple)]
pub struct Native {
    pub roles: u8,
    pub root: String,
    pub head: String,
    pub daily: String,
    pub paper: String,
}

impl Native {
    #[cfg(not(target_family = "wasm"))]
    fn new(card: &Card, roles: u8) -> Self {
        let a = crate::Audience::new(card, roles & 1 != 0);
        Self {
            roles,
            root: a.root,
            head: a.head,
            daily: a.reading,
            paper: a.recovery,
        }
    }

    pub fn matches(&self, card: &Card) -> bool {
        let [daily, paper] = card.signed_keys();
        self.root == card.fingerprint()
            && self.head == card.head()
            && self.daily == digest(&daily.bytes())
            && self.paper == digest(&paper.bytes())
    }
}

fn check_audience(audience: &[Role], count: usize, sender: &Card) -> Result<()> {
    let [Role::Guest(0, _), entries @ ..] = audience else {
        anyhow::bail!("missing guest role")
    };
    ensure!(
        entries.len() <= 2 && entries.len() * 2 == count,
        "incorrect native slot count"
    );
    let mut previous = "";
    let mut seen = 0;
    let mut digests = Vec::with_capacity(4);
    for role in entries {
        let Role::Native(entry) = role else {
            anyhow::bail!("extra guest role")
        };
        ensure!(
            (1..=3).contains(&entry.roles) && entry.roles & seen == 0,
            "conflicting roles"
        );
        seen |= entry.roles;
        check_hex::<32>(&entry.root)?;
        check_hex::<32>(&entry.head)?;
        ensure!(entry.root.as_str() > previous, "invalid root ordering");
        previous = &entry.root;
        for value in [&entry.daily, &entry.paper] {
            check_hex::<32>(value)?;
            ensure!(!digests.contains(&value), "duplicate recipient key");
            digests.push(value);
        }
        if entry.root == sender.fingerprint() {
            ensure!(entry.matches(sender), "conflicting sender membership");
        } else {
            ensure!(entry.roles == 2, "foreign retained sender");
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum KeyKind {
    Daily,
    Paper,
}

pub enum Credential<'a> {
    Guest(&'a GuestKey),
    Native(&'a Identity, KeyKind),
}

pub enum Evidence {
    Guest(Binding),
    Native {
        kind: KeyKind,
        slot: usize,
        key_digest: String,
    },
}

/// Contains only a fully authenticated file. Successful opening alone never
/// produces this type. Individual role checks still belong to mooseoft-app.
pub struct Verified {
    sender: Card,
    manifest: Manifest,
    evidence: Evidence,
    stage: Zeroizing<Vec<u8>>,
}

impl Verified {
    pub fn sender(&self) -> &Card {
        &self.sender
    }
    pub fn name(&self) -> &str {
        &self.manifest.name
    }
    pub fn length(&self) -> usize {
        self.manifest.length as usize
    }

    /// Keep the signed evidence for reassessment after moving the private stage.
    pub fn take_private_stage(&mut self) -> Zeroizing<Vec<u8>> {
        std::mem::take(&mut self.stage)
    }
    pub fn evidence(&self) -> &Evidence {
        &self.evidence
    }
    pub fn signed_binding(&self) -> &[u8; 32] {
        let Role::Guest(_, binding) = &self.manifest.audience[0] else {
            unreachable!("checked guest role")
        };
        binding
    }
    pub fn native(&self, index: usize) -> Option<&Native> {
        match self.manifest.audience.get(index.checked_add(1)?)? {
            Role::Native(entry) => Some(entry),
            _ => None,
        }
    }
    /// Consumed by the application after review. Never reread the source.
    pub fn into_private_stage(self) -> Zeroizing<Vec<u8>> {
        self.stage
    }
}

struct Header<'a> {
    bytes: &'a [u8],
    stream: &'a [u8; HEADER],
    slots: &'a [[u8; WRAP_BYTES]],
}

impl<'a> Header<'a> {
    fn parse(wire: &'a [u8]) -> Result<(Self, &'a [u8]), Refused> {
        if wire.len() > MAX_WIRE {
            return Err(Refused::Size);
        }
        if wire.starts_with(envelope::ENVELOPE_PREFIX) {
            return Err(Refused::SignedArchive);
        }
        if !wire.starts_with(MAGIC) || !matches!(wire.get(9), Some(0 | 2 | 4)) {
            return Err(Refused::Unsupported);
        }
        let length = FIXED + usize::from(wire[9]) * WRAP_BYTES;
        let (bytes, body) = wire.split_at_checked(length).ok_or(Refused::Integrity)?;
        let (stream, ciphertext) = body
            .split_first_chunk::<HEADER>()
            .ok_or(Refused::Integrity)?;
        if stream[0] != HEADER as u8 || ciphertext.len() <= 16 {
            return Err(Refused::Integrity);
        }
        let slots = bytes[FIXED..].as_chunks::<WRAP_BYTES>().0;
        for (i, slot) in slots.iter().enumerate() {
            if slots[..i].contains(slot) || check_slot(slot).is_err() {
                return Err(Refused::Integrity);
            }
        }
        Ok((
            Self {
                bytes,
                stream,
                slots,
            },
            ciphertext,
        ))
    }

    fn open(&self, credential: Credential<'_>) -> Result<(Zeroizing<[u8; 32]>, Evidence), Refused> {
        let context = self.bytes.first_chunk().unwrap();
        match credential {
            Credential::Guest(key) => {
                let opening = key
                    .open(context, self.bytes[26..FIXED].try_into().unwrap())
                    .map_err(|_| Refused::Opening)?;
                Ok((opening.file_key, Evidence::Guest(opening.binding)))
            }
            Credential::Native(key, kind) => {
                let mut matches = self.slots.iter().enumerate().filter_map(|(i, slot)| {
                    key.unwrap_guest(slot, context, i as u8)
                        .map(|file_key| (i, file_key))
                });
                let (slot, secret) = matches.next().ok_or(Refused::Opening)?;
                if matches.next().is_some() {
                    return Err(Refused::Opening);
                }
                Ok((
                    secret,
                    Evidence::Native {
                        kind,
                        slot,
                        key_digest: digest(&key.to_public().bytes()),
                    },
                ))
            }
        }
    }
}

fn commitment(header: &[u8], stream: &[u8; HEADER]) -> String {
    hex::encode(
        Sha256::new()
            .chain_update(header)
            .chain_update(stream)
            .finalize(),
    )
}

pub fn verify(wire: &[u8], credential: Credential<'_>) -> Result<Verified, Refused> {
    verify_bounded(wire, credential, MAX_FILE)
}

#[derive(Debug, thiserror::Error)]
#[error("guest staging limit exceeded")]
struct StageLimit;

pub fn verify_bounded(
    wire: &[u8],
    credential: Credential<'_>,
    limit: usize,
) -> Result<Verified, Refused> {
    let (header, ciphertext) = Header::parse(wire)?;
    let (secret, evidence) = header.open(credential)?;
    let stream = envelope::open_stream(ciphertext, secret, header.bytes, header.stream)
        .map_err(|_| Refused::Integrity)?;
    let (sender, manifest, stage) =
        read_package(stream, ciphertext.len().min(MAX_FILE).min(limit), &header).map_err(|e| {
            if limit < MAX_FILE && e.is::<StageLimit>() {
                Refused::Size
            } else {
                Refused::Integrity
            }
        })?;
    check_audience(&manifest.audience, header.slots.len(), &sender)
        .map_err(|_| Refused::Audience)?;
    Ok(Verified {
        sender,
        manifest,
        evidence,
        stage,
    })
}

fn read_package(
    mut stream: impl Read,
    budget: usize,
    header: &Header<'_>,
) -> Result<(Card, Manifest, Zeroizing<Vec<u8>>)> {
    let mut magic = [0; 8];
    stream.read_exact(&mut magic)?;
    ensure!(&magic == INNER, "invalid guest package");
    // Reserve at most the checked file budget once. No transient second stage.
    let mut stage = Zeroizing::new(Vec::with_capacity(budget));
    loop {
        let n = size(&mut stream, FRAME)?;
        if n == 0 {
            break;
        }
        let start = stage.len();
        ensure!(start.is_multiple_of(FRAME), "invalid guest frame");
        ensure!(n <= budget - start, StageLimit);
        stage.resize(start + n, 0);
        stream.read_exact(&mut stage[start..])?;
    }
    let signed = Signed::parse(&record(&mut stream)?)?;
    let sender = Card::verify_guest_membership(&record(&mut stream)?)?;
    ensure!(stream.read(&mut [0])? == 0, "trailing guest data");
    signed.verify(sender.signing_public_key())?;
    ensure!(signed.record_type()? == KIND, "invalid guest manifest type");
    signed.check_guest_shape(false)?;
    let manifest: Manifest = signed.payload_for(&[KIND])?;
    ensure!(
        manifest.package == hex::encode(&header.bytes[10..26])
            && manifest.commitment == commitment(header.bytes, header.stream),
        "guest header mismatch"
    );
    ensure!(
        manifest.root == sender.fingerprint()
            && manifest.head == sender.head()
            && manifest.device == sender.signing_device_id(),
        "invalid guest signer"
    );
    ensure!(
        manifest.length == stage.len() as u64 && manifest.hash == digest(&stage),
        "guest content mismatch"
    );
    check_file(&manifest.name, &stage)?;
    Ok((sender, manifest, stage))
}

// Frozen portable tables from testdata/guest/inputs-v1.json. Tested for equality.
const SUFFIXES: &[&str] = &[
    "action",
    "apk",
    "app",
    "appimage",
    "appinstaller",
    "applescript",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "bat",
    "bash",
    "bundle",
    "cab",
    "cjs",
    "class",
    "cmd",
    "com",
    "command",
    "cpl",
    "crx",
    "csh",
    "deb",
    "desktop",
    "dll",
    "dmg",
    "dylib",
    "elf",
    "exe",
    "gadget",
    "hta",
    "inf",
    "ins",
    "ipa",
    "iso",
    "isp",
    "jar",
    "jnlp",
    "js",
    "jse",
    "ksh",
    "lnk",
    "mjs",
    "mpkg",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "osax",
    "pif",
    "pkg",
    "pl",
    "ps1",
    "ps1xml",
    "ps2",
    "psc1",
    "psd1",
    "psm1",
    "py",
    "pyw",
    "rb",
    "reg",
    "rpm",
    "run",
    "scf",
    "scr",
    "scpt",
    "scptd",
    "sh",
    "shortcut",
    "so",
    "sys",
    "tool",
    "url",
    "vb",
    "vbe",
    "vbs",
    "wasm",
    "webloc",
    "workflow",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "xll",
    "xpi",
    "zsh",
];
const PREFIXES: &[&[u8]] = &[
    b"\x23\x21",
    b"\xef\xbb\xbf\x23\x21",
    b"\x4d\x5a",
    b"\x7f\x45\x4c\x46",
    b"\x00\x61\x73\x6d",
    b"\x64\x65\x78\x0a",
    b"\xfe\xed\xfa\xce",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"\xbe\xba\xfe\xca",
    b"\xca\xfe\xba\xbf",
    b"\xbf\xba\xfe\xca",
];

pub fn check_file(name: &str, content: &[u8]) -> Result<()> {
    check_basename(name)?;
    if let Some((_, suffix)) = name.rsplit_once('.') {
        ensure!(
            !SUFFIXES
                .iter()
                .any(|blocked| suffix.eq_ignore_ascii_case(blocked)),
            "excluded guest file type"
        );
    }
    check_prefix(content)
}

fn check_prefix(content: &[u8]) -> Result<()> {
    ensure!(
        !PREFIXES.iter().any(|prefix| content.starts_with(prefix)),
        "excluded guest file prefix"
    );
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
mod writer;
#[cfg(not(target_family = "wasm"))]
pub use writer::{Readers, StagedKey, stage_file};

#[cfg(test)]
mod tests;
