# Security

This repository contains a pre-release prototype. There is currently no production-supported version. Use public fixtures or disposable data when testing. The offline signed formats have received an AI-assisted source review and independent fixture verification. External cryptographic sign-off remains open. [Review and remediation](docs/signed-format-review-2026-11-29.md) · [Threat model](docs/threat-model.md) · [Release gates](ARCHITECTURE.md)

## Reporting an issue

Use the repository's private vulnerability reporting option if available. Otherwise ask the maintainer for a private reporting channel before disclosing details. Include the source revision, target OS, observed behavior and a minimal example using fresh test keys. Keep real recovery words, device credentials, personal archives and contact data out of reports.

## Dependency review

The workspace locks the classical X25519 implementation to the age 0.11 series. The initial dependency check with `cargo deny check advisories` reports two unmaintained build-time transitive dependencies in age's localization macros, `basic-toml` and `proc-macro-error2`. They remain open for release review. [basic-toml advisory](https://rustsec.org/advisories/RUSTSEC-2026-0374.html) · [proc-macro-error2 advisory](https://rustsec.org/advisories/RUSTSEC-2026-0173.html)
