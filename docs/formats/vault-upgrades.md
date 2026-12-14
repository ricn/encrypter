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

The [retained v1 vault vector](../../testdata/identity/vault-v1.json) was produced independently with Python cryptography's Scrypt and AESGCM. Its synthetic inputs are in the [compatibility test](../../crates/mooseoft-app/tests/vault_compatibility.rs). Salt and nonce together are bytes 0 through 43 in ascending order, for this fixture only. The vector tests `Protected::open`. Its synthetic plaintext lacks the device credentials required by [`Profile::unlock`](../../crates/mooseoft-app/src/profile.rs).

## Proposed next version

1. Ship readers in both clients first. Keep writing v1 until a user explicitly requests an upgrade. Never change the meaning of a published tag or cost ID.
2. Give the next vault its own credential tag and a fixed layout with a one-byte cost ID, salt, nonce, ciphertext and tag. Keep the 192 KiB profile bound and reject malformed fields, duplicate or unknown settings and out-of-range record lengths before deriving a key. Accept only IDs in a compiled table. Each entry fixes the algorithm, parameters, output length and worst-case memory and CPU budget. Benchmark and approve the table on the smallest supported machines before enabling any ID. Never accept arbitrary costs from disk. Limit concurrent derivations and reject unsupported profiles before allocating KDF memory.
3. Bind the new version and cost ID to the ciphertext with a new domain separator, fixed-width ID, salt, nonce and length-prefixed store ID in authenticated data. Generate fresh salt and nonce on every attempt. Authenticate before decoding credentials, then validate them against the signed membership. On failure stop without trying cheaper settings, rewriting the profile or logging secrets. A whole-profile rollback remains outside the [threat model](../threat-model.md#local-protection).

## Upgrade and interruption

Offer the upgrade after a successful unlock. Explain the minimum compatible client version and check that the user has a recovery backup. Let them cancel without writing. Keep the same device, passphrase, signed evidence, policy, replacement and retirement state. Leave native credentials, contact books and paper recovery alone.

The shared application layer should lock the home, reload and verify the profile, and abort if the reviewed state changed. Reopen the old record and verify the proposed replacement by decrypting it and validating the same device before committing. Use [`replace_state`](../../crates/mooseoft-platform/src/state.rs) to sync the private file, rename it atomically in the same directory and sync the parent where supported. Never remove the old profile first. A failed pre-commit attempt leaves v1 usable.

After an interruption or ambiguous sync error, reopen and authenticate the profile under the home lock. Stop if the profile is missing, unrecognized or inconsistent with the reviewed identity and state.

- If the original v1 record remains, retry the upgrade with fresh randomness.
- If the intended upgrade is present, leave the profile unchanged. A successful unlock alone cannot establish that the rename is durable. Where directory sync is supported, call [`sync_parent`](../../crates/mooseoft-platform/src/lib.rs) on the profile path. Report completion only after it succeeds. If it fails, report that durability is unconfirmed and allow another retry without rewriting the profile.

## Tests required before enabling upgrades

- Keep the v1 vector unchanged and add a separate vector for each new cost profile. Test each with `Protected::open` using the expected passphrase and store ID, then check rejection of a wrong passphrase or store ID.
- For CLI and Desktop, retain complete disposable personal and managed profiles created by a v1 vault writer. Include signed membership, matching encrypted device credentials and the managed profile's signed policy. In each client, unlock a fresh copy, upgrade it and reopen it in the other client. Verify that both clients can sign new archives and read archives from before and after the upgrade. Check that membership, policy and retirement decisions stay the same and that cancellation and repeated opening leave the profile byte-for-byte unchanged.
- Reject unknown versions, excessive lengths and unsupported cost IDs with a counted KDF stub proving zero derivations. Change an ID to another supported value, swap generations, corrupt each field or supply an incorrect passphrase. Require authentication failure without replacement. Check old readers refuse the new vault for daily access.
- Inject failures before and after the private write, sync, rename and directory sync. Restart each client from the files left on disk and verify the original identity works and retry converges. Exercise a competing policy or retirement change and ensure no stale state overwrites it.
- Fail the parent directory sync after rename and again on retry. Verify that the upgraded profile unlocks but neither attempt reports completion. Let the next sync succeed and require completion without another profile write.
