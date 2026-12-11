# Desktop design

The desktop app serves someone sending a signed document to a colleague. They should be able to answer three questions from the interface. Which files did I select? Who can open the archive? Who signed the copy I received?

This guide is for contributors changing the Rust GPUI client on macOS, Windows, or Linux. For instructions on using the app, see the desktop guide. [Desktop guide](guides/desktop.md) · [Shared application decisions](../ARCHITECTURE.md#components)

## Visual language and layout

Pair the Mooseoft antler mark with the product name in the sidebar. Use the bundled DM Sans for controls, names, and prose. Give Encrypt, Share, and Decrypt distinct illustrations and drop targets. Use a written label and an icon for each trust result so a reader can distinguish outcomes without color.

| Role | Colors | Use |
| --- | --- | --- |
| Window | Canvas `#F9F8F4`, paper `#FFFEFD`, divider `#DCDED6` | Separate the sidebar, document workspace, and bottom action bar. |
| Text | Ink `#242B28`, secondary `#56625B` | Emphasize names, actions, and findings. Keep paths and instructions legible. |
| Navigation | Pine `#223A32`, selected row `#3B584B` | Keep navigation and the active identity in a consistent position. |
| Action | Burnt orange `#A94316`, peach `#FFEAD4` | Emphasize the action that finishes a task. |
| Trust | Sage `#E4EDE5`, green `#345B41`, amber `#FFEFD7`, red `#962D20` | Distinguish selection, warnings, and blocked operations. Give keyboard focus a separate visible outline. |

The sidebar opens **File desk**, **Contacts**, **Advanced**, and **About**. The account control at its foot opens identity and recovery. The initial window is 1010 × 730 logical pixels. The compact layout uses sidebar icons with tooltips. Allow long paths and groups of warnings to wrap or scroll while keeping the main file action and Cancel reachable.

| File action | macOS | Windows and Linux |
| --- | --- | --- |
| Encrypt | Cmd+N | Ctrl+N |
| Share | Cmd+Shift+N | Ctrl+Shift+N |
| Decrypt | Cmd+O | Ctrl+O |

## Identity and contact verification

- Look for an existing identity, including one created by the CLI. Display the active name when preparing a file. With several profiles, offer a chooser with the name and fingerprint.
- During setup, give the numbered recovery words and full public fingerprint their own view. Ask for two words from the written backup before finishing. Keep secret input out of logs, notifications, and clipboard history. Make reveal and paste deliberate actions.
- Use the public fingerprint for a recognizable identity icon across the contact list, recipient picker, and sender review. The name can change while the identity stays the same.
- For contact verification, ask for the **device code** supplied by the owner through an independent channel. Give feedback on the full 64-digit entry and show whether it matches a current device record. An expired confirmation, a retired device, or conflicting cards must be visible in the recipient picker. [Verification rules](guides/identities-and-contacts.md#verify-or-renew-a-contact)

## Encrypting and sharing

Keep the source name, size, and path together. Switching between a personal copy and a share should preserve the file selection. Display **Who can decrypt this copy?** before saving. For a share, show verified contacts, the **Include me** choice, and any required company recovery recipient. A personal copy from an enrolled profile also includes the custodian.

Use the system Save dialog and offer a neutral outer name such as `parcel.moose`. Keep selected items and recipients through recoverable failures. If a recipient changes before publication, identify the contact that needs attention. Announce success after the destination write commits, and offer **Show in folder** so the sender can attach the right file.

## Reviewing and recovering

The shared application layer determines what can be exported. Show the sender result and all applicable warnings before offering the save action. Give **Go back** initial focus on a warning prompt. Put fingerprints and signature details within reach of readers who want to inspect them. [Opening and export](../ARCHITECTURE.md#opening-and-export)

| Checked result | Interaction |
| --- | --- |
| Verified sender | Show the locally verified name and label a retained sender copy. Offer **Save unencrypted copy…** or **Save unencrypted folder…**. |
| Valid signature with unfamiliar, stale, or conflicting sender evidence | Explain which check needs attention. Offer a one-time export only when the application layer permits it. |
| Missing key or ineligible recipient | Show the active identity. The reader can choose another identity or ask the sender for a new copy. |
| Invalid signature or integrity failure | Stop the file operation and offer to choose another file. |

For a collection, let the reader inspect the contents before choosing a new destination folder. For recovery, distinguish a new encrypted copy for the restored device from an unencrypted export. If identity enrollment succeeds and archive recovery fails, let the user retry the file step independently. [Recovery procedures](guides/recovery.md)

## Acceptance checks

- **Keyboard and assistive technology.** Check task order, visible focus, accessible labels, selection state, and focus return after a picker closes. Announce errors and phase changes once. Test keyboard and screen-reader access to all warnings before export.
- **Readability.** Target at least 4.5:1 contrast for body and button text and 3:1 for required control edges and focus indicators. Check the compact window at 200% text size with long filenames, duplicate contact names, and multiple warnings. Check high contrast and reduced motion.
- **Progress and retry.** Show the phase while a total is unknown, and completed bytes when they are measurable. For a full volume or occupied destination, let the user choose a different location. Identify the affected drive and space needed when available.
- **Usability trial.** Give ten representative users a contract, a colleague's card, an independent way to verify it, and an empty destination. Aim for at least nine to protect their own copy, prepare the colleague’s archive, and identify the correct attachment without coaching. Ask them to interpret an unfamiliar signer before saving.
- **Cross-client recovery.** Open a CLI-created archive on each desktop OS and compare the saved bytes with the original. Repeat on a clean profile using only the paper and ciphertext. Exercise identity-only restoration separately. [Verification workflow](../CONTRIBUTING.md#verify-the-workspace)

Live delivery, device linking, automatic backups, and mobile clients are future design topics. The current File desk saves archives that users transfer themselves.
