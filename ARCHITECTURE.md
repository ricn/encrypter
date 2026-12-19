# Architecture

Mooseoft Encrypter has two front ends for the same offline file workflows. A CLI-created identity, contact card, policy or archive can be used by Desktop on the same supported installation. Moving an archive between machines requires transferring the file. Moving a profile that refers to a native credential also requires access to that credential on its original system. [User guides](docs/README.md#use-mooseoft) · [Security properties](SECURITY.md)

## Components

| Component | Responsibility |
| --- | --- |
| [CLI](apps/cli/src/main.rs) | Parses commands, selects the profile and passes files or byte streams to the application crate. Secrets and interactive approvals use the controlling terminal so stdout can carry file bytes. |
| [Desktop](apps/desktop/src/main.rs) | GPUI application for identity setup, contact verification, policy installation, file selection, review and export. Background jobs perform file and key operations. The review screen retains the checked export until the user saves or cancels. |
| [mooseoft-app](crates/mooseoft-app/src/lib.rs) | Owns profile state, contact pins, policy enforcement, audience selection, recovery and the decision to release verified bytes. Both front ends call this layer. |
| [mooseoft-identity](crates/mooseoft-identity/src/lib.rs) | Derives paper keys, enrolls devices, checks membership and signed records, implements recipient key wrapping and verifies signed company policy. |
| [mooseoft-file](crates/mooseoft-file/src/lib.rs) | Frames and verifies signed files and collections, encrypts and decrypts envelopes and validates archive entries. |
| [mooseoft-platform](crates/mooseoft-platform/src/lib.rs) | Locates and locks the profile directory, accesses platform credential stores, seals portable vaults, creates temporary files and publishes completed files or directories under new names. |

The workspace also carries two compatibility patches. One guards secret prompts on the controlling terminal, and one lets GPUI Kit use the same GPUI as the desktop app. The root manifest records when each patch can be removed. [Terminal patch](compat/rpassword/README.md) · [GPUI shim](compat/gpui-pre/src/lib.rs) · [Workspace manifest](Cargo.toml)

## Identity and local state

One identity root authorizes one device membership per generation. A fresh enrollment generates device credentials and a daily reading key. The paper words independently derive the root signer and the permanent reading key for signed archives. The root fingerprint survives a device replacement. The device code changes with the signed membership. Contacts exchange public cards and compare the current device code independently. [Membership and recovery formats](docs/formats/identity-v1.md) · [Contact state](crates/mooseoft-app/src/contacts.rs)

Both clients select the same state directory through `--home`, `MOOSEOFT_HOME` or the platform default. macOS and Linux default to `~/.mooseoft/encrypter`. Windows uses the application’s local data directory. Each fingerprint names a versioned JSON profile and a separate contact book. The profile stores signed membership, device credential storage information, any installed policy and the retirement status of the local identity or its current device. The book stores local aliases, received membership evidence, selected devices, confirmation times, conflicts and retirements. The platform layer verifies the path one directory at a time, rejects unsafe owners and write permissions, and opens trust files relative to a verified directory. Cooperating clients serialize mutations with `state.lock` and replace state files atomically. Self-retirement reaches the profile before the contact book. Loading an older profile carries forward a self-retirement still present in its book. [State directory handles](crates/mooseoft-platform/src/state.rs) · [Profile persistence](crates/mooseoft-app/src/profile.rs)

The credential backend is Keychain on macOS, Secret Service on Linux and user-scoped DPAPI on Windows. The identity fingerprint and generation identify the device record. Before writing a Keychain or Secret Service entry, the application records the new signed membership and the home directory’s filesystem identity in a durable enrollment intent. Under the home lock it compares that generation with the published profile and removes an unpublished credential. A later open retries interrupted cleanup. [Enrollment reconciliation](crates/mooseoft-app/src/profile/enrollment.rs)

An explicitly chosen passphrase vault carries the encrypted device credentials in the profile. Paper words are supplied during enrollment or recovery and are not fields of the stored profile. [Credential backends](crates/mooseoft-platform/src/secrets.rs)

## Creating a signed archive

1. The application resolves the sender, named contacts, optional retained sender copy and required company recovery contact. With no named recipients, the sender is an intended recipient. It checks each external contact’s membership, retirement status, signed card validity and local confirmation.
2. Desktop opens a single regular file at selection and gives the worker a handle to that same file. The file crate reads a file stream or writes a collection of regular files and directories as an uncompressed tar stream. It hashes and counts the bytes, then appends the device-signed manifest and the root-signed membership evidence. The manifest identifies each intended or retained recipient and commits to its membership and key digests.
3. The writer wraps one random 256-bit file key for each distinct daily and paper key, up to 64 slots for at most 32 identities. A segmented authenticated stream encrypts the inner package and binds the recipient header. The outer envelope starts with `MOOSECT`. The inner signed package starts with `MOOSEPK`.
4. The application stages the complete ciphertext privately. Under the home lock it rereads policy and contact state and compares the recipient memberships with those used for encryption. It then copies the staged ciphertext into a file for exclusive publication, or commits the first byte to stdout and releases the lock before copying the rest.

[Audience and publication](crates/mooseoft-app/src/files.rs) · [Package and envelope specification](docs/formats/package-v1.md) · [Collection input](crates/mooseoft-file/src/selection.rs)

## Opening and export

The reader selects the envelope from its wire header, unwraps the file key with a daily or paper key, and authenticates through the final segment. During private staging the file crate verifies framing, length, digest, both signatures, sender membership and the structure of the signed audience. [Envelope reader](crates/mooseoft-file/src/envelope.rs) · [Package verifier](crates/mooseoft-file/src/package.rs)

When opening or rewrapping a collection, the file crate next validates and indexes the entire tree. The index restricts member types, relative paths, nesting, entry count and cumulative path bytes and rejects ambiguous names. For both files and collections, the application checks the individual reader’s signed role before recording sender evidence or assessing sender trust. [Collection parser](crates/mooseoft-file/src/collection.rs) · [Verification and export](docs/formats/package-v1.md#verification-and-export)

A checked export owns both the staged bytes and the sender report. The CLI or Desktop presents any required trust review. At save time the application reassesses the report, holding the home lock when a local profile is available. If the result changed, the caller must review it again. Invalid cryptographic evidence or a missing recipient role blocks export. A permitted export writes the checked bytes to a new file, extracts a collection into a new directory, or streams a single file to stdout. Stdout can contain a partial result if the downstream writer fails after publication starts. [Review and save](crates/mooseoft-app/src/files.rs)

File operations budget against space available to the current user on the temporary and destination volumes. The preflight counts simultaneous copies on a shared volume. Writers check the open file’s volume during streaming and retain 1% of capacity up to 64 MiB for filesystem overhead. Both clients can also cap unverified staging bytes for each operation. File export counts content bytes. Original-signature archive recovery counts framing and signatures as well. Directory and file publication stage the completed output before an exclusive rename. Unix uses directory handles and a protected staging parent on the same filesystem. Windows creates owner-restricted staging objects and publishes by handle on a volume with persistent ACLs. [Unix publication](crates/mooseoft-platform/src/directory/unix.rs) · [Windows publication](crates/mooseoft-platform/src/directory/windows.rs)

## Company policy and recovery

The authority signs a portable public policy containing its public key, a positive revision, the recovery identity fingerprint, the digest of its permanent signed-archive reading key and a display name. Installation verifies the independently supplied authority fingerprint, resolves the recovery identity, verifies its paper key and persists the signed policy inside the work profile. A repeated identical policy is accepted. A changed policy requires the same issuer and a higher revision. An enrolled writer includes the resolved company recipient even if the caller omits it. [Policy record](crates/mooseoft-identity/src/policy.rs) · [Installation](crates/mooseoft-app/src/profile.rs)

The custodian can recover contents using the company device or company paper. Ordinary plaintext export checks the original signature and reader role. Archive recovery for a restored device rewraps the verified inner package and preserves its signature. An enrolled profile can include the company in that rewrap only when the original audience authorizes the company role. Protecting a reviewed file for a fresh identity instead creates a new signed archive. It checks the source and destination policies, including independent confirmation when replacing a locally retired policy authority. [Recovery paths](crates/mooseoft-app/src/files.rs) · [Operator procedures](docs/guides/company-recovery.md)

## Compatibility and upgrade gates

Both clients read and write the signed hybrid envelope. All device records use membership v2. Enrollment creates a new profile and never replaces an existing one. Paper-only export can proceed with explicit review when the local credential store is unsupported. Protected copies still require valid local state. Unknown versions, suites and record types stop processing. Local profiles carry a format discriminator. Personal profiles use version 1 and enrolled profiles use version 2, which requires an embedded policy. The paper format version selects the derivation. [Identity formats](docs/formats/identity-v1.md) · [Package formats](docs/formats/package-v1.md) · [Local format dispatch](crates/mooseoft-app/src/local_format.rs)

## Verification

The workspace contains unit, integration and GPUI workflow tests. The interop tests use Python cryptography and Tink to read and write data across implementation boundaries. The CI definition selects Ubuntu, macOS and Windows. The [19 December 2026 review](docs/audits/2026-12-19-model-96f34ef.md#verification) records the Linux CLI and shared-crate results and explains why Desktop could only be reviewed in source. The [15 December](docs/audits/2026-12-15-model-a7d9a11.md#verification) and [11 December](docs/audits/2026-12-11-6.3-astra-ultra-80bf463.md#verification) reports cover earlier revisions on macOS. [CI workflow](.github/workflows/rust.yml) · [Verification commands](CONTRIBUTING.md#verify-the-workspace)
