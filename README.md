# Mooseoft Encrypter

Mooseoft is an offline desktop app and CLI for signing, encrypting and recovering files. You can encrypt a file for yourself, share an encrypted copy with verified contacts over any file-delivery channel, and recover it from the ciphertext and your 24 words.

The GPUI desktop app targets macOS, Windows and Linux. It shares the CLI’s Rust core, local identities, contact pins and file formats. SwiftUI and Jetpack Compose mobile clients are planned. [Client architecture](ARCHITECTURE.md#components)

Use disposable data while evaluating this development build. Independent review and recovery testing are release gates. Live peer-to-peer delivery, device linking and membership rotation are later milestones. [Security review and release evidence](docs/security-review-2026-12-03.md) · [Security status](SECURITY.md)

Signed files use ML-KEM-1024 with P-384 to protect a fresh 256-bit file key, and AES-256-GCM to encrypt the contents. ML-DSA-87 authenticates identities, contact cards, files and folders. The CLI and desktop app handle the keys inside contact cards. The owner keeps 24 words and confirms a single public fingerprint.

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

Choose **Create identity** or select an existing CLI identity. In **File desk**, choose **Encrypt** for a personal copy, **Share** for verified colleagues, or **Decrypt** to review the sender and save an unencrypted copy. **Contacts** handles public card exchange and independent verification. **Identities** shows the profiles in the selected folder, their fingerprints and device records. **Advanced** includes paper recovery and company policy settings. File operations check available disk space automatically. A passphrase vault is available during setup or restore.

The desktop launcher accepts an encrypted file path, `--home` (or `MOOSEOFT_HOME`) and `--identity`. For pipelines, pass `-` as the input and/or `--stdout` for file output. The window handles secrets and sender review. With `--stdout`, exit status 0 means the complete result was written and flushed. Closing the app before that returns a failure status. Archive recovery always saves to a new file. On Linux, GPUI uses X11 or Wayland and Vulkan. Native file dialogs use the desktop portal. The Ubuntu build packages are listed in the [workspace CI workflow](.github/workflows/rust.yml).

## Build and try it

Open **About** in the desktop sidebar or run `mooseoft about` to see the version, build number, source revision, Rust compiler and build target. The report lists the four Mooseoft core crates built together and the locked versions of the main encryption, signing, recovery, storage and file-format libraries. **Copy build details** includes the full SHA-256 checksum of each listed third-party package. The report works offline and contains only build information.

Install Rust via rustup and a platform C/C++ toolchain for AWS-LC. Then run these commands from the repository root.

```sh
cargo build --locked --release
cargo install --locked --path apps/cli
mooseoft identity create --name Alice
mooseoft encrypt report.pdf --out parcel.moose
mooseoft decrypt parcel.moose --out reopened.pdf
```

Run `mooseoft` for a command overview and everyday examples. For examples of sharing a folder or opening a collection, use `mooseoft encrypt --help` or `mooseoft decrypt --help`.

Setup displays the numbered recovery words on the controlling terminal and asks you to confirm two positions. Record the fingerprint and the words privately. Anyone holding the words controls this identity and can open its recoverable archives. Keep at least one independent copy of the ciphertext.

The default device store uses macOS Keychain, Windows user-scoped DPAPI or Linux Secret Service. On a headless machine, use `identity create --name Alice --vault` to choose an AES-256-GCM vault protected by scrypt. Recovery accepts the same option. Secrets are entered on a controlling terminal. The vault passphrase only unlocks that installation.

On macOS and Linux, profiles and contact pins live in `~/.mooseoft/encrypter/`. Windows uses `%LOCALAPPDATA%\Mooseoft\Encrypter\data\`. To use another directory, pass `--home DIR` or set `MOOSEOFT_HOME`. The flag takes precedence over the environment variable. Choose an owner-controlled directory. The clients reject unsafe write permissions and links in the profile path, including Windows junctions. Run `identity show` to see the full profile path, device code and recovery-generation checkpoint. `identity list` shows the installed fingerprints. With multiple profiles, pass `--identity FULL_FINGERPRINT` to select one.

On upgrade, the first command that uses the default profile directory copies existing profiles and contact pins once if the new directory is absent. An existing empty folder stays empty. The previous default was `~/Library/Application Support/com.Mooseoft.Encrypter/` on macOS and `$XDG_DATA_HOME/encrypter/` (usually `~/.local/share/encrypter/`) on Linux. The previous directory remains a backup of the state at migration time. Subsequent default operations use the new directory. Explicit overrides select their directory directly.

Mooseoft v1 is the first supported format. For data from experimental builds, keep the matching build and profile to open those files. Restoring the words in the current app creates a current identity. Record its fingerprint and verify fresh contact cards before sharing.

## Share a signed file

Alice and Bob each create their own identity and export a public card.

```sh
mooseoft contact export --out alice.contact
```

After exchanging cards, Alice runs the following commands. Ask Bob for the **Device code** from his Identity screen or `identity show`, in person or over an independent channel. Enter it at the verification prompt.

```sh
mooseoft contact import bob.contact
mooseoft contact verify Bob
mooseoft encrypt report.pdf --to Bob --preview
mooseoft encrypt report.pdf --to Bob --out parcel.moose
```

Bob imports and verifies Alice's card the same way. After receiving the ciphertext, he runs `mooseoft decrypt parcel.moose --out report.pdf`. Output paths must be new. Repeat `--to` for multiple contacts. You can also pass a full fingerprint, including its space-grouped form in quotes. Fingerprint-shaped names are reserved. Alice also receives a decryptable retained copy by default. She can omit it with `--no-sender-copy`.

Use `mooseoft contact list Bob --ready` to find eligible contacts by name or fingerprint prefix. Encryption preview shows the selected inputs and the names and fingerprints of everyone who can open the planned archive, including company recovery. It also works before unlocking a passphrase vault. Encryption checks the recipients again when it writes the archive.

Sharing requires a card issued within 30 days and a device code independently confirmed within 30 days. A refreshed card alone cannot renew that confirmation. A changed device pauses sending until you import its card and confirm its code. The code identifies the entire signed device record, including the owner’s root and the device keys.

## Company-controlled offline recovery

Enroll each work profile with a policy signed by the company. Both clients automatically include the required recipient in every new signed file or folder from that profile, including when you select no colleagues or omit the sender’s copy. An enrolled profile can open previously received files as usual. Personal profiles use the recipients you select.

**Prepare the recovery kit.** On an offline custodian computer, create a dedicated identity. Keep its credentials and paper words under company control. Keep an independent backup of the encrypted project files. The following commands assume one active identity on each computer.

```sh
mooseoft identity create --name "Company Recovery"
mooseoft contact export --out company.contact
mooseoft policy issue --revision 1 --out company.policy
mooseoft identity show
```

By default the same identity signs the policy and receives recovery access. For separate custodians, select a dedicated policy authority profile, import and independently verify the recovery contact on it, and add `--recipient "Company Recovery"` when issuing the policy. Only the designated recovery identity receives archive access. Issuance prompts privately for the signing authority’s words. Desktop offers the same workflow under **Advanced → Company recovery policy → Issue a policy**.

**Enroll a work profile.** Carry the public card and signed policy to the employee, for example on USB. Obtain the recovery device code and authority root fingerprint independently from the custodian. Use Contacts to import and verify the card, then choose **Advanced → Company recovery policy**, enter the authority fingerprint, choose the policy, review the recipient and install it. On the CLI, substitute the independently obtained fingerprint below.

```sh
mooseoft contact import company.contact
mooseoft contact verify "Company Recovery"
mooseoft policy install company.policy --authority AUTHORITY_FINGERPRINT --review
mooseoft policy show
mooseoft encrypt Project/ --out Project.moose
```

To preview a policy on its own, run `mooseoft policy inspect company.policy --authority AUTHORITY_FINGERPRINT`. The report shows the verified signer, proposed recovery recipient and revision. An enrolled profile can use its pinned signer by omitting `--authority`. During `policy install --review`, approval applies to the signed bytes displayed in that review.

**Test recovery.** On a clean offline computer, choose **Decrypt → Recovery words**, enter the company’s words, review the sender, and save the folder. The CLI equivalent is `mooseoft decrypt Project.moose --recovery --review --out-dir "Restored project"`. Files use `--out` instead. Neither the employee’s words nor a copy of their profile is needed.

**Renew and rotate.** The policy screen and `policy show` display the recovery contact’s renewal deadline. Import a fresh card and independently reconfirm the device within 30 days. A stale, retired, missing or conflicting recovery contact stops new company writes. A replacement device with the same root and paper key uses the normal contact replacement workflow. To designate a different recovery identity, issue a higher revision with the same authority, distribute it, and verify the new contact before installation. Each enrolled profile rejects a different issuer, an older revision and conflicting instructions at the same revision. Keep old recovery kits for archives created under earlier policies.

**Deployment scope.** The policy lives inside the local work profile. Removing the distributed policy file leaves enrollment intact. Enroll each workstation, including clean installations restored from paper, before using it for company work. A disconnected workstation learns about a policy change when it receives it. This feature assumes trusted local profile storage and a trustworthy clock. People controlling a workstation can use another profile, restore a previous state or use other software. Use the supported clients and your organization’s deployment controls where mandatory coverage matters.

## Lost device or exposed paper backup

**Lost device, paper still private.** On a clean installation choose **Identity → Replace a lost device**. Enter the words and compare the recovered fingerprint with your paper. If available, enter the lost device code from a saved checkpoint or a contact. The replacement contact card then carries a root-signed retirement notice. Give the card to your contacts and confirm the new code with each over an independent channel. Contacts need this build to enforce device retirement. Until delivery, an updated peer can still use its previous confirmation for up to 30 days. A contact who learns of the loss can immediately choose **Report a lost device or exposed words** or run `mooseoft contact retire Bob`.

```sh
mooseoft identity recover --name Bob --replaces OLD_DEVICE_CODE
mooseoft contact export --out replacement.contact
```

**Words seen or copied by someone else.** On a trusted computer choose **Identity → My recovery words were exposed** or run `mooseoft --identity OLD_FINGERPRINT identity exposed`. This retires the old profile locally before new setup begins. If setup is interrupted, resume with **Set up identity** or `identity create`. If the old profile is unavailable, create a fresh identity directly. Keep the new paper backup, send the new card and confirm the device code independently. Each contact retires the entire old fingerprint with `mooseoft contact retire OLD_FINGERPRINT --exposed-words`. They can then import the fresh identity under the same name.

**Encrypt an archive for a new identity after exposure.** Decrypt the old archive, review the sender, and choose **Encrypt for a fresh identity**. Choose the new profile and save to a new path. For example, on the CLI:

```sh
mooseoft --identity OLD_FINGERPRINT decrypt old.moose --recovery --review --protect-for NEW_FINGERPRINT --out fresh.moose
```

The fresh identity signs a new personal archive containing the verified file or folder. An enrolled fresh profile also includes its company recovery recipient. A replacement created through the exposed-words workflow carries forward its company policy and needs a freshly verified recovery contact. If setup is restarted independently, enroll the replacement before creating company archives. Open the new archive to check it. Keep the original wherever you need its original signature. People who already hold old ciphertext and the exposed words can still open that copy.

**If the exposed identity signed its own company policy**, retire it locally and set up a new policy authority. Have that authority issue a policy for a recovery recipient whose keys are still private. Enroll a fresh profile in the same profile folder and verify its recovery contact. Obtain the new signing authority’s full fingerprint from the administrator through an independent channel. In Desktop, decrypt the old archive with its paper words, choose **Encrypt for a fresh identity**, select the enrolled profile, and enter the fingerprint under **Confirm replacement policy authority**. On the CLI, supply the same fingerprint when reviewing the copy.

```sh
mooseoft --identity OLD_FINGERPRINT decrypt old.moose --recovery --review \
  --protect-for NEW_PROFILE_FINGERPRINT --replacement-authority NEW_AUTHORITY_FINGERPRINT --out fresh.moose
```

This offline operation writes a newly signed encrypted archive directly. The new policy can start at revision 1. Its designated recovery recipient can open the archive even when the signing authority and recovery recipient are separate identities.

## Encrypt files and folders together

Drop files or folders onto **Encrypt** or **Share** in the File desk, or browse for them. Drop an encrypted file onto **Decrypt** to review its sender. Encrypt or share the whole selection as one signed `parcel.moose`. The recipient can review the sender, inspect the contents, and choose **Save unencrypted folder…**.

```sh
mooseoft encrypt Letter.txt Photos/ --to Bob --out parcel.moose
mooseoft decrypt parcel.moose --out-dir "Client handoff"
mooseoft decrypt parcel.moose --recovery --review --out-dir "Paper restore"
```

`--out-dir` names a new folder. For the example above, it contains `Letter.txt` and `Photos/`. When protecting just `Photos/`, the new folder contains its children directly. Hidden files and empty folders are included. Collections support ordinary files and directories with portable names. An unsupported link, special file or conflicting name stops the operation.

Run `mooseoft inspect parcel.moose` to read the sender report, signed name, size and collection entries before exporting. Use `--recovery` to inspect with paper words. A valid signature with sender warnings produces the report and exit code 5. A failed integrity or recipient check stops inspection before any report is printed.

To inspect and save in one operation, run `mooseoft decrypt parcel.moose --review`. Enter a new output path after reading the report, or press Enter to cancel. This also works with `mooseoft decrypt - --review` when the archive arrives on stdin. The terminal handles the questions and the CLI saves the bytes it already checked.

Regular files and folders are staged privately and published to a new name. On Unix, a shared output volume needs a protected staging location on the same filesystem. On Windows, the volume must support persistent access-control lists. Choose a private output location if the volume cannot provide those protections.

Collections require a version of Mooseoft that supports the signed tar payload. One regular file, including a user-supplied tar file, continues to use the original single-file format and `decrypt --out`. Opening a collection needs temporary space for its complete uncompressed tar stream and space on the destination drive for the extracted files. Recovery with `--archive` saves a new encrypted file that opens with `--out-dir` on the replacement device.

## Recover from paper

In Desktop, choose **Recover from paper** and enter one word in each numbered box. Press Tab to move to the next word. You can also paste all 24 words into box 1, separated by spaces or line breaks, with or without the printed `v1:` prefix. Words stay hidden unless you choose **Show words**.

On a clean installation, recover the identity and a personal encrypted copy in one session.

```sh
mooseoft identity recover --name Bob --file parcel.moose --out restored.moose --review
mooseoft decrypt restored.moose --out report.pdf --review
```

Enter the 24 words, optionally prefixed with the printed version (for example `v1:`). Compare the recovered fingerprint with the paper backup. The first command enrolls fresh operational keys and verifies the archive before wrapping its original signed package for the replacement device. For enrolled profiles, a signature-preserving restore also wraps the file key for company recovery when the original signed audience authorizes it. For older archives that omitted the company, export the reviewed contents and protect them as a new company archive. The second command opens the new copy with daily credentials. Re-import and verify Alice's card to restore her trusted name.

For identity-only recovery, omit the file options. For a file found later, `decrypt INPUT --recovery --archive --out NEW` creates another personal archive. For a one-time plaintext export, `decrypt INPUT --recovery --out NEW --review` works with just the paper and ciphertext.

By default, CLI decryption requires a verified sender and current file encryption. The report identifies the encryption used on the input. Use `--review` to see the report and approve the export. Integrity failures and ineligible recipients always block export. Eligible owners can recover files even after losing their address book.

## Start fresh during development

This build uses a single device membership format for profiles, contact cards and signed archives. Earlier development formats are unsupported. To start over, choose a new profile folder with `--home DIR` and create an identity or restore your 24 words. Share your new contact card and confirm the device code with your contacts. Restore never replaces an existing profile.

You can still export a current archive with your words when the matching local profile uses an unsupported credential store. Review the sender before saving because local trust information is unavailable. Saving a protected recovery copy requires a working profile.

## Pipes and staging limits

Use `-` as the input or output path for file commands. Signed stdin defaults to the display name `document`. Override it with `encrypt --name NAME`. Signed encryption needs temporary disk space for the entire ciphertext. It rechecks the sender and recipients before copying ciphertext into the destination directory or writing the first byte to stdout. A changed recipient membership can require a retry.

Decryption verifies the complete input in private staging before exporting it. Mooseoft checks free space on the temporary and destination drives. When both copies share a drive, it budgets for both. It rechecks space during writes, including for stdin. Set `--max-staging-bytes BYTES` on `inspect`, `decrypt` or `identity recover --file` to impose a smaller per-operation staging budget. Signed plaintext export counts the original file bytes. Archive recovery also counts framing and signatures. Allow space for the staged data and the destination copy.

After encryption the CLI reports the destination and who can open the copy, including any required company recovery recipient. Completion messages, export warnings and errors go to stderr. Inspection and preview commands write their reports to stdout. When exporting with `--out -`, stdout carries the file bytes. Exit code 0 means success, 2 means invalid command syntax, 3 means no matching file key, 4 means the signed audience excludes the active identity, and 5 means the file needs review. Other failures use 1.

## Workspace and verification

To stamp both clients with a release build number, set `MOOSEOFT_BUILD_NUMBER` when building the workspace. CI uses its workflow run number and attempt, for example `42.1`. Local builds use the Unix time when Cargo generates the build details, or `SOURCE_DATE_EPOCH` when supplied for reproducible builds. The macOS bundler also writes the version and build number into Finder’s Get Info panel.

| Package | Responsibility |
| --- | --- |
| `mooseoft-identity` | Recovery derivation, device credentials, membership proofs and signed records |
| `mooseoft-file` | Signed encryption, framing, digest and signature checks |
| `mooseoft-platform` | Device stores, headless vault, staging and conditional file publication |
| `mooseoft-app` | Profile selection, contact trust, recipient resolution, export policy and recovery |
| `apps/desktop` | GPUI file desk, onboarding, contact verification and interactive sender review |
| `apps/cli` | Command parsing, private prompts, streams and terminal output |

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --release
```

The Rust workflow reports Linux workspace coverage in the Ubuntu job summary. Download `linux-workspace-coverage` from the workflow run and open `index.html` to see which lines the release tests and CLI interoperability checks exercised. Windows and macOS have separate test jobs. For a local report from the Rust tests, install `cargo-llvm-cov` and run `cargo llvm-cov --locked --workspace --release --html`.

The Security workflow checks the locked dependency graph against RustSec on pull requests, pushes to `main`, and weekly. Known vulnerabilities fail the check. To run it locally with `cargo-deny`, use `cargo deny --workspace --locked check advisories --warn unmaintained`. On the public repository, the workflow also runs CodeQL on Rust source and sends findings to GitHub code scanning.

To exercise native credential cleanup, run the following with an unlocked macOS Keychain or an unlocked Linux Secret Service in your D-Bus session. Linux also needs `gdbus`. The test interrupts a disposable enrollment after storing its credentials, checks that only the unpublished entry is removed, then uses the original device to sign and open a file. It removes its test entries on completion.

```sh
cargo test --locked --release -p mooseoft-app --lib profile::native_tests::unpublished_native_enrollments_are_reconciled -- --ignored --exact --nocapture
```

The tests cover the published recovery vector, signed file and collection fixtures, duplicate enrollment, unknown versions and paper recovery. An independent test derives the ML-DSA root, checks contact and archive signatures, and exchanges encrypted streams with Tink. CI runs the workspace tests on macOS, Windows and Linux. [Identity profile](docs/formats/identity-v1.md) · [Signed package](docs/formats/package-v1.md) · [Threat model](docs/threat-model.md)
