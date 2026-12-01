# Signed single-file package v1

Signed files use binary age v1 with native `mlkem768x25519` recipients (X-Wing in HPKE Base). Every recipient gets one independent hybrid wrap of the same age file key. Plain age mode encrypts the input bytes directly and accepts either all hybrid or all classic X25519 recipients. Signed mode uses the following inner representation. All lengths in the framing are unsigned 32-bit big-endian integers.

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

The package ID contains 16 random bytes in lowercase hex. The sender fingerprint, device signing public key, membership-head digest and content digest each encode 32 bytes in lowercase hex. The head binds the exact attached membership evidence. The display basename is 1–255 UTF-8 bytes and has no path separators, control characters, bidirectional overrides/isolates, reserved Windows device names, trailing dots/spaces or Windows-forbidden punctuation. The recipient chooses an explicit export path.

Each audience entry is an array, ordered as follows.

```text
[root_fingerprint, membership_head, reading_recipient_sha256, recovery_recipient_sha256, retained]
```

The audience has 1–32 entries, sorted by full lowercase root fingerprint with no duplicates. An intended recipient has `retained = false`. Only the original sender may have `retained = true`. At least one intended recipient must be present. Each key identifier is the lowercase hexadecimal SHA-256 digest of the complete canonical ASCII recipient address, without whitespace or a terminator. Compute the digests and wraps from the same verified card snapshot and deduplicate identical wraps. These fixed-size fields let the maximum audience fit within the 64 KiB signed-record limit. The reader caps the age header and nonce at 128 KiB. A signed file may carry 1–64 hybrid wraps plus one optional stanza whose tag ends in `-grease`. Classical, passphrase and mixed-recipient envelopes are rejected by the signed workflow.

Validate integrity, framing, both signatures, sender authorization and audience before applying the sender-trust policy. An eligible recipient must have the signed recovery key for that identity and the correct reading key when its recorded head matches the active head. A rewrapped archive keeps the original signed inner bytes unchanged. Its new outer wraps can differ from the signed historical context. An anonymous age stanza by itself establishes no signed role.

Decryption uses private staging through the final authenticated byte. Verified senders can be exported directly. Unpinned roots, uncertain historical device status or a known membership conflict require explicit interactive review. Invalid packages and ineligible audiences cannot be exported by the signed workflow. A failed signed read is final.

## Retained vectors

The public recovery fixture opens both archives below. Their original content is the 21 bytes in `message.txt`, including the LF terminator.

| Archive | What it exercises |
| --- | --- |
| [go-age-v1.age](../../testdata/age/go-age-v1.age) | Raw hybrid ciphertext emitted by the Go age 1.3.2 CLI |
| [signed-v1.moose.age](../../testdata/packages/signed-v1.moose.age) | Signed content from a separate test sender for the public recovery identity, with sender-copy and recipient roles |

The fixture owner can open the signed archive without saved device state. Its sender initially requires review. Both archives are permanent read-compatibility inputs. [Original bytes](../../testdata/age/message.txt) · [Recovery vector and public recipient](../../testdata/identity/recovery-v1.json) · [Identity and COSE encoding](identity-v1.md)
