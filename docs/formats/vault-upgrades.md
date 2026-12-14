# Passphrase vault compatibility

## What both clients read and write today

The [platform vault](../../crates/mooseoft-platform/src/secrets.rs) stores an externally tagged JSON object in `data.credentials`. The variant tag `Aes256VaultV1` selects all of the following settings. Personal profile version 1 and managed profile version 2 use the same vault. Paper recovery has a separate [derivation](identity-v1.md#recovery-derivation).

| Field | v1 encoding |
| --- | --- |
| Value | JSON byte array, 60 to 8,252 bytes inclusive |
| Bytes 0–31 | Random scrypt salt |
| Bytes 32–43 | Random AES-GCM nonce |
| Remaining bytes | Encrypted device credential JSON, at most 8,192 bytes, followed by a 16-byte authentication tag |
| Key | scrypt on the passphrase's exact UTF-8 bytes with N = 131072, r = 8, p = 1 and 32 output bytes. Creation requires a nonempty passphrase. |
| Associated data | ASCII `Mooseoft device vault AES-256 v1`, one zero byte, then the UTF-8 store ID (`fingerprint/generation`) |

The [retained credential](../../testdata/identity/vault-v1.json) was produced independently with Python cryptography's Scrypt and AESGCM. Its synthetic inputs are in the [compatibility test](../../crates/mooseoft-app/tests/vault_compatibility.rs). Salt and nonce together are bytes 0 through 43 in ascending order, for this fixture only. It contains no working identity. Keep it unchanged and add a separate vector for each future profile.

## Proposed next version

1. Ship readers in both clients first. Keep writing v1 until a user explicitly requests an upgrade. Never change the meaning of a published tag or cost ID.
2. Give the next vault its own credential tag and a fixed layout with a one-byte cost ID, salt, nonce, ciphertext and tag. Keep the 192 KiB profile bound and reject malformed fields, duplicate or unknown settings and out-of-range record lengths before deriving a key. Accept only IDs in a compiled table. Each entry fixes the algorithm, parameters, output length and worst-case memory and CPU budget. Benchmark and approve the table on the smallest supported machines before enabling any ID. Never accept arbitrary costs from disk. Limit concurrent derivations and reject unsupported profiles before allocating KDF memory.
3. Bind the new version and cost ID to the ciphertext with a new domain separator, fixed-width ID, salt, nonce and length-prefixed store ID in authenticated data. Generate fresh salt and nonce on every attempt. Authenticate before decoding credentials, then validate them against the signed membership. On failure stop without trying cheaper settings, rewriting the profile or logging secrets. A whole-profile rollback remains outside the [threat model](../threat-model.md#local-protection).

## Upgrade and interruption

Offer the upgrade after a successful unlock. Explain the minimum compatible client version and check that the user has a recovery backup. Let them cancel without writing. Keep the same device, passphrase, signed evidence, policy, replacement and retirement state. Leave native credentials, contact books and paper recovery alone.

The shared application layer should lock the home, reload and verify the profile, and abort if the reviewed state changed. Reopen the old record and verify the proposed replacement by decrypting it and validating the same device before committing. Use the platform's private, same-directory atomic profile replacement and sync the file and parent where supported. Never remove the old profile first. A failed pre-commit attempt leaves v1 usable. After interruption or an ambiguous sync error, reopen under the lock and authenticate the record on disk. Retry with fresh randomness if it is still v1. If it is already upgraded, report completion without a second write. Stop on missing, inconsistent or unrecognized state.

## Tests required before enabling upgrades

- Open retained v1 and new vectors in CLI and Desktop. Upgrade disposable personal and managed profiles in each client, then sign and open old and new archives in the other. Check the same membership, policy and retirement decisions. Check cancellation and repeated opening leave the profile byte-for-byte unchanged.
- Reject unknown versions, excessive lengths and unsupported cost IDs with a counted KDF stub proving zero derivations. Change an ID to another supported value, swap generations, corrupt each field or supply an incorrect passphrase. Require authentication failure without replacement. Check old readers refuse the new vault for daily access.
- Inject failures before and after the private write, sync, rename and directory sync. Restart each client from the files left on disk and verify the original identity works and retry converges. Exercise a competing policy or retirement change and ensure no stale state overwrites it.
