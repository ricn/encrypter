# Signed package framing v1

Signed files use binary age v1 with native `mlkem768x25519` recipients (X-Wing in HPKE Base). Every recipient gets one independent hybrid wrap of the same age file key. Plain age mode encrypts the input bytes directly and requires hybrid recipients for encryption. Classic X25519 identities can open earlier raw age files. Signed mode uses the following inner representation. All lengths in the framing are unsigned 32-bit big-endian integers.

| Bytes in order | Meaning |
| --- | --- |
| `4d 4f 4f 53 45 50 4b 01` | Seven ASCII magic bytes and binary version 1 |
| Zero or more content frames | Length from 1 to 65,536 followed by exactly that many original bytes |
| `00 00 00 00` | End of original content |
| Manifest | Length followed by one device-signed COSE_Sign1, at most 65,536 bytes |
| Membership evidence | Length followed by one root-signed COSE_Sign1, at most 65,536 bytes |
| EOF | Required after the evidence and authenticated final age chunk |

Compute SHA-256 and a checked unsigned 64-bit length over the concatenated content. The signed manifest payload is the fixed-order CBOR array below. Record encoding and signature inputs are specified in the identity profile.

```text
["mooseoft.file.v1", package_id, sender_root_fp, signing_device, membership_head,
 audience, display_basename, byte_length, sha256_hex]
```

The package ID contains 16 random bytes in lowercase hex. The sender fingerprint, SHA-256 of the raw ML-DSA-87 device signing public key, membership-head digest and content digest each encode 32 bytes in lowercase hex. The head binds the exact attached membership evidence. The display basename is 1–255 UTF-8 bytes and has no path separators, control characters, bidirectional overrides/isolates, reserved Windows device names, trailing dots/spaces or Windows-forbidden punctuation. The recipient chooses an explicit export path.

Each audience entry is an array, ordered as follows.

```text
[root_fingerprint, membership_head, reading_recipient_sha256, recovery_recipient_sha256, retained]
```

The audience has 1–32 entries, sorted by full lowercase root fingerprint with no duplicates. An intended recipient has `retained = false`. Only the original sender may have `retained = true`. At least one intended recipient must be present. Each key identifier is the lowercase hexadecimal SHA-256 digest of the complete canonical ASCII recipient address, without whitespace or a terminator. Compute the digests and wraps from the same verified card snapshot and deduplicate identical wraps. These fixed-size fields let the maximum audience fit within the 64 KiB signed-record limit. The reader caps the age header and nonce at 128 KiB. A signed file may carry 1–64 hybrid wraps plus one optional stanza whose tag ends in `-grease`. Classical, passphrase and mixed-recipient envelopes are rejected by the signed workflow.

Validate integrity, framing, both signatures, sender authorization and audience before applying the sender-trust policy. An eligible recipient must have the signed recovery key for that identity and the correct reading key when its recorded head matches the active head. A rewrapped archive keeps the original signed inner bytes unchanged. Its new outer wraps can differ from the signed historical context. An anonymous age stanza by itself establishes no signed role.

Decryption uses private staging through the final authenticated byte. Verified senders can be exported directly. Unpinned roots, uncertain historical device status or a known membership conflict require explicit interactive review. Invalid packages and ineligible audiences cannot be exported by the signed workflow. A failed signed read is final.

## Signed collections

One folder or a selection of several paths uses the same framing, age wraps, and membership evidence. The first field of the signed manifest is `mooseoft.collection.tar.v1`. Its display basename suggests the new export folder. Its length and SHA-256 cover the complete uncompressed tar stream including headers, padding, and both 512-byte zero end blocks. The reader chooses the output type from the verified manifest. A single regular file always uses `mooseoft.file.v1`, including when the original file is itself a tar archive.

The writer emits GNU tar regular files and explicit directories, with parent entries preceding their children. A GNU long-name record can supply the next entry's UTF-8 path, terminated with one NUL. The writer emits zero UID, GID and modification time. The reader creates fresh files and directories with local permissions. Links, special files, sparse entries, PAX records, additional end padding and trailing data are outside this profile.

Paths use relative slash-separated components, each subject to the display basename rules. Each parent must exist with identical spelling. Duplicate names and collisions under canonical Unicode caseless matching are rejected. Limits are 4,096 UTF-8 bytes and 128 components per path, 100,000 entries, and 16 MiB of cumulative path bytes. A single selected folder supplies its children as top-level entries, with an empty tar representing an empty folder. A mixed selection supplies each selected basename as a top-level entry.

After verifying the signed payload and eligible audience, the reader validates and indexes the entire tree. Export requires sender review under the same rules as a single file. It publishes the completed tree to a new directory. Recovery rewraps the original inner framing intact.

A copy for a fresh paper identity receives a new v1 manifest, signature, audience and outer file key. Its content and file or collection type come from the verified original. The application reopens the new ciphertext before committing it and retains the original as separate authorship evidence.

## Retained vectors

The public recovery fixture opens both archives below. Both contain the 21 bytes in `message.txt`, including the LF terminator.

| Archive | What it exercises |
| --- | --- |
| [go-age-v1.age](../../testdata/age/go-age-v1.age) | Raw hybrid ciphertext emitted by the Go age 1.3.2 CLI |
| [signed-v1.moose.age](../../testdata/packages/signed-v1.moose.age) | Signed content from a separate test sender for the public recovery identity, with sender-copy and recipient roles |

The fixture owner can open the signed archive without saved device state. Its sender initially requires review. Both archives are permanent read-compatibility inputs. [Original bytes](../../testdata/age/message.txt) · [Recovery vector and public recipient](../../testdata/identity/recovery-v1.json) · [Identity and COSE encoding](identity-v1.md)

The CLI-produced [collection fixture](../../testdata/packages/collection-v1.moose.age) uses the same public recovery words. It contains `Letter.txt` (the seven bytes `Hello!\n`), `Photos/Summer/photo.bin` (bytes 0 through 255), and the empty `Photos/Summer/Empty/` directory. The desktop recovery test opens it in a fresh profile folder.

The first seven inner bytes identify the package family, and the eighth selects its framing version. The reader rejects unknown versions before processing content frames. The signed manifest selects file or collection semantics. The outer age version is independent. A retained Ed25519 prototype archive exercises rejection of an unsupported signature suite even when the framing version matches.
