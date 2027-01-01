# Command-line client

The `mooseoft` command works with the same identities, contacts, and `.moose` archives as the desktop app. Run it from a terminal for identity setup, secret entry, and sender review.

## Install and try it

For a packaged build, [choose and verify the CLI ZIP for your system](../release-candidates.md#choose-a-download).

Install Rust through rustup and a native C/C++ toolchain for AWS-LC. From the repository root, install the CLI into Cargo’s binary directory and show its command overview.

```sh
cargo install --locked --path apps/cli
mooseoft --help
```

For a first round trip, create an identity and use the sample document in this checkout. Choose unused output names. If you already have an identity, skip the create command. With several installed, select one with `--identity FULL_FINGERPRINT`.

```sh
mooseoft identity create --name Alice
mooseoft encrypt testdata/packages/message.txt --out parcel.moose
mooseoft decrypt parcel.moose --out reopened.txt
```

Setup shows the 24 numbered words on the controlling terminal and asks for two positions. Write down the words in order and the full fingerprint. Compare `reopened.txt` with the original to check the round trip. On a headless machine, add `--vault` to `identity create` or `identity recover` to use a local passphrase vault. [Profile selection, storage, and backups](identities-and-contacts.md)

## Share a file

Alice exports her card as `alice.contact`. On his computer, Bob exports `bob.contact`. They exchange the files. Here Alice imports Bob’s card. She calls Bob at a known number for the **Device code** shown by his `mooseoft identity show` or desktop identity view, then enters it at the verification prompt.

```sh
mooseoft contact export --out alice.contact
mooseoft contact import bob.contact
mooseoft contact verify Bob
mooseoft contact list Bob --ready
```

Alice can use `--to Bob` if the name is unambiguous. On a managed computer, the company recovery name is reserved. If Bob shares that name, Alice must use his full fingerprint. Company recovery is included automatically.

To select Bob’s root identity explicitly, replace `BOB_FINGERPRINT` in both commands below with the full fingerprint next to his name in the contact list. Use all 64 hexadecimal digits and keep the quotes if the digits are grouped with spaces.

```sh
mooseoft encrypt report.pdf --to "BOB_FINGERPRINT" --preview
```

**Preview applies only to this command.** It lists the current inputs and everyone who could open the archive, including any required company recovery recipient. It exits without unlocking the vault, creating an archive, or saving the selection for later.

```sh
mooseoft encrypt report.pdf --to "BOB_FINGERPRINT" --out shared.moose
```

Each encryption command selects recipients from the current contacts and includes anyone required by the current company policy. If Bob replaces his device between commands, his fingerprint stays the same. Alice still needs his updated card and must [confirm the new device code](identities-and-contacts.md#verify-or-renew-a-contact) independently.

Before saving the file or writing the first archive byte to stdout, Mooseoft rechecks the policy and recipients it used for that encryption. If the local policy or a selected device record has changed, it stops without publishing the archive.

Repeat `--to` for additional recipients. The sender retains access by default when sharing. Use `--no-sender-copy` to omit that optional copy.

Alice sends `shared.moose` to Bob. He imports and verifies Alice’s card the same way, then opens the archive and chooses a new destination.

```sh
mooseoft decrypt shared.moose --out received.pdf
```

## Try guest encryption locally

Only the [test CLI](../../infra/reader/README.md) accepts `--guest`. The [release decision](../guest-release.md) keeps it out of ordinary builds. With a disposable vault and synthetic file from the test guide, preview the audience first.

```sh
target/guest-test/mooseoft --home "$trial/home" encrypt --guest "$trial/note.txt" --preview
target/guest-test/mooseoft --home "$trial/home" encrypt --guest "$trial/note.txt" --out "$trial/attachment.mguest"
```

Use one regular file up to 32 MiB, no `--to`, and a new output path. Guest creation excludes pipes, folders, links and executable inputs. Add `--no-sender-copy` to both commands to omit your own recovery access. A required company recipient still has access. A preview prints no key.

Use a private, unrecorded controlling terminal. Confirm creation, then confirm separately to show the key. Redirecting standard output or errors cannot capture it. A skipped reveal or interruption can leave an attachment without a usable key. If a sync error reports publication, check the destination. Preserve the original and make a fresh pair at a new path when needed.

Send the attachment and the key through separate trusted channels. The short reference only matches messages. Anyone with both parts can reopen or forward them, even after you create another pair. See the [guest reader guide](guest-reader.md).

## Open a folder or selection

One regular file uses `--out`, even if the input file was itself a tar archive. Encrypting one folder or several paths makes a collection. Use `--out-dir` to open it in a new directory.

```sh
mooseoft encrypt Letter.txt Photos/ --to Bob --out handoff.moose
mooseoft inspect handoff.moose
mooseoft decrypt handoff.moose --out-dir "Client handoff"
```

Here the destination contains `Letter.txt` and `Photos/`. If you encrypt just `Photos/`, its children appear directly in the destination. Hidden files and empty directories are included. Links, special files, and names that conflict under the portable path rules stop the operation.

## Inspect and review

`mooseoft inspect ARCHIVE` writes the checked sender report, name, size, and collection entries to stdout. Add `--recovery` to inspect with paper words. A valid signature with sender warnings produces a report and status 5. A failed integrity or recipient check stops inspection before the report.

To review and save the same checked bytes, run `mooseoft decrypt handoff.moose --review`. Read the report on the terminal and enter a new output path, or press Enter to cancel. Ordinary decryption requires a verified sender. Review can authorize a one-time export from an unfamiliar sender. Integrity failures and missing recipient roles always block export.

## Pipes, disk space, and exit codes

Use `-` for stdin or stdout on single-file operations. Stdin defaults to the signed display name `document`. Set `--name` to give the contents a meaningful name. In a POSIX shell, these commands encrypt the sample from stdin, then pass the archive back through stdin for review.

```sh
mooseoft encrypt - --name note.txt --out note.moose < testdata/packages/message.txt
mooseoft decrypt - --review < note.moose
```

Secrets and approvals use the controlling terminal. Preview and inspection reports use stdout. With `--out -`, stdout carries file bytes. Completion messages and errors use stderr. Redirected decryption diagnostics include trust warnings and omit the detailed sender report.

Encryption stages the complete ciphertext. Opening verifies the complete input in private temporary storage before publication. Allow room for staging and the destination, including the uncompressed tar stream when extracting a collection. Both clients check free space during writes. On Unix, shared destinations need a protected staging location on the same filesystem. Windows destinations need persistent access-control lists.

Set `--max-staging-bytes BYTES` on `inspect`, `decrypt`, or `identity recover --file` for an additional per-operation limit. Plaintext export counts original content bytes. Encrypted archive recovery also counts framing and signatures.

| Exit code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Other failure, including I/O errors |
| 2 | Invalid command syntax |
| 3 | No matching file key |
| 4 | The signed audience excludes the active identity |
| 5 | The file needs sender review |

Run `mooseoft COMMAND --help` for command options or `mooseoft about` for the build and library details.

[Paper recovery](recovery.md) · [Company recovery](company-recovery.md) · [All guides](../README.md)
