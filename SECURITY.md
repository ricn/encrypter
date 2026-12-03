# Security

This repository contains a pre-release prototype. There is currently no production-supported version. Use public fixtures or disposable data when testing. The November source review evaluated the earlier classical prototype. Signed v1 has hybrid ML-KEM-1024 + P-384 recipient encryption and AES-256-GCM, ML-DSA-87 authentication, and interoperability and recovery tests. External cryptographic sign-off remains open. [Review and remediation](docs/signed-format-review-2026-11-29.md) · [Threat model](docs/threat-model.md) · [Release gates](ARCHITECTURE.md)

## Post-quantum scope

The December 2026 advisory accelerated the move away from elliptic-curve-only authentication. Every v1 contact and file requires a chain of ML-DSA-87 signatures to the new root. New signed files use a 256-bit file key, ML-KEM-1024 + P-384 HPKE wraps, and AES-256-GCM streaming. The separate plain age format uses X-Wing recipients, a 128-bit file key and ChaCha20-Poly1305. These choices target interoperable offline file protection. The product makes no claim of CNSA 2.0 compliance or FIPS module validation. The hybrid HPKE encoding is pinned to a draft revision. Independent review of the envelope and its implementation remains a release gate. Device compromise or disclosure of the 24 words can still expose archived files. [NSA announcement](https://www.nsa.gov/Press-Room/Press-Releases-Statements/Press-Release-View/Article/4662430/nsa-advises-immediate-transition-to-post-quantum-cryptography-to-protect-nation/) · [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) · [age specification](https://c2sp.org/age)

## Lost devices and exposed words

A peer can immediately retire a reported device. A restored owner can also distribute a root-signed retirement through an ordinary replacement card. Named sharing requires an independently confirmed device code every 30 days. Offline delivery, local clock rollback and rollback of trust storage limit these controls. Compromised paper requires a new root, independent contact verification and new personal copies of archives. Originals and ciphertext already held by others retain their original exposure. [Recovery procedures](README.md#lost-device-or-exposed-paper-backup)

## Reporting an issue

Use the repository's private vulnerability reporting option if available. Otherwise ask the maintainer for a private reporting channel before disclosing details. Include the source revision, target OS, observed behavior and a minimal example using fresh test keys. Keep real recovery words, device credentials, personal archives and contact data out of reports.

## Dependency review

The workspace uses age 0.11 for plain age compatibility and hpke 0.15.2 for X-Wing and ML-KEM-1024 + P-384 encapsulation. Its cryptographic dependencies include RustCrypto x-wing and ml-kem. AWS-LC through aws-lc-rs 1.19 provides payload AES-256-GCM, pure ML-DSA-87 and seed-based key generation. Review the pinned providers, C toolchain, format integration and platform binaries before release. On 2 December 2026 the full workspace advisory scan flagged unmaintained dependencies in the desktop and age dependency trees, and curve25519-dalek 4.1.3 in the classical X25519 dependency tree. On that version the arithmetic issue requires a nightly compiler and the AVX-512 backend. The workspace pins stable Rust 1.100.0. The hybrid HPKE path uses curve25519-dalek 5.1.0, which includes the fix. Review the dependency chain and the toolchain used for each packaged release. [basic-toml](https://rustsec.org/advisories/RUSTSEC-2026-0374.html) · [proc-macro-error2](https://rustsec.org/advisories/RUSTSEC-2026-0173.html) · [curve25519-dalek AVX-512 advisory](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)
