//! Exercise public parser boundaries with bounded edits to known fixtures.
//! The fuzzer only stores edit instructions. It never needs a user's data.
use anyhow::{Result, ensure};
use mooseoft_app::{CompanyPolicy, Device, Profile, Recovery, guest, new_phrase};
use mooseoft_file::{CollectionIndex, open_signed, verify_into_staging};
use std::io::{self, Cursor, Read};
use tempfile::{TempDir, tempdir};

const FILE: &[u8] = include_bytes!("../../testdata/packages/signed-v1.moose");
const COLLECTION: &[u8] = include_bytes!("../../testdata/packages/collection-v1.moose");

enum Parser {
    Envelope(Recovery),
    Guest(guest::GuestKey),
    Package,
    Collection,
    Contact(TempDir, Profile),
    Policy,
    Profile(TempDir, Profile),
}

pub struct Fixture {
    seed: Vec<u8>,
    parser: Parser,
}

fn profile(home: &TempDir) -> Result<Profile> {
    let owner = Recovery::derive(&new_phrase()?)?;
    Profile::create(home.path(), "Fixture", &owner, Some("disposable".into()))
}

impl Fixture {
    pub fn new(name: &str) -> Result<Self> {
        let (seed, parser) = match name {
            "guest" => {
                let index: serde_json::Value = serde_json::from_slice(include_bytes!(
                    "../../testdata/packages/guest-v1/vectors.json"
                ))?;
                let salt = hex::decode(index["salt"].as_str().expect("public fixture salt"))?;
                let key = guest::GuestKey::public_fixture(&salt, "guest/retained-sender");
                let wire =
                    include_bytes!("../../testdata/packages/guest-v1/retained-sender.mguest");
                (wire.to_vec(), Parser::Guest(key))
            }
            "envelope" | "package" | "collection" => {
                let reader = Recovery::from_paper(&format!("{}art", "abandon ".repeat(23)))?;
                let mut package = Vec::new();
                let archive = if name == "collection" {
                    COLLECTION
                } else {
                    FILE
                };
                open_signed(archive, &reader.signed_reading)?.read_to_end(&mut package)?;
                if name == "envelope" {
                    (archive.to_vec(), Parser::Envelope(reader))
                } else if name == "package" {
                    (package, Parser::Package)
                } else {
                    let mut tar = Vec::new();
                    ensure!(verify_into_staging(&package[..], &mut tar)?.is_collection());
                    (tar, Parser::Collection)
                }
            }
            "policy" => {
                let owner = Recovery::derive(&new_phrase()?)?;
                let (_, card) = Device::enroll(&owner, "Fixture")?;
                (owner.sign_company_policy(&card, 1)?, Parser::Policy)
            }
            "contact" => {
                let home = tempdir()?;
                let sender = profile(&home)?;
                let intro = sender.introduction(&sender.unlock(Some("disposable".into()))?)?;
                let receiver = profile(&home)?;
                (intro, Parser::Contact(home, receiver))
            }
            "profile" => {
                let home = tempdir()?;
                let local = profile(&home)?;
                (std::fs::read(local.path())?, Parser::Profile(home, local))
            }
            _ => anyhow::bail!("unknown format"),
        };
        let fixture = Self { seed, parser };
        ensure!(fixture.accepts(&fixture.seed), "fixture rejected");
        Ok(fixture)
    }

    fn accepts(&self, bytes: &[u8]) -> bool {
        match &self.parser {
            // Exercise the same one-shot review as the browser. Never approve a download.
            Parser::Guest(key) => guest::review(bytes, key).is_ok(),
            Parser::Envelope(reader) => open_signed(bytes, &reader.signed_reading)
                .and_then(|mut stream| Ok(io::copy(&mut stream, &mut io::sink())?))
                .is_ok(),
            Parser::Package => {
                // Reframing is allowed when it preserves the authenticated file content.
                let mut staged = Vec::new();
                verify_into_staging(bytes, &mut staged).is_ok_and(|package| {
                    assert!(!package.is_collection());
                    assert!(staged == include_bytes!("../../testdata/packages/message.txt"));
                    true
                })
            }
            Parser::Collection => {
                // Both indexers validate structure. Only the enclosing package authenticates content.
                let length = bytes.len() as u64;
                let streaming = CollectionIndex::read(bytes, length);
                let seekable = CollectionIndex::read_seekable(Cursor::new(bytes), length);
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
            Parser::Policy => CompanyPolicy::verify(bytes).is_ok(),
            Parser::Contact(_home, receiver) => receiver.import(bytes, None).is_ok(),
            Parser::Profile(home, local) => {
                // Replace only our own disposable vault record. Never unlock edited input.
                std::fs::write(local.path(), bytes).expect("write disposable profile");
                Profile::load(home.path(), local.card.fingerprint()).is_ok()
            }
        }
    }

    pub fn exercise(&self, edits: &[u8]) {
        let mut bytes = self.seed.clone();
        for edit in edits.chunks(4).take(8) {
            if bytes.is_empty() {
                break;
            }
            let at = usize::from(u16::from_le_bytes([edit[0], *edit.get(1).unwrap_or(&0)]))
                % bytes.len();
            let value = *edit.get(2).unwrap_or(&1);
            match edit.get(3).copied().unwrap_or(0) % 4 {
                0 => bytes[at] ^= value,
                1 => bytes.truncate(at),
                2 => {
                    bytes.remove(at);
                }
                _ => bytes.insert(at, value),
            }
        }
        let accepted = self.accepts(&bytes);
        if bytes == self.seed {
            assert!(accepted);
        } else if matches!(
            self.parser,
            Parser::Envelope(_) | Parser::Guest(_) | Parser::Contact(..) | Parser::Policy
        ) {
            assert!(!accepted, "changed authenticated record accepted");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_public_and_disposable_fixtures() -> anyhow::Result<()> {
        for name in [
            "envelope",
            "guest",
            "package",
            "collection",
            "contact",
            "policy",
            "profile",
        ] {
            let fixture = Fixture::new(name)?;
            assert!(fixture.accepts(&fixture.seed), "{name} seed rejected");
            assert!(!fixture.accepts(&[]), "{name} accepted empty input");
            for edits in [
                b"".as_slice(),
                b"change",
                b"truncate",
                &[0xff; 32],
                &[0, 0, 0, 1, 0],
            ] {
                fixture.exercise(edits);
            }
        }
        assert!(Fixture::new("unknown").is_err());
        Ok(())
    }
}
