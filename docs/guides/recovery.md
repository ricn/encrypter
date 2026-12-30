# Recover an identity or archive

Gather the 24 words, the public fingerprint written with them, and a surviving encrypted archive addressed to that identity. You can restore the identity without a file and recover individual archives later. If someone else has seen the words, move to a fresh identity. [Steps after exposure](#if-someone-else-has-the-words)

## Test your backup

Keep the original and a separate backup of the encrypted archive. The words alone can’t recreate a lost file.

1. After saving a local file or folder in Desktop, choose **Test my recovery copy** on the receipt. For a shared copy, this option appears only if you can open it.
2. Enter all 24 words from your paper in private and choose **Check file and sender**. Desktop reopens the saved path and checks the archive using your paper. Your device credentials and identity stay unchanged.
3. Read the sender report, including any warnings. A successful check means your paper opened the archive Desktop read. If someone replaced the file, the report describes the replacement.
4. Choose **Finish without saving** to discard the checked contents. To compare them with the original, explicitly save an unencrypted copy to a new file or folder. For a folder, compare every file and empty directory.

For an independent check, try recovering a sample in a separate account without the original profile or device credentials. Follow the steps below.

## Open an archive with just the paper

On a clean computer, choose **File desk → Decrypt**, open the archive, and select **Recovery words**. Enter one word in each numbered box, or paste all 24 into the first box. Spaces, line breaks, and the printed `v1:` prefix are accepted. Words stay hidden until you choose **Show words**.

Read the sender report before choosing a new destination. A lost contact book can leave a valid sender unrecognized. An eligible reader can approve a one-time export after verification. Damaged archives and missing reader roles block export.

```sh
mooseoft decrypt parcel.moose --recovery --review --out recovered.pdf
```

For a collection, use `--out-dir "Recovered folder"`. This one-time plaintext export can also work when the matching local profile uses an unsupported credential store. A protected copy for a replacement device requires a working profile.

## Recover a guest attachment in a local test

The [guest candidate](../guest-release.md) allows a sender who selected **Include me** and any required company custodian to recover the contents. Each native export requires a fresh review and a new destination. Use the included device or its matching paper backup in the [test clients](../../infra/reader/README.md). In Desktop choose **Decrypt**, then **This device** or **Recovery words**. In the CLI, omit `--recovery` to use the included device.

```sh
target/guest-test/mooseoft --home "$trial/home" decrypt "$trial/attachment.mguest" --recovery --review --out "$trial/recovered.txt"
```

Check the signing name, review any warnings and save to a new private path. A replacement device has a different daily key. Use the original paper for these attachments. The replacement-device rewrap procedure below applies only to ordinary signed archives.

Recovery gives you the contents. It cannot retrieve a guest key or revoke a pair. With no included identity, you need both the attachment and its guest key or a fresh copy from the sender. Never enter recovery words in the browser.

## Restore daily access on a new computer

A replacement has the same identity fingerprint and a new device key. If **This device** cannot open an older archive, keep the original. If the sender included your identity, try [Recovery words](#open-an-archive-with-just-the-paper) for a one-time read or recover an encrypted copy for daily use. If you already restored your identity, start at step 2.

1. From the desktop identity view, choose **Recover from paper**. Enter the 24 words, compare the derived fingerprint with your paper, and enroll the new device. You can choose system storage or a passphrase vault.
2. Recover an archive during setup or use **Advanced → Recover encrypted copy…** later. Review the sender and save to a new file. Mooseoft wraps the original signed package for the replacement device so you can open this copy with everyday credentials.
3. Re-import and verify contacts to restore their trusted names. If this is a work profile, install the company policy before making new work archives. [Company recovery](company-recovery.md)

On the CLI, the first command below restores the identity and makes an encrypted copy in one session. The second opens that copy with the new device credentials.

```sh
mooseoft identity recover --name Bob --file parcel.moose --out restored.moose --review
mooseoft decrypt restored.moose --out recovered.pdf --review
```

For identity-only recovery, omit the file options. Add `--vault` during enrollment if you want a passphrase vault. If enrollment succeeds and the file step fails or is interrupted, check `mooseoft identity show` in the same profile directory. If the restored fingerprint is present, keep that device and retry only the archive step. Once the device is enrolled, use the following command to recover another archive. Open a recovered collection with `decrypt --out-dir`.

```sh
mooseoft decrypt another.moose --recovery --archive --review --out restored-another.moose
```

A recovery copy preserves the original sender’s signature. An enrolled profile can include its company custodian in that copy when the original signed audience authorizes the company. For an older archive that omitted the company, export the reviewed contents and encrypt them as a new company archive.

### If signing pauses after recovery

Opening a file you signed on your previous computer can reveal a second device. Opening the archive or approving export never confirms a device. A full contact book can record the conflict without saving the other device’s details. **Stop if you cannot explain the conflict, even if you recognize every listed device.**

Check the **signing identity** shown in the warning. For **Encrypt for a fresh identity…** or `--protect-for`, this is the identity signing the new copy. Stop if a device is unfamiliar or the signer’s full fingerprint differs from your paper. Get the current device code from the trusted computer you enrolled. Never choose a code just because it appears in an archive.

In **Identities & recovery**, select the signer with **Use identity** if needed and check its **Device code**. In **Contacts**, open that same fingerprint, enter the current code and choose **Verify contact**.

On the CLI, keep the same `--home` option and replace `SIGNER` throughout with the signer’s full fingerprint. For example, after `--identity OLD ... --protect-for NEW`, use `NEW` for these checks.

```sh
mooseoft --identity SIGNER identity show
mooseoft --identity SIGNER contact list SIGNER
mooseoft --identity SIGNER contact verify SIGNER
```

Enter the current device code at the prompt. Cancelling leaves signing paused. After confirmation, retry the original command unchanged. Verification cannot restore a retired device or identity.

## If a device was lost

If the paper is still private, restore the same identity. Enter the **Lost device code** during desktop recovery if you have it from a saved checkpoint or a contact. On the CLI, use `--replaces` during recovery in a fresh profile directory.

```sh
mooseoft identity recover --name Bob --replaces OLD_DEVICE_CODE
mooseoft contact export --out replacement.contact
```

With the old code, the new card carries a signed retirement notice. Deliver the replacement card and confirm the new device code with each contact over an independent channel. An offline peer may still send to the old device until it receives the notice or its prior confirmation expires, up to 30 days. A contact can immediately choose **Report a lost device or exposed words…** or run `mooseoft contact retire Bob` to retire the selected device locally.

## If someone else has the words

1. On a trusted computer, choose **My recovery words were exposed…** in the identity view, or run `mooseoft --identity OLD_FINGERPRINT identity exposed`. This retires the old identity locally for new sharing. Create a fresh identity and paper backup. If setup is interrupted, resume with **Create identity** or `identity create`. If the old profile is unavailable, create a fresh identity directly.
2. Send your new public card and independently confirm its device code with each contact. Have each contact retire the **entire old fingerprint** with `mooseoft contact retire OLD_FINGERPRINT --exposed-words`. They can then reuse the local name for the new identity.
3. To protect an existing archive for the fresh identity, open it with the old words, review the sender, and choose **Encrypt for a fresh identity…**. Select the fresh profile and save to a new path. Both profiles for this operation belong in the same profile directory.

```sh
mooseoft --identity OLD_FINGERPRINT decrypt old.moose --recovery --review --protect-for NEW_FINGERPRINT --out fresh.moose
```

The fresh identity signs a new archive containing the verified file or folder. Open the copy to check it. Keep the original wherever you need its original signature. Anyone holding old ciphertext and the exposed words can still open that copy.

For an enrolled profile, a replacement created through the exposure workflow carries forward its company policy and needs a freshly verified recovery contact. If you restart setup separately, enroll the replacement before creating work archives. An exposed identity that signed its own policy requires a new authority. [Replace an exposed policy authority](company-recovery.md#replace-an-exposed-policy-authority)

[Identities and contacts](identities-and-contacts.md) · [All guides](../README.md)
