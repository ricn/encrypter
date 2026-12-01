# Mooseoft Encrypter desktop design

Design for the person who needs to get a signed contract to a colleague before a meeting. They know which document they mean, whom they trust and where they want to save it. Those are the decisions Mooseoft should ask them to make. On the way back, they should be able to tell who signed the document and whether the copy they are about to save is encrypted.

This is the design for the Rust GPUI client on macOS, Windows and Linux. Start with the signed, offline file workflows available in the shared Rust core. Bring live delivery, device linking and automatic backups into the interface as their services become available. [Current capabilities](README.md) · [Desktop scope and release milestones](ARCHITECTURE.md#9-build-order-release-criteria-and-recovery-vector)

## What makes it look like Mooseoft

Use the **working generator embedded in the essay** as the closest reference. Its orange title strip frames a quiet paper-colored workspace. A toolbar sits directly above the list it controls. Selected rows turn peach. Labels sit above their fields. A pale footer gathers Cancel and the orange action that finishes the task. This arrangement works equally well when the selected item is a contract or a colleague. [Interactive password generator](https://mooseoft.com/essays/generate-passwords/) · [Generator styles](https://mooseoft.com/password-generator/styles.css)

From the homepage preview, carry over the small moose mark, dashed file drop area and neatly aligned filename and size. Give the app one real OS window frame with native move, resize and close behavior. Put the orange strip immediately below it as the current task heading. Use the moose on Home and a small outline task icon on subsequent screens. The file workflows use device unlock and verified contacts. [Mooseoft homepage and app preview](https://mooseoft.com/)

### Desktop palette

| Role | Values | Use |
| --- | --- | --- |
| Workspace and ink | Paper `#FFFEFD`, warm edge `#FAF7F3`, ink `#211612`, muted `#645A53` | Body text on paper. Use muted text for sizes, paths and help. |
| Structure | Divider `#EDD9C8`, control outline `#89796C`, footer `#F8F4EF` | Thin dividers for grouping. Use the stronger outline where an input or button needs a visible boundary. |
| Title strip | `#BE5100` to `#AB4000`, top highlight `#FFC18B` | Set the white title on the darker gradient. Keep the bright highlight to a one-pixel edge. |
| Primary action | `#CF4B00` to `#BD3700`, white label | One filled action in the current task. Use warm white with a visible border for alternatives. Darken on hover and press. |
| Selection and focus | Selected fill `#FFEAD4`, hover `#FFF2E5`, focus `#1B64B0` | A check or selection marker identifies the chosen row. A separate 3 px ring with a 2 px gap follows keyboard focus. |
| Outcomes | Green `#345B41` on `#EDF5ED`, amber `#6E4B10` on `#FFF3D4`, red `#A12619` on `#FFF0E9` | Pair a check with a verified result, a warning triangle with a decision, and a stop icon with a blocked action. Always include the finding in words. |

Use locally bundled **DM Sans** with the platform UI font as fallback. At default scale, set task headings at 24/29 px bold, section headings at 20/25 bold, body at 16/24, and labels and table rows at 14/20. Use tabular numerals for sizes and progress. Reserve system monospace for exact identifiers. A person's name, filename and recovery word should be just as legible as ordinary prose.

Work in logical pixels. Use 8 px between related controls, 16 px between fields and 24 px between sections. Start with 40 px fields, 36 px rows and 42 px footer buttons. Use 7–9 px corner radii, thin outlines and one subtle inset highlight on controls. Use the generator's rounded line icons at 16–20 px beside text. The title strip, form and footer should read as one utility window.

## Window and navigation

Home has two jobs. **Protect a file** makes a copy for the active identity. **Prepare a file to share** makes a copy for named contacts that the user can deliver by email, USB or their usual channel. Give each a one-line description and give Protect the filled button. Keep **Open protected file…** visible as a quieter action. When live delivery ships, the second home action becomes **Send a file** and keeps **Save a copy to share…** as an offline option.

Use a compact navigation row for **Home** and **Contacts**, with the active identity at the trailing edge. Its menu opens identity details, recovery and settings. Put plain age tools under **Advanced**. Add **Transfers** when the app can deliver files, and **Devices** under Settings when enrollment is available. The OS File menu exposes the same file actions. A file opened from Finder, Explorer or a Linux file manager goes straight to the protected-file check. If setup or unlock intervenes, return to that file.

Aim for a 900 × 640 initial window, with a centered task column up to 760 px wide. Keep labels and fields together. When two columns no longer fit, stack them in reading order. At narrow widths put the file size beneath its name, wrap recipient rows and allow the footer to grow. At large text sizes the entire task, including its actions, must remain reachable by scrolling. Nothing requires dragging or maximizing the window.

### A representative task

This is the sharing screen just before a native Save dialog. The bracketed items are controls. The person can answer “Which file?”, “Who can open it?” and “What happens next?” from this one view.

```text
Prepare a file to share

File
Quarterly forecast.pdf                           1.2 MB   [Change…]

Who can open this copy?                              [Add contact…]
✓  Morgan Lee                                      Verified contact
☑  Include me so I can open this copy later

Save the protected copy, then send it to Morgan yourself.

                                  [Cancel]    [Save protected copy…]
```

In the empty file row, offer **Choose file…** inside a dashed drop area. Once selected, the filename and size take its place. Keep the extension visible if the name is shortened and expose the full name and path on focus or in Details. The first desktop workflow handles one file per operation. If several are dropped, offer a choice of file before proceeding.

## Everyday workflows

### Set up this computer

1. Look for an existing local Mooseoft identity first, including one created by the CLI. With one identity, show its name and use its configured unlock method. With several, offer a chooser with the name and fingerprint for disambiguation. Show the selected identity again when preparing a file. If the device store is locked or unavailable, explain how to unlock it and offer **Try again**.
2. On a new installation offer **Set up Mooseoft** and **Lost all your devices?**. Setup asks for the name colleagues will see. Place the 24 numbered recovery words and full public fingerprint in a dedicated local view. “Write these words on paper in order. Anyone who has them can use your identity and open your protected files.” If printing is offered, explain that a shared printer can retain the page.
3. Ask for the words at two named positions from the paper backup, then finish setup. Read the word numbers in order with assistive technology. Keep the phrase out of the clipboard by default, logs, notifications and ordinary settings. Routine file work uses the OS-protected store or the passphrase for an existing local vault.

### Protect and share

**Protect.** Choose or drop a file. Show the active identity under **Who can open this copy?**. **Save protected copy…** opens the system Save dialog. Offer a neutral outer name such as `parcel.moose.age` since the saved name is visible to anyone handling it. Save to a fresh path. After the write completes, show **Protected copy saved**, its location and **Show in folder**. Explain at selection time that the original file stays in its current location with its existing protection.

**Share.** Search verified contacts by familiar name and show the selected people together above the save action. Support multiple recipients. Explain that recipients can see who else the copy was prepared for. The checked **Include me** option gives the sender access to this same protected file. Turning it off removes that access from the summary. If a selected card expires or changes before saving, keep the draft, identify the affected person and return to it after verification. The success view names the saved copy and offers **Show in folder** so the user can attach the right file.

**Add a colleague.** In Contacts, offer **Add from card…** and **Export my contact card…**. An empty recipient picker also offers Add, with a way back to the draft. Import shows **Needs verification**. Ask the user to call the colleague on a number they already trust or meet in person, obtain the full fingerprint, then enter or paste it for comparison. Group digits and letters in fours. On a mismatch, keep the contact unverified. On a full match, let the user confirm the local name. Future picks use that name.

**Update a contact.** An expired card shows **Ask for a fresh card** and blocks new encryption to that contact. A conflicting card shows **Sending paused**. In the comparison view ask the owner to supply the full fingerprint, recovery generation and membership head from their identity details over the independent channel. Label the latter two values **Recovery generation** and **Device record**, with the underlying terms in Details. Resume only after the core accepts that exact choice. Keep previously received files available for sender review. [Contact and file behavior](README.md#share-a-signed-file)

### Open a protected file

Start with **Checking file…**. The Rust core checks the complete package in private staging and determines who can export it. Then show the suggested original filename, the sender result and the proposed action. **Save unencrypted copy…** deliberately uses the word “unencrypted” at the moment the user chooses a destination. Treat the embedded filename as a suggestion for the save dialog. Open the containing folder only on request.

| Core result | Show the user | Available action |
| --- | --- | --- |
| Valid file, verified sender, no warnings | **Verified sender · Morgan Lee** using the locally verified name. Label a retained sender copy **Your retained copy**. | Save unencrypted copy… |
| Valid signature, unfamiliar identity | **Sender unverified.** “The signature is valid. You haven’t verified who it belongs to.” Show the fingerprint. | Verify a contact, or review this file once. |
| Verified identity, stale or uncertain device evidence | **Signing device needs review.** Explain which contact is known and what Mooseoft could establish about the device. | Review the warning before saving. |
| Conflicting identity records | **Identity records disagree.** Show all applicable warnings. | Resolve with the owner. Offer a one-time export only when the core permits it. |
| No matching key or no eligible signed role | **This identity can’t open this file.** Show the active identity. | Choose another installed identity or ask the sender for a new copy. |
| Integrity, signature or required proof failed | **File check failed.** “Ask the sender for another protected copy.” | Close or choose another file. |

For review, put every applicable warning above the actions. Give **Go back** initial focus. Require a deliberate **Save this file once…** before the Save dialog and state that this creates an unencrypted copy. That decision applies to this file alone. Keep the technical evidence under **Details**. An invalid signed file ends at the blocked result. **Advanced → Plain age file** is an explicit, separate entry for age interoperability. It accepts supported age recipients or keys and labels the result **Sender identity unavailable**. [Signed-file trust and export rules](ARCHITECTURE.md#normative-signed-file-trust-outcomes)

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

- **Progress and retry.** Use a phase such as **Checking file…** until a reliable total exists. Show bytes completed when measurable. Keep inputs and recipient choices through recoverable failures. If a name already exists, offer **Choose another name…**. If the volume fills, offer **Choose another location…**. A staging-limit failure needs its own explanation and an explicit temporary-space limit adjustment in Advanced. Announce success only after the destination write commits.
- **Keyboard and assistive technology.** Cmd+O on macOS and Ctrl+O on Windows/Linux open a protected file. Tab follows the visible task order, arrow keys move through contact rows, Space selects, and Escape dismisses a picker and returns focus to its opener. Each field has a persistent label. Expose row selection, checkbox state and sender outcome to the platform accessibility tree. Announce phase changes and errors once. Move focus to the result heading when a job finishes.
- **Visual checks.** Target at least 4.5:1 contrast for body and button text and 3:1 for required control edges and focus indicators. Check the lightest area beneath each gradient label. Respect system high-contrast colors and reduced motion. Review the compact window at 200% text size with long filenames, duplicate contact names and multiple concurrent warnings.
- **First desktop usability test.** Give ten representative business users a contract, a colleague's card, an independent way to verify it and an empty destination folder. Without coaching, at least nine should protect and reopen their own file, prepare the colleague’s copy and identify exactly what to attach. Give them a file with an unfamiliar signer and ask who signed it before they decide whether to save it. Any path that exports a damaged or ineligible file is a release blocker.
- **Cross-platform and recovery checks.** Open a CLI-created fixture on each desktop OS, review with keyboard and screen reader, and compare the saved bytes with the original. Repeat on a clean profile with just the paper and ciphertext, and test identity-only restoration separately. When live features land, repeat with a send to a colleague, a send to one's phone, a replacement device opening an older file, and a recipient who is offline. Ask participants which device has the file at each stage. [Product acceptance scenarios](ARCHITECTURE.md#what-the-first-release-must-feel-like)
