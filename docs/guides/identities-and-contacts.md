# Identities and contacts

An identity belongs to a person or custodian. Both clients use the same local profile. Creating an identity in the desktop app lets you use it in the CLI on that computer.

## What to keep

| Item | Purpose |
| --- | --- |
| 24 recovery words and public fingerprint | The words restore the identity and can open archives addressed to its paper key. Record them in order and keep the paper private. The public fingerprint lets you check that you restored the right identity. |
| Device credentials | Sign and open files in everyday use. The default store is macOS Keychain, Windows user-scoped DPAPI, or Linux Secret Service. An optional passphrase vault protects the device credentials with scrypt and AES-256-GCM. Choose a strong passphrase. It unlocks this installation. |
| Encrypted files | Keep an independent backup of the archives you want to recover. The words recreate keys. Recovery also needs the ciphertext. |
| Public contact card and device code | Share your card so someone can encrypt for you or recognize your signature. Give them the current device code through an independently trusted channel. |

## Verify or renew a contact

The **fingerprint** identifies the person's root identity and survives a device replacement. The **device code** identifies the exact signed device record, including that root and the device keys. Both are public. Use the full device code for verification.

Each person exports a public card. After importing the other person's card, ask the owner for the device code in **Identities** or `mooseoft identity show`. Meet in person or call a number you already trust. Enter the code in **Contacts** or at the `mooseoft contact verify NAME` prompt. You may give the contact a local name. The CLI also accepts full fingerprints when selecting recipients. Fingerprint-shaped names are reserved.

Sharing requires both an in-date card and independent confirmation of the current device within the last 30 days. Desktop shows which deadline comes first in **Contacts** and **Share**. When the card expires, ask for a newly exported card. Importing it leaves the device confirmation deadline unchanged. When confirmation expires, check the full current code with the owner again. If a changed or conflicting device pauses sharing, import the current card and confirm the owner’s current device code. [Lost devices and exposed words](recovery.md)

## Choose a profile

Open the account control at the foot of the desktop sidebar to see the available identities, fingerprints, and device records. In the CLI, run `mooseoft identity list` and select a profile with `mooseoft --identity FULL_FINGERPRINT identity show`. The latter also shows the full profile path and recovery generation.

| System | Default profile directory |
| --- | --- |
| macOS and Linux | `~/.mooseoft/encrypter/` |
| Windows | `%LOCALAPPDATA%\Mooseoft\Encrypter\data\` |

To keep a trial separate, point either client at a fresh directory with `--home DIR` or set `MOOSEOFT_HOME`. The flag takes precedence. Choose a directory you control. The clients check the profile path for unsafe write permissions and links, including Windows junctions. Profiles using native credentials also need access to the original system’s credential store.

## Upgrading an earlier installation

On macOS and Linux, the first use of the default profile directory copies existing profiles and contact pins once if the new directory is absent. An existing empty directory stays empty. The previous location remains a backup from the time of migration. Explicit directory overrides select their location directly.

If an enrollment was interrupted in the previous directory, both clients check for unfinished cleanup there, even after an earlier upgrade. If the credential store is locked, unlock Keychain or Secret Service and reopen the default profile directory to retry.

| System | Previous default |
| --- | --- |
| macOS | `~/Library/Application Support/com.Mooseoft.Encrypter/` |
| Linux | `$XDG_DATA_HOME/encrypter/`, usually `~/.local/share/encrypter/` |

The signed Mooseoft v1 format is the first supported archive format. For an experimental archive, keep the matching build and profile to open it. To start fresh with the current clients, choose a new profile directory and create an identity or restore from the 24 words. Check the current fingerprint and verify fresh contact cards. Restore requires a new profile path for that identity. [Recovery guide](recovery.md)

[Desktop app](desktop.md) · [Command-line client](cli.md) · [All guides](../README.md)
