# Security

This repository contains a pre-release prototype. There is currently no production-supported version. Use public fixtures or disposable data when testing. The November source review evaluated the earlier classical prototype. The current hybrid v1 has interoperability and recovery tests. External cryptographic sign-off remains open. [Review and remediation](docs/signed-format-review-2026-11-29.md) · [Threat model](docs/threat-model.md) · [Release gates](ARCHITECTURE.md)

## Reporting an issue

Use the repository's private vulnerability reporting option if available. Otherwise ask the maintainer for a private reporting channel before disclosing details. Include the source revision, target OS, observed behavior and a minimal example using fresh test keys. Keep real recovery words, device credentials, personal archives and contact data out of reports.

## Dependency review

The workspace uses age 0.11 for file framing and streaming, and hpke 0.15 for the X-Wing recipient adapter. Its cryptographic dependencies include RustCrypto x-wing and ml-kem. The release review must cover these dependencies and the adapter. On 1 December 2026, `cargo deny check advisories` reported two unmaintained build dependencies in age’s localization macros and an advisory for curve25519-dalek 4.1.3, which age and Ed25519 still pull in. On that version the arithmetic issue requires a nightly compiler and the AVX-512 backend. The workspace pins stable Rust 1.100.0. The hybrid HPKE path uses curve25519-dalek 5.1.0, which includes the fix. Review the dependency chain and the toolchain used for each packaged release. [basic-toml](https://rustsec.org/advisories/RUSTSEC-2026-0374.html) · [proc-macro-error2](https://rustsec.org/advisories/RUSTSEC-2026-0173.html) · [curve25519-dalek AVX-512 advisory](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)
