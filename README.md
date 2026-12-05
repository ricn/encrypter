# Mooseoft Encrypter

Mooseoft is an offline desktop app and CLI for signing, encrypting and recovering files. You can protect a file for yourself, share an encrypted copy with verified contacts over any file-delivery channel, and recover it from the ciphertext and your 24 words.

The GPUI desktop app targets macOS, Windows and Linux. It shares the CLI’s Rust core, local identities, contact pins and file formats. SwiftUI and Jetpack Compose mobile clients are planned. [Client architecture](ARCHITECTURE.md#1-repository-and-dependency-boundaries)

Use disposable data while evaluating this development build. Independent review and recovery testing are release gates. Live peer-to-peer delivery, device linking and membership rotation are later milestones. [Roadmap and release gates](ARCHITECTURE.md#9-build-order-release-criteria-and-recovery-vector) · [Security status](SECURITY.md)

Signed files use age’s hybrid ML-KEM-768 + X25519 encryption for everyday access and paper recovery. The CLI handles the larger keys inside contact cards. Sender signatures use Ed25519. This v1 replaces the early classic-only prototype. For an old test installation, recover the same words into a fresh `--home` and exchange new cards. Keep the earlier build if you need to open its signed archives.

![Alice encrypts field-note.txt for Bob. Bob decrypts parcel.age, sees Alice listed as the verified sender, and reads the original note.](docs/cli-demo.gif)

## Open the desktop app

From the repository root, launch the file desk with Rust installed via rustup.

```sh
cargo run --locked --release -p mooseoft-desktop
```

On macOS, build a Finder-launchable local app with its own icon and Open With support.

```sh
apps/desktop/bundle-macos.sh
open "target/release/Mooseoft Encrypter.app"
```

Choose **Create identity** or select an existing CLI identity. In **File desk**, protect a file for yourself, prepare a copy for verified colleagues, or open a signed file. **Contacts** handles public card exchange and independent verification. **Identities** shows the profiles in the selected folder, their public keys and checkpoints. **Advanced** includes plain age encryption, external identity files, paper recovery and the temporary staging limit. A passphrase vault is available during setup or restore.

The desktop launcher accepts a protected file path, `--home` (or `MOOSEOFT_HOME`) and `--identity`. For pipelines, pass `-` as the input and/or `--stdout` for file output. The window handles secrets and sender review. With `--stdout`, exit status 0 means the complete result was written and flushed. Closing the app before that returns a failure status. Archive recovery always saves to a new file. On Linux, GPUI uses X11 or Wayland and Vulkan. Native file dialogs use the desktop portal. The Ubuntu build packages are listed in the [workspace CI workflow](.github/workflows/rust.yml).

## Build and try it

Open **About** in the desktop sidebar or run `mooseoft about` to see the version, build number, source revision, Rust compiler and build target. The report lists the four Mooseoft core crates built together and the locked versions of the main encryption, signing, recovery, storage and file-format libraries. **Copy build details** includes the full SHA-256 checksum of each listed third-party package. The report works offline and contains only build information.

Install Rust via rustup, then run these commands from the repository root.

```sh
cargo build --locked --release
cargo install --locked --path apps/cli
mooseoft identity create --name Alice
mooseoft encrypt report.pdf --out parcel.moose.age
mooseoft decrypt parcel.moose.age --out reopened.pdf
```

Setup displays the numbered recovery words on the controlling terminal and asks you to confirm two positions. Record the fingerprint and the words privately. Anyone holding the words controls this identity and can open its recoverable archives. Keep at least one independent copy of the ciphertext.

The default device store uses macOS Keychain, Windows user-scoped DPAPI or Linux Secret Service. On a headless machine, use `identity create --name Alice --vault` to choose an age scrypt vault. Recovery accepts the same option. Secrets are entered on a controlling terminal. The vault passphrase only unlocks that installation.

On macOS and Linux, profiles and contact pins live in `~/.mooseoft/encrypter/`. Windows uses `%LOCALAPPDATA%\Mooseoft\Encrypter\data\`. To use another directory, pass `--home DIR` or set `MOOSEOFT_HOME`. The flag takes precedence over the environment variable. Run `identity show` to see the full profile path, public age keys, and recovery-generation checkpoint. `identity list` shows the installed fingerprints. With multiple profiles, pass `--identity FULL_FINGERPRINT` to select one.

On upgrade, the first command that uses the default profile directory copies existing profiles and contact pins once if the new directory is absent. An existing empty folder stays empty. The previous default was `~/Library/Application Support/com.Mooseoft.Encrypter/` on macOS and `$XDG_DATA_HOME/encrypter/` (usually `~/.local/share/encrypter/`) on Linux. The previous directory remains a backup of the state at migration time. Subsequent default operations use the new directory. Explicit overrides select their directory directly.

Profiles created before post-quantum protection appear under **Identities** as **Earlier identity format**. Current profiles in the same folder remain usable. To keep the earlier fingerprint, choose a new, empty profile folder and use **Recover from paper** with the original 24 words. Share the new public card with your contacts. Keep the earlier profile and a compatible earlier build for files encrypted with its old keys.

## Share a signed file

Alice and Bob each create their own identity and export a public card.

```sh
mooseoft contact export --out alice.contact
```

After exchanging cards, Alice runs the following commands. The verification prompt expects the full fingerprint Bob supplies in person or over an independently trusted channel.

```sh
mooseoft contact import bob.contact
mooseoft contact verify Bob
mooseoft encrypt report.pdf --to Bob --out parcel.moose.age
```

Bob imports and verifies Alice's card the same way. After receiving the ciphertext, he runs `mooseoft decrypt parcel.moose.age --out report.pdf`. Output paths must be new. Repeat `--to` for multiple contacts. You can also pass a full fingerprint, including its space-grouped form in quotes. Fingerprint-shaped names are reserved. Alice also receives a decryptable retained copy by default. She can omit it with `--no-sender-copy`.

A card authorizes offline encryption for 30 days from issue. Export and import a fresh card to renew it. A different root-signed membership head pauses encryption for that contact. Compare the fingerprint, generation and head with the owner using `identity show`. Use `contact verify NAME --fingerprint FP --generation GEN --head HEAD` to choose the confirmed branch. If a conflicting card cannot fit in the contact book, the contact stays paused and `contact list` shows the retained checkpoints.

## Protect files and folders together

Drop files or folders onto the desktop File desk, or choose **Protect files and folders** and add them to the selection. Protect or share the whole selection as one signed `parcel.moose.age`. The recipient can review the sender, inspect the contents, and choose **Save unencrypted folder…**.

```sh
mooseoft encrypt Letter.txt Photos/ --to Bob --out parcel.moose.age
mooseoft decrypt parcel.moose.age --out-dir "Client handoff"
mooseoft decrypt parcel.moose.age --recovery --review --out-dir "Paper restore"
```

`--out-dir` names a new folder. For the example above, it contains `Letter.txt` and `Photos/`. When protecting just `Photos/`, the new folder contains its children directly. Hidden files and empty folders are included. Collections support ordinary files and directories with portable names. An unsupported link, special file or conflicting name stops the operation.

Collections require a version of Mooseoft that supports the signed tar payload. One regular file, including a user-supplied tar file, continues to use the original single-file format and `decrypt --out`. The staging limit counts the complete uncompressed tar stream. Recovery with `--archive` saves a new encrypted file that opens with `--out-dir` on the replacement device.

## Recover from paper

On a clean installation, recover the identity and a personal encrypted copy in one session.

```sh
mooseoft identity recover --name Bob --file parcel.moose.age --out restored.moose.age --review
mooseoft decrypt restored.moose.age --out report.pdf --review
```

Compare the recovered fingerprint with the paper backup. The first command enrolls fresh operational keys and verifies the archive before wrapping its original signed package for the replacement device. The second opens the new copy with daily credentials. Re-import and verify Alice's card to restore her trusted name.

For identity-only recovery, omit the file options. For a file found later, `decrypt INPUT --recovery --archive --out NEW` creates another personal archive. For a one-time plaintext export, `decrypt INPUT --recovery --out NEW --review` works with just the paper and ciphertext.

By default, decryption requires a verified sender. `--review` displays applicable sender warnings and requires a separate terminal confirmation before export. Integrity failures and ineligible recipients always block export. Eligible owners can recover files even after losing their address book.

## Pipes and plain age files

Use `-` as the input or output path for file commands. Signed stdin defaults to the display name `document`. Override it with `encrypt --name NAME`. Signed encryption needs temporary disk space for the entire ciphertext. It rechecks the sender and recipients before copying ciphertext into the destination directory or writing the first byte to stdout. A changed recipient membership can require a retry.

Decryption verifies the complete input in private staging before exporting it. The default staging budget is 1 GiB per operation. Set `--max-staging-bytes BYTES` on `decrypt`, `raw decrypt`, or `identity recover --file` to choose a different budget. Signed plaintext export counts the original file bytes. Archive recovery also counts framing and signatures. Allow space for the staged data and the destination copy.

```sh
mooseoft raw encrypt report.pdf --recipient age1pq1... --out report.age
mooseoft raw decrypt report.age --identity-file key.txt --out original.pdf
```

Raw mode carries the original bytes and provides age integrity only. It supports native hybrid or classic X25519 age identity files containing one key, the active device's reading key, or `raw decrypt --recovery`. Raw encryption accepts a single recipient family per file. Classic `age1…` recipients provide classical confidentiality. Go age 1.3 or later can open a signed file with a matching hybrid identity and return the inner package.

The CLI writes trust reports and errors to stderr. Exit code 0 means success, 2 means invalid command syntax, 3 means no matching file key, 4 means the signed audience excludes the active identity, and 5 means sender review is required. Other failures use 1.

## Workspace and verification

To stamp both clients with a release build number, set `MOOSEOFT_BUILD_NUMBER` when building the workspace. CI uses its workflow run number and attempt, for example `42.1`. Local builds use the Unix time when Cargo generates the build details, or `SOURCE_DATE_EPOCH` when supplied for reproducible builds. The macOS bundler also writes the version and build number into Finder’s Get Info panel.

| Package | Responsibility |
| --- | --- |
| `mooseoft-identity` | Recovery derivation, device credentials, membership proofs and signed records |
| `mooseoft-file` | Streaming hybrid age, signed framing, digest and signature checks |
| `mooseoft-platform` | Device stores, headless vault, staging and conditional file publication |
| `mooseoft-app` | Profile selection, contact trust, recipient resolution, export policy and recovery |
| `apps/desktop` | GPUI file desk, onboarding, contact verification and interactive sender review |
| `apps/cli` | Command parsing, private prompts, streams and terminal output |

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --release
```

The test suite includes the published identity vector, an archive from Go age, a historical signed package and clean-home recovery. CI runs the workspace tests on macOS, Windows and Linux and exchanges raw files with the reference age CLI for both recipient families. [Identity profile](docs/formats/identity-v1.md) · [Signed package](docs/formats/package-v1.md) · [Threat model](docs/threat-model.md)
