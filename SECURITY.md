# Security

Mooseoft Encrypter is a pre-release offline file encryption application. The CLI and Desktop use the same Rust implementation for signed archives, contact verification and company recovery. An archive, an authorized key and a working client are sufficient to recover the contents on a disconnected computer. There is no hosted key service or password reset. The current evidence supports evaluation with disposable data. [Security review and verification results](docs/security-review-2026-12-03.md)

## Reporting a vulnerability

Open the repository’s Security Advisories page and select **Report a vulnerability** when the button is available. The form sends the report privately to the maintainers. [Security Advisories](https://github.com/ricn/encrypter/security/advisories)

If the form is unavailable, use the prefilled issue to ask the maintainer for a private contact. The issue may become public. Submit only the prefilled text and wait for a private channel before sending details. [Request a private contact](https://github.com/ricn/encrypter/issues/new?title=Security+contact+request&body=How+can+I+reach+the+maintainer+privately%3F)

Include the operating system, the CLI or desktop build, what you expected Mooseoft to protect, and what you observed. Describe the affected workflow using disposable identities and synthetic files. Keep real recovery words, passphrases, profiles and customer archives out of the report.

## What a signed archive protects

Each new signed archive gets a fresh 256-bit file key. Mooseoft wraps it for the authorized daily and paper recovery keys using hybrid ML-KEM-1024 + P-384 HPKE, then encrypts the payload with segmented AES-256-GCM. The payload authentication binds the recipient header. The hybrid encoding is pinned to revision 04 of the IETF PQ HPKE draft. [Archive specification](docs/formats/package-v1.md) · [HPKE draft](https://www.ietf.org/archive/id/draft-ietf-hpke-pq-04.html) · [Tink streaming construction](https://developers.google.com/tink/streaming-aead/aes_gcm_hkdf_streaming)

The identity root signs the device membership. The device signs the file or collection manifest with ML-DSA-87. The signatures bind the original bytes by length and SHA-256 digest, the display name, the sender’s membership and the intended audience. Sender identity, audience identities, names and contents are inside the encryption. An observer can see the format, slot count, ciphertext size and any outer filename or delivery metadata. A recipient can copy or redistribute the plaintext. [Identity specification](docs/formats/identity-v1.md) · [Signed payload](docs/formats/package-v1.md#signed-payload)

Opening a signed archive verifies authenticated end of input, the manifest, the membership and the reader’s signed role before export. A damaged signature or missing role blocks export. A valid signature from an unknown, retired or conflicting sender, or uncertain device status, requires an explicit review. [Verification and export](ARCHITECTURE.md#opening-and-export)

## Whom to trust

A fingerprint identifies a root public key. The current device code identifies the exact root-signed membership and its keys. For named sharing, obtain the full device code from the owner over an independent channel. The contact card must be in date and the local device confirmation less than 30 days old. A signed card refresh alone cannot extend that confirmation. A reported loss or a root-signed replacement notice can retire a device locally. Each disconnected peer must receive the notice or reach its own expiry. These decisions depend on the local clock and intact trust records. A signature provides no trusted signing time. [Contact and incident procedures](README.md#lost-device-or-exposed-paper-backup)

## Personal and company recovery

The 24 English recovery words reproduce the identity’s root signing key and its permanent paper reading keys. Possession allows someone to authorize a new device and read retained ciphertext addressed to those paper keys. Device credentials can open archives addressed to that device. Retiring a device or changing a company policy cannot recall distributed ciphertext. Losing every authorized key or losing the only copy of the ciphertext can make recovery impossible. Keep the recovery kit separate from an independent ciphertext backup. [Paper recovery](README.md#recover-from-paper)

A company policy names a recovery identity and pins its paper key digest. The administrator signs the policy offline. Enrollment checks an independently supplied authority fingerprint and the recovery contact. Each enrolled profile includes the company’s daily and paper keys in new signed files and folders, including self-only archives and archives with the optional sender copy disabled. A separate policy signer gets archive access only if included as a recipient. Either company reading credential can open its addressed archives, so custody of the recovery identity matters as much as custody of employee keys. [Company recovery procedures](README.md#company-controlled-offline-recovery)

An enrolled profile accepts an identical policy or a higher revision from its pinned authority. A missing, stale, retired or conflicting external recovery contact blocks new signed writes. Offline machines learn about new policies on installation. Enrollment belongs to the local profile. A clean restore from words requires company enrollment before the next work archive. Personal profiles and other software operate outside the policy. There is no central enforcement, revocation feed or recovery access log. [Policy implementation](crates/mooseoft-app/src/profile.rs)

## Local data and its limits

Device credentials use macOS Keychain, Linux Secret Service or user-scoped Windows DPAPI. The optional portable vault uses scrypt (N = 131072, r = 8, p = 1) and AES-256-GCM bound to the identity and generation. It accepts a nonempty passphrase. Anyone with a copy of the vault can try guesses offline. Use a high-entropy passphrase when choosing this storage mode. Keychain and Secret Service enrollment records a pending operation locally before creating the credential. Reopening the home retries cleanup after an interruption. [Credential storage](crates/mooseoft-platform/src/secrets.rs)

Both clients check ownership and write permissions along the profile path and open trust files relative to a verified directory. Choose an owner-controlled home and retain a consistent backup. Restoring a retired profile without its contact book preserves the restriction on new signing and still permits recovery of old archives. Rolling back the whole home to a time before retirement can restore an earlier trust decision. Software running as the user, an administrator or someone with access to an unlocked session can capture plaintext or keys. [Profile directory checks](crates/mooseoft-platform/src/state.rs) · [Retirement handling](crates/mooseoft-app/src/contacts.rs)

Desktop holds the selected single file open through signing. Renaming or replacing its directory entry leaves that selection attached to the original file. Concurrent writes to the same open file can still affect the bytes read. Desktop blocks Copy and Cut from vault passphrase fields and accepts Paste from a password manager. [Desktop file selection](apps/desktop/src/desktop.rs) · [Secret input](apps/desktop/src/ui.rs)

Opening a file uses private temporary storage before releasing plaintext. Staging and output writes check available disk space and leave 1% of volume capacity free, up to 64 MiB. The CLI accepts an additional byte cap for unverified staging. Signed encryption also needs temporary space for the complete ciphertext. Exported plaintext, backups, swap, crash dumps, clipboard history and terminal scrollback can outlive an operation. Closing or deleting a file gives no guarantee of forensic erasure. [File processing](ARCHITECTURE.md#opening-and-export)
