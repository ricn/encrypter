# English recovery v1 and offline membership

## Recovery derivation

Encode 32 random OS bytes with English BIP-39 and the eight-bit checksum. Parse exactly 24 words with checksum validation. Apply BIP-39 NFKD normalization and PBKDF2-HMAC-SHA-512, 2,048 rounds, with an empty BIP-39 passphrase to obtain 64 bytes.

Paper backup v1 derives the signing root and the recovery recipient with distinct labels. HKDF-Extract uses SHA-256 with the seed as input key material and the UTF-8 salt `Mooseoft Encrypter identity v1`. Independently expand 32 bytes for each of the following labels. All labels in this profile omit trailing terminators.

| HKDF info | Use |
| --- | --- |
| `root-signing-ml-dsa-87` | FIPS 204 ML-DSA-87 key generation seed |
| `recovery-mlkem1024-p384` | 32-byte private seed for the signed-file ML-KEM-1024 + P-384 hybrid. Expand directly with SHAKE256 to the 64-byte ML-KEM seed followed by the 48-byte P-384 scalar seed. |

The 32-byte HKDF output for the recovery recipient is the hybrid private seed itself. Apply SHAKE256 to those exact bytes and take 112 bytes in total. Do not apply a labeled HPKE `DeriveKeyPair` step before expansion. That would produce a different recovery recipient.

The identity fingerprint is SHA-256 over the UTF-8 string `Mooseoft Encrypter identity fingerprint v1`, one zero byte and the raw 2,592-byte ML-DSA-87 root public key. Stable machine-readable identifiers use full lowercase hexadecimal. The English words alone reproduce both keys. [Public test vector](../../testdata/identity/recovery-v1.json)

The paper backup identifies its recovery version alongside the fingerprint. Restore accepts the printed prefix `v1:` and the 24 English words. Unlabelled words use the v1 derivation. An unknown prefix stops recovery. [Format evolution](../../ARCHITECTURE.md#compatibility-and-upgrade-gates)

## Signed record encoding

All signed payloads in this offline profile are fixed-length, definite CBOR arrays with the exact field order given below. Use RFC 8949 preferred serialization (shortest integer and length representations), UTF-8 text, byte strings, unsigned integers and CBOR booleans as specified. The envelope is an untagged COSE_Sign1 array with attached payload, empty unprotected map and empty external AAD. The protected header bytes are exactly `a1 01 38 31`, an algorithm map selecting ML-DSA-87 (−50). The signature covers the deterministic CBOR encoding of `["Signature1", h'a1013831', h'', payload_bstr]`. Use pure ML-DSA-87 with an empty ML-DSA context and a 4,627-byte signature as specified in [RFC 9964](https://www.rfc-editor.org/rfc/rfc9964.html). Reject additional fields, duplicate keys, alternate encodings, tags and trailing bytes. Each complete signed record is at most 65,536 bytes.

The first item of each signed record is its type and version, encoded as 1–64 lowercase ASCII letters, digits, dots or hyphens. Readers inspect that field before decoding the remaining items and require the fixed v1 signature suite.

## Single-device membership

At enrollment, the identity root signs this four-field device membership record.

```text
["mooseoft.membership.mlkem1024.v2",
 [name, root_mldsa87, generation, signing_mldsa87, management_mldsa87, endpoint_mldsa87],
 daily_public_bstr, recovery_public_bstr]
```

The name and generation are CBOR text. The four ML-DSA public keys and both recipient keys are byte strings. Daily and paper keys must differ and use the 1,665-byte encoding in the signed envelope specification.

The generation is a fresh random 16-byte identifier in hex. Each signing public key contains exactly 2,592 raw FIPS 204 bytes. The endpoint key is reserved for application-level proof of possession in a future transport profile. The daily reading key and device signing, management and endpoint credentials are generated independently on enrollment. Names are 1–128 UTF-8 bytes, trimmed, with alphanumerics, spaces, hyphens, underscores, periods and apostrophes allowed. The head digest is SHA-256 of the complete encoded membership COSE_Sign1, including its signature. The signing device is identified by the lowercase hexadecimal SHA-256 digest of its raw signing public key. The root fingerprint is derived from the validated root key.

A replacement restored from paper starts a fresh generation and reading key. Root possession authenticates a branch. The owner shares the full head digest as the device code through an independently trusted channel. This digest commits to the root, generation and all device keys. Management transitions, scoped removals and linked-device history require a future membership profile.

## Offline company recovery policy

A company authority uses its paper-derived ML-DSA-87 root to sign the following canonical record with the v1 signed encoding. The authority can designate itself or a separately verified recovery contact.

```text
["mooseoft.company-recovery.v1", authority_root_public_bstr, revision,
 recovery_root_fingerprint, recovery_recipient_sha256, recovery_display_name]
```

The revision is a positive unsigned 64-bit integer. The fingerprint and digest are canonical lowercase hex. The digest covers the canonical 1,665-byte signed-envelope paper recipient key. The display name follows the contact name rules. The installer verifies the signature, compares the derived authority fingerprint against an independently supplied pin, and checks the recovery identity and paper key against a verified contact. For the profile’s own identity it checks its enrolled membership directly. Later revisions must come from the pinned root. Reinstalling the same authenticated instructions is idempotent.

Enrolled profiles use version 2 of the local profile envelope. Its required `company_policy` field stores the pinned authority fingerprint, accepted revision, and hex-encoded signed record. They must agree on every load. Personal profiles retain their v1 encoding. Earlier readers reject managed profile version 2. Managed writes resolve the recovery contact under the ordinary freshness, conflict and retirement rules. The signed archive uses the ordinary intended-recipient role and both current recipient wraps. An unchanged historical inner signature can only be rewrapped for company recovery if it already authorizes that recovery identity and key. Contact updates and policy installation share the publication lock.

## Offline contact exchange

The authorized device signing key signs this array.

```text
["mooseoft.contact.v1", issued, expires, membership_evidence_bstr]
```

Times are unsigned Unix seconds. The validity interval is half-open and lasts exactly 2,592,000 seconds. Evidence is the full root-signed membership record as a CBOR byte string. Verify both signatures before accepting the card. Import preserves local names and rejects future issue times. For new encryption the sender must also have confirmed that exact device code independently within the previous 2,592,000 seconds according to the local clock. The local interval is half-open. Future-dated confirmations fail. Receiving a card updates only its signed issue and expiry evidence. A newly observed conflicting authorized branch pauses sending until independent confirmation. Selecting a replacement permanently retires the previous pinned head locally. Earlier local pins require a new device confirmation. The contact-book envelope uses the v1 data member `device-confirmations.v1` so prototype readers cannot silently discard retirement decisions.

The optional replacement card is device-signed with the same suite as an ordinary card. Its final byte string is a separate root-signed record. Both digests are canonical lowercase hex.

```text
["mooseoft.contact.replacement.v1", issued, expires, membership_evidence_bstr, root_proof_bstr]
["mooseoft.device-replacement.v1", retired_membership_head, replacement_membership_head]
```

Check the root signature against the root in the verified membership and require the replacement digest to equal the exact attached membership head. The heads must differ. Import retires the named old head for that root and records the new evidence in one locked update. An already retired identity stays retired. Replaying a recognized old card cannot reactivate it. A notice cannot independently confirm a replacement for sending. Historical archive verification keeps applicable sender warnings.

This profile has no network addresses. The signed formats are development formats. The [model-assisted review](../audits/2026-12-11-6.3-astra-ultra-80bf463.md#construction-and-format-evidence) covers key derivation, membership and archive signatures.

## Managed recovery approval v1

The public kit contains an existing company policy, a current contact or replacement card and one additional attached COSE_Sign1 record. Use the same signed record encoding and 64 KiB limit for each file. The dedicated IT device signs the following array using its daily signing key.

```text
["mooseoft.company-renewal.v1", it_membership_bstr, organization,
 authority_fingerprint, policy_sha256, recovery_fingerprint,
 recovery_device_code, contact_sha256, sequence, confirmed, expires]
```

The membership field contains the full signed membership bytes. Verify the membership, its SHA-256 against the independently pinned IT device code, and the approval signature. The signer identity must differ from the policy issuer and recovery identity. The organization follows the contact name rules and must equal the configured organization. Digests are lowercase hexadecimal SHA-256 of the entire corresponding signed file. The recovery device code hashes its membership evidence. Match both fingerprints against the verified policy and check the card's membership, device signature and permanent recovery key.

Sequence is a positive unsigned 64-bit integer. Times are unsigned Unix seconds. Confirmation must fall within the card interval. Require `confirmed <= now < min(card_expires, expires)` and `0 < expires - confirmed <= 2592000`. Reject lower or conflicting sequences, time rollback across approvals and retired devices. Identical replay preserves the original deadlines. Device changes require independent administrative approval and policy changes require a higher signed revision. No change to archive bytes, policy encoding, existing contact rules or paper derivation is required.

The [public example](../../testdata/identity/managed-v1/) has fixed timestamps and disposable identities. The accompanying pins supply independent test inputs only. [Python verification](../../tests/signature_interop.py) checks all signatures and bindings without invoking the Rust parser.
