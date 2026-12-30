# Guest attachment v1 — draft for review

[Issue #173](https://github.com/ricn/encrypter/issues/173) · [Trust model](../threat-model.md#guest-attachments-proposed) · [Browser decision and measurements](../guest-feasibility.md) · [Independent review #174](https://github.com/ricn/encrypter/issues/174)

**Candidate for compatibility testing.** No client implements this format. See the [scoped design review](../audits/2026-12-30-guest-v1.md) and [candidate vectors](interop-guest-v1.md). Resolve the remaining [device measurements](https://github.com/ricn/encrypter/issues/171) and [download tests](https://github.com/ricn/encrypter/issues/172) before accepting the design. Keep production implementation gated on resolution of the open items and acceptance of a specific revision and vector set in #174. The [signed package v1](package-v1.md), named contact rules, [paper derivation](identity-v1.md#recovery-derivation) and published vectors stay unchanged.

A sender signs one regular file for one fresh guest credential. The optional retained sender and mandatory company recipient, when applicable, can independently read the same contents using their existing daily or paper credentials. An authorized reader may redistribute the contents. A signed guest role lets a conforming reader establish that the signing device authorized **this credential for this package**. It provides no evidence of the guest's identity.

## Dispatch and limits

Read exactly seven bytes at offset zero. Extensions, MIME types, filenames and matching labels have no effect on dispatch.

| ASCII prefix | Only permitted interpretation |
| --- | --- |
| `MOOSECT` | Existing signed envelope. The browser asks for a guest copy without requesting a key. Native errors are final. |
| `MOOSEGT` | Guest envelope. Require version byte `0x01` and suite byte `0x01`, then follow this draft. |
| Anything else, including short input | Reject. Never scan for a later prefix, retry another suite or fall back after failure. |

Legacy [v1 readers](../../crates/mooseoft-file/src/envelope.rs) require `MOOSECT` and reject guest bytes. Guest suite 1 selects **all** algorithms and encodings below. Each inner magic, signed record type and membership version must also match. Numbers are decimal unless prefixed with `0x`. `u8` and `u32` encode unsigned integers in one and four big-endian bytes. `||` denotes concatenation. Quoted labels in byte expressions are exact ASCII without a terminator. `H(x)` is the 32 raw bytes of SHA-256. `hex(x)` is lowercase hexadecimal text, two characters per byte.

Apply the same provisional bounds in the writer, native reader and browser worker. These tighten the [trial ceilings](../guest-feasibility.md#proposed-limits-for-the-next-experiment) where the fixed layout permits it.

| Resource | Limit |
| --- | ---: |
| Input attachment or staged ciphertext | 5,242,880 bytes |
| Original file and single private plaintext stage | 4,194,304 bytes each |
| Recipient header | 6,938 bytes |
| Native identity entries / native slots | 2 / 4 |
| Inner file frames | 64 of at most 65,536 bytes each |
| Signed records | Exactly 2 of at most 65,536 bytes each |
| Original basename | 1–255 UTF-8 bytes |
| Worker | One operation, one reviewed result, at most one export per approval |

Preflight the pinned source or browser File size before collecting bytes. Check again in Rust. Bound counts, lengths, nested arrays and conversions before allocating or reading variable fields. Count actual input, content, frames and output with checked arithmetic, including when a source grows. Reject excess bytes instead of treating a limit as EOF. Account separately for the approved download Blob and browser copies. Never allocate from an unchecked signed length.

## Credential and matching reference

Use the existing system randomness and secret handling in [mooseoft-identity](../../crates/mooseoft-identity/src/recipient.rs). Draw independent uniform values for every creation attempt, including retries. Propagate generation failures. Do not derive the file key from the guest key or from identity material.

| Symbol | Bytes | Purpose |
| --- | ---: | --- |
| `G` | 32 | Secret guest credential, delivered separately |
| `F` | 32 | Secret file key shared by the authorized access paths |
| `P` | 16 | Public random package identifier |
| `N` | 12 | Guest wrapping nonce |
| `S`, `R` | 32, 7 | Stream salt and nonce prefix |

Use fresh, independent HPKE encapsulation randomness for each native slot. Keep secret values, derived keys, text and QR out of logs, errors, snapshots and persistent state. Clear temporary secrets where supported. No raw or reversibly encoded credential or unwrapped file key appears in the header or signed records.

### Text and QR

Use [RFC 4648 Base32](https://www.rfc-editor.org/rfc/rfc4648.html#section-6), alphabet `ABCDEFGHIJKLMNOPQRSTUVWXYZ234567`, most significant bits first, uppercase, without padding.

1. Append the first three bytes of `H("Mooseoft guest v1 text" || G)` to `G`. Encode all 35 bytes as 56 symbols. The checksum detects typing errors only.
2. Canonical text is the literal `MG1-` followed by 14 groups of four symbols with one ASCII hyphen between groups (73 ASCII bytes total). Emit one QR byte-mode segment carrying exactly these 73 bytes. A scanner checks the complete decoded payload bytes, without text conversion, trimming or URL handling. Segment choices are immaterial on input. No URL, extra fields, label, newline or terminator. Bound the image dimensions, total pixels and decoder work before processing a frame. Reject ambiguous scans and any result other than one complete canonical payload. Never accept compact text from the scanner.
3. Manual entry and paste also accept `MG1-` followed by all 56 symbols without group separators (60 bytes). Apply the length bound before copying or decoding. Require one of these exact shapes, decode to 35 bytes, check the checksum and require exact re-encoding in the input shape. Reject other versions, aliases, whitespace, case variants, padding, mixed separators, non-ASCII input and unrelated QR payloads. Never navigate to scanned text.

Display the first four symbols of unpadded Base32 of `P` as a public matching reference. It can collide. It is separate from the key and grants no role. Keep all per-share data out of reader URLs and requests.

## Outer envelope

The header is `A`. The complete attachment is `A || T || encrypted_segments`. Field offsets start at zero.

| Offset | Bytes | Field |
| ---: | ---: | --- |
| 0 | 7 | ASCII `MOOSEGT` |
| 7 | 1 | Envelope version `0x01` |
| 8 | 1 | Suite `0x01` |
| 9 | 1 | Native slot count `n`, exactly 0, 2 or 4 |
| 10 | 16 | `P` |
| 26 | 12 | `N` |
| 38 | 48 | Guest wrap `W` including its 16-byte tag |
| 86 | `1713 × n` | Ordered native slots, with no length prefixes |
| `86 + 1713 × n` | 40 | Stream header `T = u8(40) \|\| S \|\| R` |
| `126 + 1713 × n` | To EOF | Authenticated encrypted segments |

Define `C` as the first 26 bytes, including `n` and `P`. Thus `A = C || N || W || slots`. Reject repeated identical native slots. The header exposes the number of native slots. It contains no names, fingerprints, public recipient keys or role labels.

### Guest wrap and signed binding

Use [HKDF-SHA256](https://www.rfc-editor.org/rfc/rfc5869.html) and the existing [AES-256-GCM](https://www.rfc-editor.org/rfc/rfc5116.html#section-5.2) provider. Separate the two outputs with distinct labels.

```text
prk = HKDF-Extract(salt=P, IKM=G)
K   = HKDF-Expand(prk, info="Mooseoft guest v1 wrap" || C, L=32)
B   = HKDF-Expand(prk, info="Mooseoft guest v1 role" || C, L=32)
W   = AES-256-GCM.Seal(key=K, nonce=N, plaintext=F, aad=C)
```

Use `K` for exactly one seal. Serialize ciphertext followed by the full tag. The guest reader derives both outputs from the **same** parsed `G` and received `C`. Authenticate `W` before using its 32-byte plaintext. Keep the locally derived `B` with that opening result for the role check. `B` is a comparison value in the encrypted signed audience. Never use it as a key or accept it from the caller as proof of access.

### Native wraps

Create two slots per distinct signed identity in the order specified under [Audience](#audience). Use the [v1 hybrid representation](package-v1.md#signed-envelope) and [HPKE Base single-shot API](https://www.rfc-editor.org/rfc/rfc9180.html#section-6) with KEM `0x0051` (ML-KEM-1024 + P-384), KDF `0x0002` (HKDF-SHA384) and AEAD `0x0002` (AES-256-GCM). Use the same pinned hybrid profile as v1. For zero-based slot index `i` use the following inputs.

```text
info_i = "Mooseoft guest v1 native" || C || u8(i)
(enc_i, ct_i) = SealBase(public_key_i, info_i, empty_aad, F)
slot_i = enc_i || ct_i
```

Each slot comprises the 1,665-byte encapsulation then 48 ciphertext and tag bytes at sequence zero. Every reader checks the layout of **all** slots, including unused ones. Treat the first 1,568 encapsulation bytes as opaque ML-KEM ciphertext. Require the remaining 97 bytes to be a valid [uncompressed P-384 point](https://www.rfc-editor.org/rfc/rfc9180.html#section-7.1.1) in canonical form. This structural check does not establish that a slot can be opened. Do not use the v1 envelope's info string. Open with the matching info, key and empty AAD. Require exactly one successful native slot for the supplied credential, returning 32 bytes. Keep its index and the actual credential's key digest and type with the result. Never fall back between identity and guest access.

### Stream

Reuse the [v1 segmented implementation](../../crates/mooseoft-file/src/envelope.rs) with the guest header bytes. For [AES256_GCM_HKDF_4KB](https://developers.google.com/tink/streaming-aead/aes_gcm_hkdf_streaming) use input key `F`, associated data `H(A)`, HKDF-SHA256 salt `S`, info `H(A)` and output length 32. Require the exact 40-byte header beginning with `0x28`.

For segment index `j` starting at zero, AES-256-GCM uses nonce `R || u32(j) || u8(final)`, empty segment AAD and a 16-byte appended tag. The final flag is 1 only for the last segment, otherwise 0. First plaintext capacity is 4,040 bytes, then 4,080 bytes. Fill every nonfinal segment. A segment with exactly full capacity can be final. Require a nonempty final segment, no counter wrap and authenticated EOF. The inner package exists even for an empty original.

For inner length `m`, the segment count is `ceil((m + 40) / 4080)`. The wire length is `86 + 1713 × n + 40 + m + 16 × segment_count`. The framing and record ceilings give an inner upper bound of 4,325,652 bytes, at most 1,061 segments and a wire upper bound of 4,349,606 bytes. The 5 MiB preflight limit does not permit larger individual fields or extra data.

The writer knows `A` and `T` before signing. It signs `H(A || T)` inside the manifest in addition to authenticating the stream. This fixes the exact wrap bytes, order and stream parameters under the sender's signature. Changing a wrap requires a newly authorized signature.

## Signed inner package

The authenticated stream contains the following bytes in order.

| Bytes | Meaning |
| --- | --- |
| ASCII `MOOSEGP` followed by `0x01` | Inner magic and version |
| Zero or more `u32(size) \|\| data` frames | Exactly `size` content bytes, 1–65,536 per frame. Only the last may be short. |
| `u32(0)` | End of file content, including for an empty original |
| `u32(size) \|\| manifest` | One device-signed COSE_Sign1, 1–65,536 bytes |
| `u32(size) \|\| membership` | One root-signed membership v2 COSE_Sign1, 1–65,536 bytes |
| EOF | No padding, extra record, appended stream or trailing byte |

Use the [identity signed record encoding](identity-v1.md#signed-record-encoding) exactly, including untagged attached COSE_Sign1, protected bytes `a1 01 38 31`, empty unprotected map and external AAD, pure ML-DSA-87 and empty signature context. Enforce definite arrays of the specified lengths, preferred CBOR encodings, exact field types and canonical round trips. Validate the structure before general decoding. The manifest payload has at most three nested array levels counting its top array. No maps in the payload, tags, indefinite items, unsupported types, additional fields or unknown versions.

### Manifest

The device signs this ten-item array. All identifiers and digests shown as `hex` are CBOR text. `length` is an unsigned CBOR integer. `basename` and the type string are CBOR text.

```text
["mooseoft.guest.file.v1", hex(P), hex(H(A || T)),
 sender_root_fp, signing_device, membership_head, audience,
 basename, length, hex(H(content))]
```

- Require exact matches for the package identifier and header commitment. Require the precise guest type before decoding version-specific fields. Reject v1 file and collection records.
- Verify the full [root-signed membership v2](identity-v1.md#single-device-membership). Apply [`Card::verify`](../../crates/mooseoft-identity/src/membership.rs) semantics, including four distinct valid ML-DSA public keys and two distinct, validated canonical hybrid keys. Verify the manifest with the authorized device signing key in that membership. Match the root fingerprint, `signing_device = hex(H(raw_signing_public_key))` and `membership_head = hex(H(membership))` to that evidence. Each is exactly 64 lowercase hex characters.
- Apply the existing [portable basename check](../../crates/mooseoft-file/src/package.rs) to the exact UTF-8 bytes. No paths, separators, reserved device names, controls, directional overrides or isolates, Windows-forbidden characters, trailing space or trailing dot. Do not repair an invalid name. Treat it as untrusted display text even after verification.
- Compute the length and digest over concatenated frame data alone. Require both to match. Do not interpret the data as a collection, executable instruction, path, markup or link. Native creation accepts a single pinned, regular, non-executable input only. No permissions, execution flags, directories, links, compression or nested extraction are defined. A valid signature cannot classify arbitrary content as safe.

### Audience

The audience is a definite array of one to three entries. The first is the only guest role. The remaining zero to two entries are native identities, strictly increasing by root fingerprint. Codes are unsigned CBOR integers. Square brackets here denote exact CBOR arrays.

```text
guest    = [0, B]
identity = [roles, root_fp, head, daily_digest, paper_digest]
```

`B` is a 32-byte CBOR byte string. Every identity field after `roles` is 64 lowercase hex characters of CBOR text. The fingerprint and membership head follow the same definitions as the sender's. Each key digest is `hex(H(canonical_public_key))` over the exact 1,665 bytes of the respective hybrid recipient key.

| `roles` | Meaning | Required relationship |
| ---: | --- | --- |
| 1 | Retained sender | Exactly the signing membership with **Include me** on |
| 2 | Company recovery | The mandatory custodian, independent of **Include me** |
| 3 | Both roles | Sender and mandatory custodian are the same membership and **Include me** is on |

Reject all other codes, duplicate roots, repeated key digests, conflicting memberships, multiple retained or company roles, missing or additional guest entries and named contacts. The retained bit (codes 1 and 3) is valid only on the signing root. All daily and paper digests must be pairwise distinct across the entire native audience, including across key types. Every entry for the sender's root must match the attached membership head and both key digests, including a company-only entry. A company role for that root still grants access when **Include me** is off. Show that mandatory access explicitly. Never merge different heads for one root.

For zero-based native entry `k` (excluding the guest), slot `2k` is daily and slot `2k + 1` is paper. Require `n = 2 × (audience length − 1)`. The writer derives the roles, digests and slots from the same authorized card snapshots. It must include the verified company entry when required and omit it otherwise. A reader validates all signed structure and its own credential. It cannot independently establish a remote sender's installed policy or test other readers' private keys. Check those obligations at creation and with independent recovery fixtures.

## Authorization and recovery

1. **Open privately.** [mooseoft-identity](../../crates/mooseoft-identity/src/lib.rs) handles credentials and wrapping. [mooseoft-file](../../crates/mooseoft-file/src/lib.rs) authenticates the full stream and validates framing, both records, content and the entire audience. Keep the opening evidence tied to that operation. No plaintext or review metadata leaves private staging yet.
2. **Authorize one access path.** [mooseoft-app](../../crates/mooseoft-app/src/files.rs) checks the selected credential as described below before observing sender evidence, assessing trust or returning a review. A malformed audience invalidates the package for every reader. A well-formed credential binding or digest that fails to match the selected credential denies that path. Other readers cannot infer a match or mismatch for a credential they do not hold. Never authorize from a file key, slot, public reference, display name or UI flag alone.
3. **Review and release.** Bind the approval to the same staged bytes and checked report. Refusal, cancellation before handoff, changed input or key, stale worker results and failed checks release nothing. A second attempt needs a new check. Do not reread the source for export.

| Path | Additional required checks |
| --- | --- |
| Guest | The guest wrap opened under this credential. Compare the locally derived binding with the signed `B` in constant time. Require the signed package ID and header commitment to match. A retained sender or custodian who knows `F` cannot present that value in place of `G`. |
| Native daily | Require the matching root, the daily slot for that entry, the actual daily public key digest, the signed membership head and both key digests of the validated local card. The unlocked device must match that card. A different head fails daily authorization even after restoring the same root. |
| Native paper | Require the root derived from the supplied paper, the paper slot for that entry and the actual permanent public key digest. No local card is required. A newer local membership can have a different head and daily key. If the local head matches the signed one, verify both key digests against that card. |

The browser shows **Signature valid · Sender identity unconfirmed** with the checked name, length and signing name. It has no trusted contact history. Only explicit approval can accept an unfamiliar signer. No trust record is created. Follow the [browser-managed download decision](../guest-feasibility.md#saving-a-verified-file) for the complete approved bytes. No browser key recovery, uploads, previews or automatic downloads.

Native clients reassess role and mutable trust under the home lock when a profile is available. A changed report requires fresh review. Daily and paper recovery can export the original bytes without the guest key, even when new encryption is paused. Native file publication remains exclusive. Neither recovery path reconstructs or displays the guest credential.

This draft rejects guest archive rewrap, slot replacement and in-place conversion in either direction. A byte-for-byte copy preserves every signature, role and original access path. To change access, recover the contents through an authorized review and sign a fresh package under current policy, with new randomness. Keep the original as evidence. This does not revoke the earlier pair. Existing signed v1 rewrap behavior remains unchanged.

### Failure handling

Distinguish unsupported input, size limits, malformed key text, failed opening, invalid signed evidence, missing authorization, cancellation and I/O failure internally. Never include a key, original content or unverified metadata in diagnostics. An unlock failure can suggest checking the matching message or obtaining a fresh copy. Do not reveal which native slot worked. Integrity and authorization failures have no approval override. On refusal before handoff, discard staged data and invalidate the operation. Issue no download, native output or usable key. A failure after a native commit or after a browser request must be reported according to the actual handoff state.

## Compatibility checks

The [candidate corpus and reproduction instructions](interop-guest-v1.md) follow the [v1 interop approach](interop-v1.md) in a separate `testdata/packages/guest-v1/` namespace. The matrix below also specifies follow-up checks for future clients. Use public synthetic test material only. Keep deterministic inputs in tests. Never introduce a production seed override.

### Field-by-field expectations

Have an independent writer produce complete attachments and machine-readable expectations. Use a second reader to check Rust-produced attachments even when randomized bytes differ. Both readers must agree on every field and the authorized result. Compare intermediate values privately in the test harness and report only case identifiers and failed field names.

| Boundary | Record or independently recompute |
| --- | --- |
| Source and credentials | Exact original bytes and basename, length, content digest, disposable sender, retained and company memberships, each public key digest, test entropy inputs for `P`, `G`, `F`, `N`, `S`, `R`, public encapsulations and signatures for replay of randomized provider operations |
| Text and QR | Checksum bytes, 56 symbols, grouped and compact text, exact QR payload, decoded secret equality, four-symbol public reference |
| Dispatch and wraps | Magic, version, suite, count, `P`, exact `C`, HKDF inputs and both outputs, nonce, wrap AAD, ciphertext and tag, each indexed HPKE info, encapsulation, ciphertext, expected opening credential and slot |
| Stream | Exact `A`, `T`, `H(A)`, `H(A \|\| T)`, stream derivation, segment boundaries, indices, final flags, nonces, tags, authenticated EOF and total encoded length |
| Signed bytes | Inner magic, every frame length, zero terminator, both record sizes, canonical CBOR payloads, protected headers, signature inputs and signatures, membership head, root, signing device, every manifest field and role in order |
| Application | Expected parse, unwrap, verification, role match, sender review, approval or refusal, and released byte count and digest for each path. For empty input distinguish a successful zero-byte download from no request. |

### Required outcomes

| Fixture or mutation | Expected result |
| --- | --- |
| Guest only, guest plus retained sender, guest plus company, all three | Correct guest key reaches review in each case. Each included identity independently recovers the original with daily and paper credentials. An omitted or unrelated identity gets no access. |
| Company is the signing membership | One native pair. Code 2 with retention off, code 3 with retention on. Reject conflicting heads or two entries for that root. |
| Empty, 1 byte, 4,027/4,028/4,029 bytes, 65,535/65,536/65,537 bytes, 4 MiB | Exact round trip. The first frame’s data starts after 12 bytes, so 4,028 data bytes fill the first stream segment. Also create inner packages ending one byte before, at and after a full final segment. |
| 4 MiB + 1 original, 5 MiB + 1 attachment, excess frame, oversized record, malformed length, deep or noncanonical CBOR | Refuse before exceeding the relevant allocation or staging bound. No truncation to fit. |
| Wrong key, wrong context, malformed text, bad checksum, unrelated or URL QR, extra characters, identical public reference on different pairs | Invalid encoding or unwrap fails. A matching label grants nothing. Both valid text forms and the canonical QR yield the same credential. |
| Wrong prefix, unknown suite or version, v1 renamed as guest, guest renamed as v1, failed signed v1 read, guest bytes given to old client | Only the wire prefix selects a parser. No fallback. Old clients reject guest input. |
| Changed header, reordered or duplicate slots, modified stream header or tag, truncated or appended input, extra final segment | Reject. Include a freshly authenticated stream with an unchanged original signature and changed header to isolate the signed header check. |
| Invalid basename, collection, digest or length mismatch, invalid manifest or membership signature, unauthorized signer, duplicate, reordered, missing or conflicting roles | Reject before review. Rebuild outer authentication and sign malformed records where needed to exercise the intended check. |
| Valid guest wrap under one credential, otherwise valid signed manifest containing the binding for a different credential | Opening and signature verification succeed. Guest authorization fails. Also exercise a missing guest entry and a signed package ID mismatch. |
| Valid native unwrap, signed entry for a different root, wrong daily or paper digest, wrong slot or no eligible role | Refuse the identity path even with the right file key. Test a new daily device after restore and successful original paper access separately. |
| Unfamiliar signer approved, declined, input switched, stale result, repeated approval, paused policy, requested rewrap | Only the current approved result releases its complete bytes once. A policy pause preserves eligible reads. Rewrap fails without output. |

For every denied read require no plaintext release, download request or destination. Verification and role failures must leave sender evidence and trust unchanged. Guest reads never mutate trust. Native clients may observe verified sender evidence after a valid role check under their existing rules. Exercise native publication races separately from browser-managed download outcomes. Rerun the existing signed v1 and paper vectors unchanged.

### Open review items

Recheck the reviewed decisions whenever the contract changes. Confirm QR decoder budgets and the application policy for excluding executable inputs across platforms before enabling creation. Repeat the browser trials with the actual download copy and physical devices. Keep managed creation blocked until [#185](https://github.com/ricn/encrypter/issues/185) and public activation pending [#189](https://github.com/ricn/encrypter/issues/189).
