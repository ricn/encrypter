# Open a guest attachment in a local test

**There is no public guest reader.** Guest sharing is [on hold for release](../guest-release.md). Use synthetic files and the [locally built reader](../../infra/reader/README.md#run-the-local-reader) only. The public download demonstration cannot open attachments.

## Before entering a key

Keep the encrypted attachment and the guest key in separate trusted conversations. Anyone with both can open the file repeatedly and forward it. The sender may also have included their own identity or a required company custodian. The sender cannot recall an existing pair.

1. Save the encrypted attachment to this device. On a phone, save it from mail to Files or Downloads first. Keep the original encrypted attachment until you have checked the result.
2. Confirm the test address independently with the facilitator. On the machine running the test server, open [http://127.0.0.1:8765/](http://127.0.0.1:8765/). That address always refers to the device using it. Never follow a link that includes a filename, reference or key.
3. Wait for **Ready to open files offline**. You can disconnect and keep using this tab. The reader needs no account or installed app. It processes the file and key on your device. Loading a reader can reveal ordinary request details to its host. A substituted page could capture both parts, even if it looks familiar.

## Check the file and sender

Choose or drop a single guest attachment up to 33 MiB. The original can be one regular file up to 32 MiB. Many mail services refuse attachments that large, so the sender may need another way to deliver it. For an ordinary signed archive, ask for a guest copy or use the native app with the included identity.

Match the four-character reference in the two messages. If they differ, ask the sender for the matching pair. A match cannot verify the sender or the reader address. Never enter a passphrase or recovery words here.

- **QR on your phone** — Open the image on your phone. In the computer’s reader choose **Scan QR** and allow camera access. Hold one code steady with its white border visible. The image contains your secret key. Scanning happens on this device and stops before the file check, after 30 seconds or when you choose **Cancel scan**. If the button is missing, permission is denied or the code won’t scan, ask for the text key through the same private conversation.
- **Text key** — Copy only the line beginning with `MG1-` from the private message. Paste or type the complete uppercase key and choose **Check file**. Keep the group separators or omit all separators after the prefix. Spaces and line breaks are rejected.

Review the original name, size and signing name. **Signature valid · Sender identity unconfirmed** means the file verified under the included signing credentials. Anyone can choose a name. Contact the sender independently about an unexpected file or name. Even a verified document can be unsafe.

**Go back** has initial focus and discards the review. **Cancel** stops a check before handoff. If the key fails, check that the messages match and enter it again. If verification keeps failing, request a fresh pair. No override is available.

## Find the recovered file

Choose **Download decrypted file** only when ready to save an unencrypted copy. Use a private destination. Your browser may change the name, replace another file, sync the download or leave a partial file after an interruption. **Download requested** means the browser received the request. Check the completed file in the browser’s downloads before opening it.

Close the tab after use. This discards the review. Downloads, message and clipboard history, backups and copies made by the browser or operating system may remain. To retry, check the file and key again.

See the [tested browsers and limitations](../guest-release.md#tested-configurations) before planning a session.
