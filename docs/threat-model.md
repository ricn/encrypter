# Offline implementation threat model

The asset is an original file shared with named people or kept for the owner. The account reading key enables daily access. The 24 words recreate a permanent recovery recipient and the root authority. Loss of the words and every device can make the data unrecoverable. Disclosure of the words compromises identity control and historical confidentiality. A sender copy gives the original sender an additional decryption path.

The CLI uses an independently verified root pin, signed device membership and a device signature over the content and audience. A self-consistent contact can belong to an impostor. A cached card is only as current as the updates the sender received. Signed evidence establishes no trusted signing time. A recipient can retain, redistribute or re-encrypt plaintext. A recovered membership generation must be reconciled explicitly with contacts that already have a pin.

## Quantum threat

Signed v1 protects stored files against collection for later decryption using age’s hybrid ML-KEM-768 + X25519 recipient. The same rule applies to reading, recovery, retained-sender and replacement-device copies. An ordinary device uses a separate hybrid key to open its sealed reading identity. Long-term quantum confidentiality depends on ML-KEM-768 and the symmetric primitives. Access to an authorized private key still exposes files addressed to it. Ed25519 signatures authenticate files and contact memberships under classical assumptions. A future ability to forge them would allow impersonation and substitution of recipient keys on future sends. The explicit classic raw mode provides classical confidentiality. [age hybrid format](https://c2sp.org/age#the-mlkem768-x25519-ie-x-wing-hybrid-post-quantum-recipient-type)

## Local protection

On macOS, device credentials use a generic password item in the user's Keychain. On Linux, the user session's Secret Service stores the credentials. Both use the service name `com.mooseoft.encrypter.device.v1` and a fingerprint/generation account identifier. On Windows, user-scoped DPAPI seals the credentials with the fingerprint/generation as optional entropy. The explicit headless fallback is a separate age scrypt vault with write cost and maximum accepted log work factor 17. The account reading secret is independently age-encrypted to the device's wrapping key. The daily record contains device credentials and the sealed reading key. Paper words and paper-derived private keys exist only during setup or recovery.

The home directory contains private relationship data and trust decisions. Keep it in an owner-controlled directory. Application-created Unix directories use mode 0700 and private data files use 0600. Local software running as the user may access unlocked credentials, change trust pins, roll back a complete state directory, capture terminal scrollback or copy decrypted data. The implementation makes no hardware-backed or forensic erasure claim. Inspect the OS crash-report, swap, backup and terminal-recording settings when evaluating a deployment.

## Files and failures

For a single file the application reads one source handle, signs the bytes consumed and authenticates the final age chunk. A collection signs the entire uncompressed tar stream. The selection records relative names and lengths, then opens each member without following links inside the tree. Live folders can change during protection. The result represents the bytes read from the selected files. Decryption spools into a private temporary file before export. The regular file publisher stages on the destination filesystem and uses a no-clobber commit. It syncs file data before publication and syncs the containing directory on Unix. Normal errors clean up temporary output. A kill or power failure during final publication can leave a private temporary file, and a post-publication sync error can leave the destination present. Secure deletion, guaranteed power-loss durability on every filesystem and startup cleanup for abandoned destination staging remain release work.

Collection export checks portable names, entry types, destination collisions, and the staging budget. After sender review it builds the tree in a temporary directory on the destination filesystem and publishes it with an exclusive rename. A crash during export can leave that temporary directory.

State mutations take an exclusive home lock and publish complete files. A failed enrollment can leave an unreferenced credential in the native store. Identity restoration and file recovery are individually retryable. When enrollment succeeds and a selected archive fails, the restored profile remains available for a new attempt.

## Current evidence

The test suite covers independent derivation and raw-age vectors, clean-home recovery, digest/signature/framing mutations, untrusted senders, audience checks, branch reconciliation, destination aliases and competing publishers. The implementation supports one root-authorized device per generation. Production approval also needs independent format review, native-store and fault testing on packaged platforms, fuzzing and external usability testing. [Architecture and release gates](../ARCHITECTURE.md)
