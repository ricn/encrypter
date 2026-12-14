# Signed package framing v1

## Signed envelope

The binary prefix is ASCII `MOOSECT`, envelope version byte `01`, suite byte `01`, and one unsigned byte for the number of anonymous recipient slots (1–64). Unknown versions or suites stop processing. Each 1,713-byte slot contains a 1,665-byte encapsulation followed by a 48-byte ciphertext. The writer generates one fresh, uniformly random 32-byte file key per envelope. It uses HPKE Base to wrap that same file key for each distinct authorized daily or paper key.

Suite 1 uses ML-KEM-1024 + P-384 (KEM 0x0051), HKDF-SHA384 (0x0002), AES-256-GCM (0x0002), the ASCII info `Mooseoft signed envelope v1 file key`, empty AAD, and sequence zero. The public key and encapsulation each concatenate 1,568 ML-KEM bytes and a 97-byte uncompressed SEC1 point. The hybrid construction is pinned to the representation implemented by hpke 0.15.2. [HPKE](https://www.rfc-editor.org/rfc/rfc9180.html) · [PQ HPKE draft revision 04](https://www.ietf.org/archive/id/draft-ietf-hpke-pq-04.html)

Immediately after the slots comes a Tink-compatible AES256_GCM_HKDF_4KB stream. Its input key is the 32-byte file key. Its associated data is the binary SHA-256 digest of every preceding byte, from the magic through the last slot. The 40-byte stream header contains its one-byte size, 32 random salt bytes and a random seven-byte nonce prefix. HKDF-SHA256 derives a 32-byte AES key. Each segment uses a 16-byte GCM tag, empty segment AAD and the nonce `prefix || uint32_be(index) || final_flag`. Indices start at zero. The flag is one for the final segment and zero elsewhere. The stream header counts toward the first 4,096-byte segment. Later nonfinal segments occupy 4,096 bytes. The counter must never wrap. An empty stream has one final authenticated segment. Readers authenticate through EOF. [Tink streaming AEAD specification](https://developers.google.com/tink/streaming-aead/aes_gcm_hkdf_streaming)

Readers require the signed envelope and the ML-KEM-1024 file or collection manifest. Rewrapping an authorized archive preserves the original signed evidence.

## Signed payload

The first seven inner bytes identify the package family, and the eighth selects its framing version. The reader rejects unknown versions before processing content frames. The signed manifest selects file or collection semantics. The outer envelope version and suite have independent selectors.

All block lengths below are unsigned 32-bit big-endian integers.

| Bytes in order | Meaning |
| --- | --- |
| `4d 4f 4f 53 45 50 4b 01` | Seven ASCII magic bytes and binary version 1 |
| Zero or more content frames | Length from 1 to 65,536 followed by exactly that many original bytes |
| `00 00 00 00` | End of original content |
| Manifest | Length followed by one device-signed COSE_Sign1, at most 65,536 bytes |
| Membership evidence | Length followed by one root-signed COSE_Sign1, at most 65,536 bytes |
| EOF | Required after the evidence and authenticated final segment |

Compute SHA-256 and a checked unsigned 64-bit length over the concatenated content. The signed manifest payload is the fixed-order CBOR array below. The identity profile specifies the record encoding and signature inputs. [Signed record encoding](identity-v1.md#signed-record-encoding)

```text
["mooseoft.file.mlkem1024.v1", package_id, sender_root_fp, signing_device, membership_head,
 audience, display_basename, byte_length, sha256_hex]
```

The package ID contains 16 random bytes in lowercase hex. The sender fingerprint, SHA-256 of the raw ML-DSA-87 device signing public key, membership-head digest and content digest each encode 32 bytes in lowercase hex. The head binds the exact attached membership evidence. The display basename is 1–255 UTF-8 bytes and has no path separators, control characters, bidirectional overrides/isolates, reserved Windows device names, trailing dots/spaces or Windows-forbidden punctuation. The recipient chooses an explicit export path.

Each audience entry is an array, ordered as follows.

```text
[root_fingerprint, membership_head, reading_recipient_sha256, recovery_recipient_sha256, retained]
```

The audience has 1–32 entries, sorted by full lowercase root fingerprint with no duplicates. Each key identifier is the lowercase hexadecimal SHA-256 digest of the canonical 1,665-byte binary recipient public key. The daily and recovery digests must differ. If the sender appears in the audience, its membership head and both digests must match the attached membership evidence.

For a new signed package, compute the digests and wraps from the same verified card snapshot. Each identity has one signed entry and up to two outer slots. Wrap the file key only once per distinct public key. The 32 entries fit within the 64 KiB signed-record limit. The outer recipient header is at most 109,642 bytes (10 prefix bytes plus 64 slots).

### Intended recipients and sender copies

Every archive must name at least one intended recipient (`retained = false`). A retained copy (`retained = true`) gives the sender access in addition to the intended audience. Reject a retained entry for anyone else or an audience consisting solely of a retained copy.

The writer records one entry per root fingerprint so each identity has a single role and set of keys. It merges repeated selections of the same membership and rejects conflicting heads for the same intended recipient. It adds a retained entry only if the sender requested a copy and is absent from the intended audience.

In both examples, Alice uses a personal profile with sender copies enabled.

| Alice encrypts for | Alice’s signed role | Bob’s signed role |
| --- | --- | --- |
| Herself | Intended (`retained = false`) | No entry |
| Bob | Retained sender (`retained = true`) | Intended (`retained = false`) |

## Signed collections

One folder or a selection of several paths uses the same framing, recipient slots, and membership evidence. The first field of the signed manifest is `mooseoft.collection.tar.mlkem1024.v1`. Its display basename suggests the new export folder. Its length and SHA-256 cover the complete uncompressed tar stream including headers, padding, and both 512-byte zero end blocks. The reader chooses the output type from the verified manifest. A single regular file always uses `mooseoft.file.mlkem1024.v1`, including when the original file is itself a tar archive.

The writer emits GNU tar regular files and explicit directories, with parent entries preceding their children. A GNU long-name record can supply the next entry's UTF-8 path, terminated with one NUL. The writer emits zero UID, GID and modification time. The reader creates fresh files and directories with local permissions. Links, special files, sparse entries, PAX records, additional end padding and trailing data are outside this profile.

Paths use relative slash-separated components, each subject to the display basename rules. Each parent must exist with identical spelling. Duplicate names and collisions under canonical Unicode caseless matching are rejected. Limits are 4,096 UTF-8 bytes and 128 components per path, 100,000 entries, and 16 MiB of cumulative path bytes. A single selected folder supplies its children as top-level entries, with an empty tar representing an empty folder. A mixed selection supplies each selected basename as a top-level entry.

## Verification and export

The [two reader paths](../../crates/mooseoft-app/src/files.rs) follow the same sequence when opening a package for export or recovering an archive with its original signature.

1. **Verify the package and audience structure.** Unwrap the file key, decrypt into private staging and authenticate through EOF. Check framing, content length and digest, both signatures and the signing device’s authorization under the attached membership. Validate the [signed audience](#signed-payload) as a whole, independently of who is reading the archive.
2. **Validate and index collections.** Ordinary opening (`check_file`) indexes the entire tree directly from the staged tar stream. Recovery (`check_archive`) stages the complete inner package and indexes the same tree by reading its content frames. Both paths [reject invalid collections without changing the contact book](../../crates/mooseoft-app/tests/offline.rs). Skip this step for a single file.
3. **Check the reader’s signed role.** Require an intended or retained entry with the reader’s root fingerprint and recovery key digest. If a local profile has the same membership head as the entry, its daily key digest must also match. An anonymous envelope slot alone grants no signed role.
4. **Assess sender trust.** The application can now record sender evidence and check local trust decisions. An unfamiliar sender, uncertain historical device status, retirement or a conflict requires explicit review. If the report has no warnings, export can proceed without a trust prompt.

Every export requires an eligible reader. A failed signed read is final. Review cannot override a failed integrity check or a missing or mismatched reader role.

At save time the application reassesses the reader’s role and sender trust against the same staged package. A changed report requires fresh review. Ordinary collection export publishes the completed tree to a new directory. Recovery rewraps the original inner package intact.

### Reading a rewrapped archive on a replacement device

After Alice shares an archive with Bob, he [restores the same identity from paper](identity-v1.md#single-device-membership). His root fingerprint and recovery key digest stay the same. His new device has a different membership head and daily key.

Bob opens the original with his paper key and, after any required review, saves a copy with a new outer envelope. The replacement device can unwrap the new file key with its daily key. Editing the audience would invalidate Alice’s signature, so recovery preserves every byte of the original inner package.

When Bob opens that copy, his signed entry still names the old membership head. The reader checks his root fingerprint and recovery key digest. Because the heads differ, the reader skips the comparison between the new and historical daily key digests.

### Protecting a copy for a fresh identity

A copy for a fresh paper identity receives a new v1 manifest, signature, audience and outer file key. Its content and file or collection type come from the verified original. The application reopens the new ciphertext before committing it. Keep the original archive as evidence of the original sender’s signature.

## Retained vectors

The public recovery fixture opens the following archives.

| Archive | What it exercises |
| --- | --- |
| [signed-v1.moose](../../testdata/packages/signed-v1.moose) | Current signed envelope containing `message.txt` |
| [collection-v1.moose](../../testdata/packages/collection-v1.moose) | Current signed collection containing `message.txt` |

Both archives use membership v2 and can be opened with the public recovery words. [Original bytes](../../testdata/packages/message.txt) · [Recovery vector](../../testdata/identity/recovery-v1.json) · [Identity and COSE encoding](identity-v1.md)
