# Mooseoft Encrypter desktop design

Design for the person who needs to get a signed contract to a colleague before a meeting. They know which document they mean, whom they trust and where they want to save it. Those are the decisions Mooseoft should ask them to make. On the way back, they should be able to tell who signed the document and whether the copy they are about to save is encrypted.

This is the design for the Rust GPUI client on macOS, Windows and Linux. Start with the signed, offline file workflows available in the shared Rust core. Bring live delivery, device linking and automatic backups into the interface as their services become available. [Current capabilities](README.md) · [Desktop implementation](ARCHITECTURE.md#components)

## What makes it look like Mooseoft

Pair the Mooseoft antler mark with the full name **Mooseoft Encrypter** in the sidebar. Use light copper on pine and the website’s copper on paper. Use DM Sans for the wordmark and interface. The password generator’s legible rows and explicit selection work well for contacts. The desktop client uses a split window with a persistent sidebar, a document workspace and a native destination picker. [Interactive password generator](https://mooseoft.com/essays/generate-passwords/) · [Mooseoft homepage](https://mooseoft.com/)

### Desktop palette

| Role | Colors | Use |
| --- | --- | --- |
| Window | Canvas `#F9F8F4`, paper `#FFFEFD`, divider `#DCDED6` | Separate the sidebar, scrolling document and action bar. Group related controls with a single outline. |
| Text | Ink `#242B28`, secondary `#56625B` | Use ink for names, actions and findings. Reserve secondary text for paths, sizes and instructions. |
| Navigation | Pine `#223A32`, selected row `#3B584B` | Keep navigation and the active identity in the same position throughout a task. |
| Action | Burnt orange `#A94316`, peach `#FFEAD4` | Use orange for the action that finishes a task. Use peach for the document tile. |
| Selection and trust | Sage `#E4EDE5`, green `#345B41`, amber `#FFEFD7`, red `#962D20` | Pair selection with a check. Pair every trust result with an icon and a written finding. Keep keyboard focus distinct in blue. |

Use the bundled DM Sans for controls, names and prose. Give document titles a 29 px heading. Use compact 32 px buttons and put key equivalents at the trailing edge of file actions. Give Protect, Share and Open their own drop targets. A separate outlined drop area accepts files before a task is chosen. Keep verification and recovery screens quiet so names, warnings and backup words are easy to read.

## Window and navigation

The sidebar opens **File desk**, **Contacts** and **Advanced**. The account control at its foot opens **Identity & recovery**. It shows the active local identity even while the document scrolls. A narrow window reduces the sidebar to icons with tooltips. On macOS, the native window controls sit above the sidebar.

The file desk accepts a dropped file or a selection from the system picker. A document starts as a personal copy. A protected `.moose` file goes to sender checking. The three file actions are also reachable from the File menu and the keyboard. Use Command on macOS and Control on Windows and Linux.

| Action | Shortcut |
| --- | --- |
| Protect a file | Cmd/Ctrl+N |
| Share with colleagues | Cmd/Ctrl+Shift+N |
| Open a protected file | Cmd/Ctrl+O |

### Working with a file

Keep the source filename, size and path together. Before saving, the user can switch **Copy for** between **Only me** and **Colleagues** while keeping the selected document. A personal copy grants access only to the active identity, even when the sharing draft has selected recipients. Show contacts in a searchable list with a checkbox, name and trust status. Keep **Include me** explicit on a shared copy.

Keep the primary file action and Cancel at the bottom of the window while the document scrolls. For sender review, place all warnings before the export decision. Use the system Save dialog to choose the destination. The initial window is 1010 × 730 logical pixels. Allow scrolling and wrapping down to the minimum window size, including when a long path or several warnings need more space.

## Everyday workflows

### Set up this computer

1. Look for an existing local Mooseoft identity first, including one created by the CLI. With one identity, show its name and use its configured unlock method. With several, offer a chooser with the name and fingerprint for disambiguation. Show the selected identity again when preparing a file. If the device store is locked or unavailable, explain how to unlock it and offer **Try again**.
2. On a new installation offer **Set up Mooseoft** and **Lost all your devices?**. Setup asks for the name colleagues will see. Place the 24 numbered recovery words and full public fingerprint in a dedicated local view. “Write these words on paper in order. Anyone who has them can use your identity and open your protected files.” If printing is offered, explain that a shared printer can retain the page.
3. Ask for the words at two named positions from the paper backup, then finish setup. Read the word numbers in order with assistive technology. Keep the phrase out of the clipboard by default, logs, notifications and ordinary settings. Routine file work uses the OS-protected store or the passphrase for an existing local vault.

### Protect and share

**Protect.** Choose or drop files and folders. A collection shows its file count and total size and lets the user add or remove selected items. Show the active identity under **Who can open this copy?**. **Save protected copy…** opens the system Save dialog. Offer a neutral outer name such as `parcel.moose` since the saved name is visible to anyone handling it. Save to a fresh path. After the write completes, show **Protected copy saved**, its location and **Show in folder**. Explain at selection time that the original file stays in its current location with its existing protection.

**Share.** Search verified contacts by familiar name and show the selected people together above the save action. Support multiple recipients. Explain that recipients can see who else the copy was prepared for. The checked **Include me** option gives the sender access to this same protected file. Turning it off removes that access from the summary. If a selected card expires or changes before saving, keep the draft, identify the affected person and return to it after verification. The success view names the saved copy and offers **Show in folder** so the user can attach the right file.

**Add a colleague.** In Contacts, offer **Add from card…** and **Export my contact card…**. An empty recipient picker also offers Add, with a way back to the draft. Import shows **Needs verification**. Ask the user to call the colleague on a number they already trust or meet in person, obtain the full fingerprint, then enter or paste it for comparison. Group digits and letters in fours. On a mismatch, keep the contact unverified. On a full match, let the user confirm the local name. Future picks use that name.

**Visual fingerprints.** Use the same offline identicon for an identity across its public card, the recipient picker, sender review and paper recovery. Derive the pattern, its two ink colors and a pale background independently from the full public fingerprint. Renaming a contact leaves its icon recognizable. Keep both inks legible against every background. In contact verification, show the card and owner icons together once the independent fingerprint is complete. Compare all 64 hexadecimal digits for the written match result. Keep the existing device-record checks when a single identity has conflicting cards.

**Update a contact.** An expired card shows **Ask for a fresh card** and blocks new encryption to that contact. A conflicting card shows **Sending paused**. In the comparison view ask the owner to supply the full fingerprint, recovery generation and membership head from their identity details over the independent channel. Label the latter two values **Recovery generation** and **Device record**, with the underlying terms in Details. Resume only after the core accepts that exact choice. Keep previously received files available for sender review. [Contact and file behavior](README.md#share-a-signed-file)

### Open a protected file

Start with **Checking file…**. The Rust core checks the complete package in private staging and determines who can export it. Then show the suggested original filename, the sender result and the proposed action. **Save unencrypted copy…** deliberately uses the word “unencrypted” at the moment the user chooses a destination. Treat the embedded filename as a suggestion for the save dialog. For a collection, show the file count, total size, and expandable contents. **Save unencrypted folder…** publishes the tree to a new folder named by the recipient. Open the containing folder only on request.

| Core result | Show the user | Available action |
| --- | --- | --- |
| Valid file, verified sender, no warnings | **Verified sender · Morgan Lee** using the locally verified name. Label a retained sender copy **Your retained copy**. | Save unencrypted copy… |
| Valid signature, unfamiliar identity | **Sender unverified.** “The signature is valid. You haven’t verified who it belongs to.” Show the fingerprint. | Verify a contact, or review this file once. |
| Verified identity, stale or uncertain device evidence | **Signing device needs review.** Explain which contact is known and what Mooseoft could establish about the device. | Review the warning before saving. |
| Conflicting identity records | **Identity records disagree.** Show all applicable warnings. | Resolve with the owner. Offer a one-time export only when the core permits it. |
| No matching key or no eligible signed role | **This identity can’t open this file.** Show the active identity. | Choose another installed identity or ask the sender for a new copy. |
| Integrity, signature or required proof failed | **File check failed.** “Ask the sender for another protected copy.” | Close or choose another file. |

For review, put every applicable warning above the actions. Give **Go back** initial focus. Require a deliberate **Save this file once…** before the Save dialog and state that this creates an unencrypted copy. That decision applies to this file alone. Keep the technical evidence under **Details**. An invalid signed file ends at the blocked result. **Advanced → Plain age file** is an explicit, separate entry for age interoperability. It accepts supported age recipients or keys and labels the result **Sender identity unavailable**. [Signed-file trust and export rules](ARCHITECTURE.md#opening-and-export)

### Recover after losing every device

**Lost all your devices?** opens **Recover with 24 words**. Explain what to gather before asking for a secret. The paper restores the identity. To recover a document the owner also needs a surviving protected copy, for example on a USB drive. Enter the words locally in numbered order. Identify an invalid position inline, then show the derived fingerprint for comparison with the paper before enrolling the replacement.

After restoring the identity, offer **Recover a file…** and **Finish without files**. Make **Save a protected copy for this device…** the usual recovery action. It preserves the original sender's signed package and prepares a copy the replacement can open with everyday credentials. The alternative **Save an unencrypted copy…** exposes the original file at the chosen destination. Apply the same sender review to both. If the address book is gone, an eligible owner can still review a surviving file. If file recovery fails after enrollment, say **Identity restored. File recovery needs attention.** Retry the file step independently. [Recovery workflows](README.md#recover-from-paper)

For someone who finds an archive later, the identity menu also offers **Recover a file with paper words…**. Let them prepare a copy for their restored identity or make a one-time unencrypted export with the paper and ciphertext alone. Keep this deliberate recovery entry separate from an ordinary file-open error.

## When live delivery, linking and backups arrive

| Task | Interaction and language |
| --- | --- |
| Send or receive | The Send picker groups **Contacts** and **My devices**. Show the chosen recipient or particular device before sending. Keep **Waiting for recipient** local to the outbox and explain that both devices need to be online together. An incoming offer shows the verified offering contact and size, with **Accept** and **Decline**. Let the user pause receiving. Opening the received file runs its own sender check. |
| Track a transfer | Show **Waiting for connection**, **Transferring**, then **Bytes sent** as the job advances. Allow cancellation and resume interrupted jobs where available. Show **Receiver confirmed** only after the receiving device reports a completed write through a verified receipt. This status says nothing about whether a person has read the document. Label a saved sender archive **Your retained copy** in Sent. |
| Link or remove a device | Add **Link this device** to setup. The owner checks matching pairing details on both devices, by QR or the accessible camera-free method. On the approving device name the new machine and explain “This device can open earlier files it obtains and approve other devices.” Require fresh OS authentication for this grant. Show **Pending** until enrollment completes. Removal explains that senders need the updated record for future files and that the removed device may still hold earlier keys and files. |
| Back up protected copies | Let the owner choose the files and target drive or folder. Count a copy after verifying it at the destination. For a disconnected drive, show e.g. **8 of 10 backed up · Reconnect Finance USB**. Restore lists the files actually found and opened. Identify missing files by name only when a verified inventory supports that claim. |

## Interaction and acceptance

- **Progress and retry.** Use a phase such as **Checking file…** until a reliable total exists. Show bytes completed when measurable. Keep inputs and recipient choices through recoverable failures. If a name already exists, offer **Choose another name…**. If the volume fills, offer **Choose another location…**. Check temporary and destination space automatically. When space runs low, identify the affected drive and show the amount needed and available. Announce success only after the destination write commits.
- **Keyboard and assistive technology.** Cmd+O on macOS and Ctrl+O on Windows/Linux open a protected file. Tab follows the visible task order, arrow keys move through contact rows, Space selects, and Escape dismisses a picker and returns focus to its opener. Each field has a persistent label. Expose row selection, checkbox state and sender outcome to the platform accessibility tree. Announce phase changes and errors once. Move focus to the result heading when a job finishes.
- **Visual checks.** Target at least 4.5:1 contrast for body and button text and 3:1 for required control edges and focus indicators. Check the lightest area beneath each gradient label. Respect system high-contrast colors and reduced motion. Review the compact window at 200% text size with long filenames, duplicate contact names and multiple concurrent warnings.
- **First desktop usability test.** Give ten representative business users a contract, a colleague's card, an independent way to verify it and an empty destination folder. Without coaching, at least nine should protect and reopen their own file, prepare the colleague’s copy and identify exactly what to attach. Give them a file with an unfamiliar signer and ask who signed it before they decide whether to save it. Any path that exports a damaged or ineligible file is a release blocker.
- **Cross-platform and recovery checks.** Open a CLI-created fixture on each desktop OS, review with keyboard and screen reader, and compare the saved bytes with the original. Repeat on a clean profile with just the paper and ciphertext, and test identity-only restoration separately. When live features land, repeat with a send to a colleague, a send to one's phone, a replacement device opening an older file, and a recipient who is offline. Ask participants which device has the file at each stage. [Cross-platform verification](ARCHITECTURE.md#verification)
