# Desktop app

Use the File desk to make a signed, encrypted copy or check an archive someone sent you. The desktop app can use an identity you already created with the CLI.

## Build and launch

[Choose and verify your download](../release-candidates.md#choose-a-download) before installing it. The [installer guide](../release-candidates.md#install-update-or-remove-desktop) covers the macOS disk image, Windows Setup, Debian, Fedora and Arch packages, including Omarchy. The CLI has its own ZIP. Releases through v0.1.3 have portable ZIPs only.

From a checkout of the repository, install Rust through rustup and a native C/C++ toolchain for AWS-LC. Run this from the repository root. Cargo uses the project's pinned Rust version.

```sh
cargo run --locked --release -p mooseoft-desktop
```

On Linux the app uses X11 or Wayland with Vulkan. File dialogs use the desktop portal. The Rust workflow lists the packages used to build the app on Ubuntu. [Linux build dependencies](../../.github/workflows/rust.yml)

For a Linux ZIP, keep the extracted executable in a folder you control and run `./mooseoft-desktop`. The first graphical launch registers **Mooseoft Encrypter** in your applications menu so GNOME can show its dock icon. The launcher points to that executable. An existing user or system launcher takes precedence.

To move a portable copy or switch to a Linux package, remove only the ZIP-generated `applications/com.mooseoft.encrypter.desktop` if it still points at your old executable. For another portable copy, launch the executable from its new folder. To uninstall a portable copy, remove the executable, the generated launcher and `icons/hicolor/256x256/apps/com.mooseoft.encrypter.png`. Both desktop files are relative to `$XDG_DATA_HOME`, which defaults to `~/.local/share`. These files are separate from your identity folder.

On macOS you can also build a local Finder app with **Open With** support for `.moose` files. The bundle includes the project, font, and icon licenses in `Contents/Resources`.

```sh
apps/desktop/bundle-macos.sh
open "target/release/Mooseoft Encrypter.app"
```

## Try a round trip

1. Find a private place and have pen and paper ready. Choose **Create identity** and enter the name you want recipients to see. For everyday use, choose the system credential store or a **Passphrase vault**. The vault passphrase unlocks keys on this computer.
2. Write down the 24 numbered recovery words and the public fingerprint. Confirm the two requested words. Anyone with the words can restore your identity and read files addressed to its recovery key. Keep the paper private and back up your encrypted files separately. The words can’t recreate a lost file. [Identities and storage](identities-and-contacts.md)
3. Under **Encrypt your first file**, choose **Try Practice.txt** for a built-in offline example, **Choose my own file…** to select a document, or **Skip** to go to **File desk**. You can also go straight to **Contacts**. You don’t need any contacts to try the example.
4. Under **Who can decrypt this copy?**, check your identity and any required company recovery contact. Everyone listed can open the copy. Choose **Save encrypted copy…** and give it a new filename such as `parcel.moose`. If you chose your own file, the original stays readable. Desktop reads the built-in example from memory.
5. To [test your paper backup](recovery.md#test-your-backup), choose **Test my recovery copy** on the receipt. Enter all 24 words privately and choose **Check file and sender**. To use your everyday device keys instead, choose **Done** and drop `parcel.moose` onto **Decrypt**.
6. Read the sender report. After a successful paper test you can **Finish without saving**. To compare the contents, choose **Save unencrypted copy…** and save under a new name. The practice file contains one line, `This is my practice file.`, followed by a newline.

If you already have an identity, you can select it at the foot of the sidebar. In **File desk**, drop a [sample document](../../testdata/packages/message.txt) or your own file onto **Encrypt**, then follow steps 4 to 6. If you selected a file or folder before setup, Desktop takes you back to that selection automatically.

Desktop uses temporary space to verify the whole archive before saving. For most files, leave **File options** closed and choose **Check file and sender**. Desktop checks available space automatically.

To cap temporary storage, open **File options** and enter a whole number in **Staging limit (bytes)**. For example, enter `1048576` for 1 MiB. **Decrypt** counts file contents or the complete collection stream. **Recover encrypted copy** also counts the original framing and signatures. Closing **File options** shows the active limit beside the button. The limit stays in effect through identity setup for the selected file. Clear the field to remove the cap. A new operation starts with a blank limit.

If the entry is invalid or the archive exceeds the cap, Desktop opens **File options** for correction. No sender review or save dialog opens. For a file, raise or clear the limit and check again. If Desktop already read from a pipe, restart the pipeline with a higher or blank limit. You can correct an invalid number or vault passphrase in the same window before Desktop reads the pipe.

## Compare a fingerprint

When you make a paper backup, write down the **Public fingerprint** in order from group 1 through 16. During recovery, compare each group of the **Recovered fingerprint** with your paper before you confirm. Stop if any group differs.

Click a group to mark your place, or press **Tab** to reach the grid and **Enter** to mark the focused group. Use **Left Arrow** and **Right Arrow** to move across rows. Click the marked group again or press **Enter** to clear it. **Copy** copies all 64 digits without group numbers or spaces.

The fingerprint stays the same when you replace a device. To verify a contact, compare the full current **Device code** with the owner. The two grids keep separate highlights.

## Share with a colleague

### If you’re receiving a file or folder

1. Before the sender encrypts it, open **Contacts → Receive a file**. Create your identity if you’re new, or choose the identity you’ll use to decrypt the copy.
2. Check the name and fingerprint, then choose **Export my card…**. Send the public `.contact` file to the sender. Keep your recovery words, vault passphrase and profile private.
3. Confirm your full **Device code** separately, in person or on a call to a number you both already trust. Never send the code alongside the card. Read all 16 numbered groups in order. Click a group to keep your place and use **Left Arrow** and **Right Arrow** to move the highlight. Click the highlighted group to clear it.

**Already have a `.moose` file?** Open it directly in **Decrypt** with the identity the sender included. You can also choose **Recovery words** for one-time access with that identity’s paper backup. Creating another identity with the same name cannot give it access. If the sender left you out, send your card, confirm the code separately and ask for a new copy.

### If you’re sending

1. In **File desk → Share**, choose the files or folders. Ask the recipient to follow **Receive a file** above. Use **Import recipient card…** or **Manage contacts… → Add from card…** to choose their public card.
2. Ask the recipient for the current device code over the independent channel. Type four digits per box or use **Paste code** if you received the code that way. If a box is highlighted, ask them to repeat that group and click the box to replace it. Stop if the codes differ. When all 64 digits match, choose **Verify contact**.
3. Choose **Return to sharing draft** and select the verified recipient. Review **Include me** to decide whether you can decrypt this copy later. Check any required company access. Choose **Save encrypted copy…** and deliver the resulting `.moose` file.

For a folder or several selected items, Mooseoft creates a single collection. The recipient can choose **Show contents** before **Save unencrypted folder…**. Selecting one folder restores its children directly into the new destination. A mixed selection restores each selected item under its own name. Hidden files and empty folders are included. Links, special files, and conflicting names stop the operation.

### Recognizing the sender

The sender can share their own card through **Contacts → Receive a file → Export my card…**. The recipient can then import it in **Contacts → Add from card…** and verify the sender’s current device code separately. This helps recognize the signature. Even a verified sender can send a file that’s unsafe to open.

**Decrypt** asks for a decision before saving a valid copy from an unfamiliar sender. Choose **Go back** to leave without saving, then verify the sender and check the archive again. Failed integrity checks or a missing signed recipient role always block export.

### Renewing a contact

**Share** shows the next deadline in UTC for each verified contact. If sharing is paused, use the action beside the person’s name and fingerprint. For a card update, ask the owner to export a new card and choose **Import a fresh card…**. For a device check, confirm all 16 groups over a separate trusted channel. If both are due, import the card first. A managed custodian’s renewal goes through IT.

Choose **Return to sharing draft**. Your files, other recipients and **Include me** choice stay in place. Select the renewed contact again and check the recipient list before saving.

## Launcher options

Pass an archive path to open it directly. With `cargo run`, put launcher arguments after `--`.

```sh
cargo run --locked --release -p mooseoft-desktop -- parcel.moose
```

Both clients accept `--home DIR`, `MOOSEOFT_HOME`, and `--identity FULL_FINGERPRINT`. The desktop launcher also accepts `-` as input and `--stdout` for file output. The window handles secrets and sender review. With `--stdout`, status 0 means the complete result was written and flushed. Closing the window early returns failure. Encrypted archive recovery saves to a new file.

Open **About** in the sidebar for the build number, revision, compiler, target, and library versions. **Copy build details** includes the full checksums of the listed third-party packages.

[Paper recovery](recovery.md) · [Company recovery](company-recovery.md) · [All guides](../README.md)
