# Signed package framing v1

## Signed envelope

The binary prefix is ASCII `MOOSECT`, envelope version byte `01`, suite byte `01`, and one unsigned byte for the number of anonymous recipient slots (1–64). Unknown versions or suites stop processing. Each 1,713-byte slot contains a 1,665-byte encapsulation followed by a 48-byte ciphertext. HPKE Base wraps one fresh, uniformly random 32-byte file key for each authorized daily or paper recipient. Suite 1 uses ML-KEM-1024 + P-384 (KEM 0x0051), HKDF-SHA384 (0x0002), AES-256-GCM (0x0002), the ASCII info `Mooseoft signed envelope v1 file key`, empty AAD, and sequence zero. The public key and encapsulation each concatenate 1,568 ML-KEM bytes and a 97-byte uncompressed SEC1 point. The hybrid construction is pinned to the representation implemented by hpke 0.15.2. [HPKE](https://www.rfc-editor.org/rfc/rfc9180.html) · [PQ HPKE draft revision 04](https://www.ietf.org/archive/id/draft-ietf-hpke-pq-04.html)

Immediately after the slots comes a Tink-compatible AES256_GCM_HKDF_4KB stream. Its input key is the 32-byte file key. Its associated data is the binary SHA-256 digest of every preceding byte, from the magic through the last slot. The 40-byte stream header contains its one-byte size, 32 random salt bytes and a random seven-byte nonce prefix. HKDF-SHA256 derives a 32-byte AES key. Each segment uses a 16-byte GCM tag, empty segment AAD and the nonce `prefix || uint32_be(index) || final_flag`. Indices start at zero. The flag is one for the final segment and zero elsewhere. The stream header counts toward the first 4,096-byte segment. Later nonfinal segments occupy 4,096 bytes. The counter must never wrap. An empty stream has one final authenticated segment. Readers authenticate through EOF. [Tink streaming AEAD specification](https://developers.google.com/tink/streaming-aead/aes_gcm_hkdf_streaming)

Plain age uses its standard wire format in the explicit raw workflow. The signed reader also recognizes the pre-production age-wrapped v1 file and collection formats. Only historical membership and manifest types are valid inside age. The report records the outer suite detected on input. Export from the age envelope requires explicit review, including for a trusted sender. Rewrapping an authorized historical archive produces the current envelope and preserves the original signed evidence.

## Signed payload

All block lengths below are unsigned 32-bit big-endian integers.

| Bytes in order | Meaning |
| --- | --- |
| `4d 4f 4f 53 45 50 4b 01` | Seven ASCII magic bytes and binary version 1 |
| Zero or more content frames | Length from 1 to 65,536 followed by exactly that many original bytes |
| `00 00 00 00` | End of original content |
| Manifest | Length followed by one device-signed COSE_Sign1, at most 65,536 bytes |
| Membership evidence | Length followed by one root-signed COSE_Sign1, at most 65,536 bytes |
| EOF | Required after the evidence and authenticated final segment |

Compute SHA-256 and a checked unsigned 64-bit length over the concatenated content. The signed manifest payload is the fixed-order CBOR array below. Record encoding and signature inputs are specified in the identity profile.

```text
["mooseoft.file.mlkem1024.v1", package_id, sender_root_fp, signing_device, membership_head,
 audience, display_basename, byte_length, sha256_hex]
```

The package ID contains 16 random bytes in lowercase hex. The sender fingerprint, SHA-256 of the raw ML-DSA-87 device signing public key, membership-head digest and content digest each encode 32 bytes in lowercase hex. The head binds the exact attached membership evidence. The display basename is 1–255 UTF-8 bytes and has no path separators, control characters, bidirectional overrides/isolates, reserved Windows device names, trailing dots/spaces or Windows-forbidden punctuation. The recipient chooses an explicit export path.

Each audience entry is an array, ordered as follows.

```text
[root_fingerprint, membership_head, reading_recipient_sha256, recovery_recipient_sha256, retained]
```

The audience has 1–32 entries, sorted by full lowercase root fingerprint with no duplicates. An intended recipient has `retained = false`. Only the original sender may have `retained = true`. At least one intended recipient must be present. Each key identifier is the lowercase hexadecimal SHA-256 digest of the canonical 1,665-byte binary recipient public key. Compute the digests and wraps from the same verified card snapshot and deduplicate identical wraps. These fixed-size fields let the maximum audience fit within the 64 KiB signed-record limit. The recipient count bounds the complete signed recipient header to 109,642 bytes.

Validate integrity, framing, both signatures, sender authorization and audience before applying the sender-trust policy. An eligible recipient must have the signed recovery key for that identity and the correct reading key when its recorded head matches the active head. A rewrapped archive keeps the original signed inner bytes unchanged. Its new outer wraps can differ from the signed historical context. An anonymous recipient slot by itself establishes no signed role.

Decryption uses private staging through the final authenticated byte. Verified senders can be exported directly. Unpinned roots, uncertain historical device status or a known membership conflict require explicit interactive review. Invalid packages and ineligible audiences cannot be exported by the signed workflow. A failed signed read is final.

## Signed collections

One folder or a selection of several paths uses the same framing, recipient slots, and membership evidence. The first field of the signed manifest is `mooseoft.collection.tar.mlkem1024.v1`. Its display basename suggests the new export folder. Its length and SHA-256 cover the complete uncompressed tar stream including headers, padding, and both 512-byte zero end blocks. The reader chooses the output type from the verified manifest. A single regular file always uses `mooseoft.file.mlkem1024.v1`, including when the original file is itself a tar archive.

The writer emits GNU tar regular files and explicit directories, with parent entries preceding their children. A GNU long-name record can supply the next entry's UTF-8 path, terminated with one NUL. The writer emits zero UID, GID and modification time. The reader creates fresh files and directories with local permissions. Links, special files, sparse entries, PAX records, additional end padding and trailing data are outside this profile.

Paths use relative slash-separated components, each subject to the display basename rules. Each parent must exist with identical spelling. Duplicate names and collisions under canonical Unicode caseless matching are rejected. Limits are 4,096 UTF-8 bytes and 128 components per path, 100,000 entries, and 16 MiB of cumulative path bytes. A single selected folder supplies its children as top-level entries, with an empty tar representing an empty folder. A mixed selection supplies each selected basename as a top-level entry.

After verifying the signed payload and eligible audience, the reader validates and indexes the entire tree. Export requires sender review under the same rules as a single file. It publishes the completed tree to a new directory. Recovery rewraps the original inner framing intact.

A copy for a fresh paper identity receives a new v1 manifest, signature, audience and outer file key. Its content and file or collection type come from the verified original. The application reopens the new ciphertext before committing it and retains the original as separate authorship evidence.

## Retained vectors

The public recovery fixture opens the following archives.

| Archive | What it exercises |
| --- | --- |
| [signed-v1.moose](../../testdata/packages/signed-v1.moose) | Current signed envelope containing `message.txt` |
| [collection-v1.moose](../../testdata/packages/collection-v1.moose) | Current signed collection containing `message.txt` |
| [go-age-v1.age](../../testdata/age/go-age-v1.age) | Raw hybrid ciphertext emitted by the Go age 1.3.2 CLI |
| [signed-v1.moose.age](../../testdata/packages/signed-v1.moose.age) | Signed content from a separate test sender for the public recovery identity, with sender-copy and recipient roles |
| [trusted-sender-v1.moose.age](../../testdata/packages/trusted-sender-v1.moose.age) | Earlier writer’s self-addressed archive for the public legacy profile. Its verified sender still requires review of the age encryption. |

The earlier signed age archive exercises an unfamiliar sender. These fixtures are permanent read-compatibility inputs. [Original bytes](../../testdata/age/message.txt) · [Recovery vector and public recipient](../../testdata/identity/recovery-v1.json) · [Identity and COSE encoding](identity-v1.md)

The CLI-produced [collection fixture](../../testdata/packages/collection-v1.moose.age) uses the same public recovery words. It contains `Letter.txt` (the seven bytes `Hello!\n`), `Photos/Summer/photo.bin` (bytes 0 through 255), and the empty `Photos/Summer/Empty/` directory. The desktop recovery test opens it in a fresh profile folder.

The first seven inner bytes identify the package family, and the eighth selects its framing version. The reader rejects unknown versions before processing content frames. The signed manifest selects file or collection semantics. The outer envelope version and suite have independent selectors. A retained Ed25519 prototype archive exercises rejection of an unsupported signature suite even when the framing version matches.
