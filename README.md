# Mooseoft Encrypter

[![Rust CI](https://github.com/ricn/encrypter/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/ricn/encrypter/actions/workflows/rust.yml)
[![Security checks](https://github.com/ricn/encrypter/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/ricn/encrypter/actions/workflows/security.yml)
[![Linux line coverage at 97ab845](https://img.shields.io/badge/line%20coverage%20%4097ab845-88.27%25-2e7956)](https://github.com/ricn/encrypter/actions/runs/49023460331)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)

**[Desktop app](#desktop-app)** · **[Command line](#command-line)** · **[Latest audit](#latest-security-audit)** · [Documentation](docs/README.md) · [Mooseoft.com](https://mooseoft.com)

Mooseoft Encrypter signs and encrypts files and folders offline. Save a private copy for yourself, or make a `.moose` archive for a colleague and send it by email, shared drive, or USB. The recipient can check who signed it before saving the contents.

The desktop app and CLI run on macOS, Windows, and Linux. They share the same local identities, verified contacts, and archive format. You can create an archive in one client and open it in the other.

**Project status.** This is a pre-release build. Use disposable data for evaluation. [Security policy](SECURITY.md)

**Linux downloads.** The next x86-64 CLI and Desktop ZIPs target Ubuntu 24.04 LTS (glibc 2.39) or newer. Desktop also needs X11 or Wayland and Vulkan. The [v0.1.2 Desktop ZIP requires glibc 2.43](https://github.com/ricn/encrypter/issues/119). [Verify a download](docs/release-candidates.md#verify-a-download-before-opening-it)

**[Run your own security audit](docs/audits/README.md#reviewer-instructions)** and **[contribute a report](docs/audits/README.md#contribute-a-review)**, even if you find no issues. Include the commit you reviewed, the checks you ran, and what you left untested so others can repeat and build on your work. [Report suspected vulnerabilities privately](SECURITY.md#reporting-a-vulnerability).

## Desktop app

[Set up the desktop app](docs/guides/desktop.md), then drop a file or folder onto **Encrypt** to keep a private copy or **Share** to choose recipients. Drop a `.moose` archive onto **Decrypt** to check who signed it.

![The File desk on macOS with illustrated Encrypt, Share, and Decrypt buttons above the drop zone.](docs/images/file-desk.webp)

| Alex shares the folder | Maya checks the sender |
| --- | --- |
| [![Alex selects Maya Chen as a verified recipient and keeps access with Include me.](docs/images/share-folder.webp)](docs/images/share-folder.webp) | [![Maya sees Alex Morgan as the verified sender, the three filenames, and the signature details before saving.](docs/images/sender-review.webp)](docs/images/sender-review.webp) |

## Command line

After [verifying Maya’s device](docs/guides/cli.md#share-a-file), Alex runs `mooseoft encrypt Fieldwork --to "Maya Chen" --preview` to see who could open the archive. To create it, Alex runs the command again with `--out fieldwork.moose` in place of `--preview`. The second command checks the current contacts and company policy again to decide who gets access.

![The mooseoft encrypt command lists Alex Morgan and Maya Chen as recipients and confirms that it saved fieldwork.moose.](docs/images/cli-encrypt.webp)

Maya runs `mooseoft decrypt fieldwork.moose --review` to check Alex’s signature and the list of files. She can enter a new folder name to save them or press Enter to cancel.

![The CLI verifies Alex Morgan as the sender, lists three files, and prompts Maya for a new folder path.](docs/images/cli-decrypt.webp)

## How it works

- **Protect files and folders.** A single document or a whole folder travels as one signed, encrypted archive. The original stays where it is. Opening the archive saves its contents to a new file or folder.
- **Share with people you know.** Exchange public contact cards and confirm the other person’s device code in person or on a trusted call. Choose the verified contacts who can open the archive. Include yourself as a recipient to open the same archive later.
- **Recover after losing a device.** Your 24 recovery words and a surviving archive addressed to you are enough to recover its contents on another computer. Keep a separate backup of the encrypted files. [Paper recovery](docs/guides/recovery.md)
- **Provide company recovery.** An organization can enroll a work profile so its new archives also open for a designated company custodian. Policies are signed and distributed offline. [Company recovery guide](docs/guides/company-recovery.md)

## Latest security audit

**[15 December 2026 model-assisted report](docs/audits/2026-12-15-model-a7d9a11.md)** · [Commit `a7d9a11`](https://github.com/ricn/encrypter/tree/a7d9a11d524f995bff264d12721a6562f79c42d8)

This review covered the desktop app, CLI, shared Rust crates, file format interoperability, parser replay and release checks. The report lists [three low-severity findings](docs/audits/2026-12-15-model-a7d9a11.md#findings). The previous [6.3 Astra Ultra report](docs/audits/2026-12-11-6.3-astra-ultra-80bf463.md) at `80bf463` remains available. [Independent security review and recovery testing of packaged builds](docs/audits/2026-12-15-model-a7d9a11.md#open-questions-and-follow-up) remain open.

## Inside the project

Both clients use the same Rust implementation to sign archives with ML-DSA-87, wrap file keys with hybrid ML-KEM-1024 + P-384, and encrypt contents with AES-256-GCM. The architecture guide follows an archive from recipient selection through signature verification and export. [Architecture](ARCHITECTURE.md) · [Threat model](docs/threat-model.md) · [File format](docs/formats/package-v1.md)

To build the workspace, run the tests, or propose a change, start with the contributor guide. Send vulnerability reports through the project's private reporting channel. [Contributing](CONTRIBUTING.md) · [Report a vulnerability](SECURITY.md#reporting-a-vulnerability)

## License

Mooseoft Encrypter is licensed under Apache 2.0. The desktop app bundles DM Sans and Lucide icons with their own notices. [Project license](LICENSE) · [DM Sans](apps/desktop/assets/DM-Sans-LICENSE.txt) · [Lucide and Feather](apps/desktop/assets/Lucide-LICENSE.txt)
