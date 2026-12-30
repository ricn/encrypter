# Company recovery

A company can designate a custodian who can open archives created by enrolled work profiles. Both clients include the required recipient in new files and folders, including personal copies made with that profile and shares that omit the sender’s copy. An enrolled profile can still open files it received previously.

For an entire computer or fleet, follow [Deploy company recovery before sign-in](managed-recovery.md). IT confirms and renews the device centrally. The employee enrollment and renewal steps below apply to individually enrolled profiles.

## Prepare a recovery kit

On an offline custodian computer, create a dedicated identity. Keep its credentials and paper words under company control. Keep an independent backup of the encrypted work files. The examples assume one active identity on each computer.

```sh
mooseoft identity create --name "Company Recovery"
mooseoft contact export --out company.contact
mooseoft policy issue --revision 1 --out company.policy
mooseoft identity show
```

By default, the same identity signs the policy and receives recovery access. To separate these duties, select a dedicated policy authority profile, import and independently verify the recovery contact on it, then add `--recipient "Company Recovery"` when issuing the policy. Only the designated recovery identity receives access by virtue of the policy. Issuance prompts for the signing authority’s words.

In Desktop, open **Advanced → Manage policy… → Issue a policy…**. Check the signing authority’s name and fingerprint against its paper backup. Choose a recovery contact or leave the field blank to use the signing identity. Enter a positive revision and the signing authority’s 24 words in order. **Sign and save policy…** highlights a missing or misspelled word before asking where to save. Canceling the save dialog clears the words.

## Enroll a work profile

Carry the public recovery card and signed policy to the employee. Obtain the recovery **device code** and the signing authority’s **full fingerprint** independently from the custodian or administrator.

1. Open **Contacts** on the employee’s computer, import the recovery card, and verify its device code.
2. In **Advanced → Manage policy…**, enter the trusted authority fingerprint and choose the policy file. Review the proposed recipient and revision, then choose **Install verified policy**.
3. Encrypt a test file or folder with the enrolled profile. Check the recipient summary for the company custodian.

The CLI equivalent is below. Substitute the independently obtained fingerprint for `AUTHORITY_FINGERPRINT`.

```sh
mooseoft contact import company.contact
mooseoft contact verify "Company Recovery"
mooseoft policy install company.policy --authority AUTHORITY_FINGERPRINT --review
mooseoft policy show
mooseoft encrypt Project/ --out Project.moose
```

To preview without enrolling, run `mooseoft policy inspect company.policy --authority AUTHORITY_FINGERPRINT`. An enrolled profile can use its pinned signer by omitting `--authority`. Approval during `install --review` applies to the signed bytes displayed in that review.

## Test recovery on another computer

Take the test archive and the **company’s** paper words to a clean offline computer. Choose **Decrypt → Recovery words**, review the sender, and save to a new destination. For the example folder, use the following CLI command and compare the recovered files with the originals.

```sh
mooseoft decrypt Project.moose --recovery --review --out-dir "Restored project"
```

Use `--out` for one regular file. Test an archive created by each client. Compare the recovered bytes and check that nested files and empty folders are present. The employee’s profile and words can stay on their workstation. A policy signer that is separate from the designated custodian needs its own recipient role to open the archive.

## Test guest recovery

Use an isolated [candidate build](../../infra/reader/README.md#test-company-recovery) with disposable profiles. Keep guest sharing disabled for production. Have an enrolled employee save one synthetic guest attachment with **Include me** off. Check the required custodian’s identity and verified device against your records before saving.

Keep the guest key away from the recovery computer. [Export the contents](recovery.md#recover-a-guest-attachment-in-a-local-test) to two fresh paths, first with the included custodian device, then in a clean home with the custodian’s paper. Compare both with the original. A policy issuer or employee who lacks a signed reader role cannot use those credentials to recover it. If the sender is also the required custodian, that role still grants access.

## Renew or change the recovery recipient

Open **Advanced → Manage policy…** or run `mooseoft policy show` on each workstation. Compare the **Locally verified recovery device code** with the code the custodian gives you independently. The code identifies the device this profile will include in new archives. An offline workstation only knows the last device it verified.

Check the renewal deadline in the same view. Import a fresh card and independently reconfirm the device within 30 days. A stale, retired, missing, or conflicting external recovery contact blocks new company archives.

**When the custodian replaces a device under the same identity**, keep the existing policy. Import the [replacement card](recovery.md#if-a-device-was-lost) on each workstation. Sending pauses until you independently confirm the new device code in **Contacts** or with `mooseoft contact verify "Company Recovery"`. Check policy status again. The recovery fingerprint stays the same and the device code changes. Issuing a higher policy revision alone leaves the old device selected.

**To designate a different recovery identity**, issue a higher revision with the same authority, distribute it, and verify the new recovery contact before installation. Enrolled profiles reject a different issuer, an older revision, and conflicting instructions at the same revision. Keep old recovery kits for archives created under earlier policies.

For individual enrollment, the policy lives in each local work profile. Removing the distributed policy file leaves enrollment intact. Enroll each workstation, including clean installations restored from paper. A disconnected machine learns about a change when it receives the new policy. The policy assumes trusted local storage and a trustworthy clock. Someone who controls the workstation can use another profile or software, or roll back its state. [Threat model](../threat-model.md#company-recovery)

## Replace an exposed policy authority

If the exposed identity signed its own company policy, retire it locally and set up a new signing authority. Issue a policy for a recovery recipient whose keys are still private. In the same profile directory as the retired identity, set up a fresh work profile, verify its recovery contact, and enroll it with the new authority. The new authority can start at revision 1.

Obtain the new authority’s full fingerprint through an independent channel. Decrypt the old archive with its paper words, review it, choose **Encrypt for a fresh identity…**, and select the enrolled profile. Enter the fingerprint under **Confirm replacement policy authority**. On the CLI, use the same fingerprint when reviewing the copy.

```sh
mooseoft --identity OLD_FINGERPRINT decrypt old.moose --recovery --review \
  --protect-for NEW_PROFILE_FINGERPRINT --replacement-authority NEW_AUTHORITY_FINGERPRINT --out fresh.moose
```

This writes a newly signed encrypted archive directly. The new policy’s designated recipient can open it, including when a separate authority signed the policy. [Recovery after word exposure](recovery.md#if-someone-else-has-the-words)

[Identities and contacts](identities-and-contacts.md) · [All guides](../README.md)
