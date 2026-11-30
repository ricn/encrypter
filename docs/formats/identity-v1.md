# English recovery and offline membership v1

## Recovery derivation

Encode 32 random OS bytes with English BIP-39 and the eight-bit checksum. Parse exactly 24 words with checksum validation. Apply BIP-39 NFKD normalization and PBKDF2-HMAC-SHA-512, 2,048 rounds, with an empty BIP-39 passphrase to obtain 64 bytes.

HKDF-Extract uses SHA-256 with the seed as input key material and the UTF-8 salt `Mooseoft Encrypter identity v1`. Independently expand 32 bytes for each of the following labels. All labels in this profile omit trailing terminators.

| HKDF info | Use |
| --- | --- |
| `root-signing-ed25519` | Ed25519 signing seed |
| `recovery-age-x25519` | Raw native age X25519 identity secret, before standard scalar processing |

The identity fingerprint is SHA-256 over the UTF-8 string `Mooseoft Encrypter identity fingerprint v1`, one zero byte and the raw 32-byte Ed25519 root public key. Stable machine-readable identifiers use full lowercase hexadecimal. The recovery recipient uses standard lowercase age Bech32 encoding. The English words alone reproduce both keys. [Public test vector](../../testdata/identity/recovery-v1.json)

## Signed record encoding

All signed payloads in this offline profile are fixed-length, definite CBOR arrays with the exact field order given below. Use RFC 8949 preferred serialization (shortest integer and length representations), UTF-8 text, unsigned integers and CBOR booleans as specified. The envelope is an untagged COSE_Sign1 array with attached payload, empty unprotected map and empty external AAD. The protected header bytes are exactly `a1 01 32`, an algorithm map selecting Ed25519 (−19). The signature covers the deterministic CBOR encoding of `["Signature1", h'a10132', h'', payload_bstr]`. Sign with ordinary Ed25519 and strictly verify the 64-byte signature. Reject additional fields, duplicate keys, alternate encodings, tags and trailing bytes. Each complete signed record is at most 65,536 bytes.

## Single-device membership

All Mooseoft X25519 recipient fields use the canonical 32-byte little-endian encoding of a coordinate in the range `0 <= u < 2^255 - 19`. Reject low-order inputs and noncanonical coordinates on import. The exact recipient bytes participate in age key derivation.

The root signs the following array. All fields are CBOR text. The offline profile implements the root-authorized starting state of each generation.

```text
["mooseoft.membership.v1", name, root_ed25519, generation, recovery_age,
 reading_age, signing_ed25519, management_ed25519, wrapping_age, endpoint_ed25519]
```

The generation is a fresh random 16-byte identifier in hex. Ed25519 public keys are raw 32-byte keys in hex. The account reading key, device wrapping key and device signing, management and endpoint credentials are generated independently on enrollment. Names are 1–128 UTF-8 bytes, trimmed, with alphanumerics, spaces, hyphens, underscores, periods and apostrophes allowed. The head digest is SHA-256 of the complete encoded membership COSE_Sign1, including its signature. The signing device is identified by its signing public key. The root fingerprint is derived from the validated root key.

A replacement restored from paper starts a fresh generation and reading key. Root possession authenticates a branch. Choosing between branches requires explicit confirmation of the root fingerprint, generation and head. Management transitions, scoped removals and linked-device history require a future membership profile.

## Offline contact exchange

The authorized device signing key signs this array.

```text
["mooseoft.contact.v1", issued, expires, membership_evidence_hex]
```

Times are unsigned Unix seconds. The validity interval is half-open and lasts exactly 2,592,000 seconds. Evidence is the full root-signed membership record in hexadecimal. Verify both signatures before accepting the card. Import preserves local names and verifies future issue times. Use a separately confirmed root pin for sending. Importing the same head can refresh its validity. A different root-signed head for a known identity records a conflict, including when discovered inside an eligible signed file. Resolution selects the independently confirmed tuple from the retained records. If a storage limit prevents retaining new evidence, persist the conflict and the previously selected checkpoint before returning. A signed file alone cannot supply a freshness assertion for new encryption.

This profile has no network addresses. The signed formats are development formats. The review record describes the source assessment, regression tests, and outstanding release work. [Signed format review](../signed-format-review-2026-11-29.md)
