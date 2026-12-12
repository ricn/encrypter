# Mooseoft Encrypter

[![Rust CI](https://github.com/ricn/encrypter/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/ricn/encrypter/actions/workflows/rust.yml)
[![Security checks](https://github.com/ricn/encrypter/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/ricn/encrypter/actions/workflows/security.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)

Mooseoft Encrypter signs and encrypts files and folders offline. Save a private copy for yourself, or make a `.moose` archive for a colleague and send it by email, shared drive, or USB. The recipient can check who signed it before saving the contents.

The desktop app and CLI run on macOS, Windows, and Linux. They share the same local identities, verified contacts, and archive format. You can create an archive in one client and open it in the other.

**Project status.** This is a pre-release build. Use disposable data for evaluation. [Security policy](SECURITY.md)

## Latest security audit

**[6.3 Astra Ultra report](docs/audits/2026-12-11-6.3-astra-ultra-80bf463.md)** · 11 December 2026 · [Commit `80bf463`](https://github.com/ricn/encrypter/tree/80bf463a11acb02089e5d882f3f8f166171ceaac)

This model-assisted review covered the desktop app, CLI, shared Rust crates, and file format interoperability. The report lists [four low-severity findings](docs/audits/2026-12-11-6.3-astra-ultra-80bf463.md#findings). [Independent security review and recovery testing of packaged builds](docs/audits/2026-12-11-6.3-astra-ultra-80bf463.md#open-questions-and-follow-up) remain open.

## Get started

**[Desktop app](docs/guides/desktop.md)** · **[CLI](docs/guides/cli.md)** · **[All documentation](docs/README.md)**

![The desktop File desk on macOS, with Encrypt, Share, and Decrypt actions and a place to drop files or folders.](docs/images/file-desk.webp)

## How it works

- **Protect files and folders.** A single document or a whole folder travels as one signed, encrypted archive. The original stays where it is. Opening the archive saves its contents to a new file or folder.
- **Share with people you know.** Exchange public contact cards and confirm the other person’s device code in person or on a trusted call. Choose the verified contacts who can open the archive. Include yourself as a recipient to open the same archive later.
- **Recover after losing a device.** Your 24 recovery words and a surviving archive addressed to you are enough to recover its contents on another computer. Keep a separate backup of the encrypted files. [Paper recovery](docs/guides/recovery.md)
- **Provide company recovery.** An organization can enroll a work profile so its new archives also open for a designated company custodian. Policies are signed and distributed offline. [Company recovery guide](docs/guides/company-recovery.md)

## Inside the project

Both clients use the same Rust implementation to sign archives with ML-DSA-87, wrap file keys with hybrid ML-KEM-1024 + P-384, and encrypt contents with AES-256-GCM. The architecture guide follows an archive from recipient selection through signature verification and export. [Architecture](ARCHITECTURE.md) · [Threat model](docs/threat-model.md) · [File format](docs/formats/package-v1.md)

To build the workspace, run the tests, or propose a change, start with the contributor guide. Send vulnerability reports through the project's private reporting channel. [Contributing](CONTRIBUTING.md) · [Report a vulnerability](SECURITY.md#reporting-a-vulnerability)

## License

Mooseoft Encrypter is licensed under Apache 2.0. The desktop app bundles DM Sans and Lucide icons with their own notices. [Project license](LICENSE) · [DM Sans](apps/desktop/assets/DM-Sans-LICENSE.txt) · [Lucide and Feather](apps/desktop/assets/Lucide-LICENSE.txt)
