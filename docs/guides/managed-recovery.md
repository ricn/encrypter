# Deploy company recovery before sign-in

Use this procedure on computers where IT manages every Mooseoft profile. It requires a CLI and Desktop build with `mooseoft provision` support. Releases through v0.1.4 only support [per-profile enrollment](company-recovery.md). Deploy both approved clients and restrict older binaries with operating system controls.

## Prepare a kit in IT

1. Follow [Prepare a recovery kit](company-recovery.md#prepare-a-recovery-kit) to issue a signed policy and a fresh contact card. Keep custody of the recovery device and its paper backup. A separate policy authority can issue the policy.
2. On a dedicated IT signing computer, create a **different** identity for renewals. Record its full device code from `mooseoft identity show`. Keep that profile, its vault and its words off employee computers. The signer needs no access to the custodian's keys or the policy authority's words.
3. Put `company.policy` and `company.contact` in a new directory named `Northstar`. Confirm the recovery device code independently with the custodian. Check the authority fingerprint against the original IT deployment record. Obtain the IT signer's device code on its own workstation.
4. On the IT signer, use the actual full values for the three shell variables below. Select the signer with `--identity` if more than one profile is available.

```sh
mooseoft provision approve Northstar --organization Northstar \
  --authority "$AUTHORITY" --signer "$IT_DEVICE" --device "$RECOVERY_DEVICE" --sequence 1
```

This writes a new `company.renewal` alongside the two public files. The signer may need to unlock its own vault. Transfer **only these three public files** through authenticated deployment. Deliver the pins, organization, revision and starting sequence separately through trusted administrative configuration. Never populate those arguments from an unverified kit.

## Install before employee setup

Run the following command as root or an elevated Windows administrator on a clean machine. Stage the kit locally in a directory controlled by IT. PowerShell users can put each command on a single line.

```sh
mooseoft provision install Northstar --organization Northstar \
  --authority "$AUTHORITY" --signer "$IT_DEVICE" --device "$RECOVERY_DEVICE" \
  --revision 1 --sequence 1
mooseoft provision status --json
```

Check `managed`, `ready`, organization, device, authority and sequence before handing over the computer. These operations need no employee account, desktop session, home directory or credential store. The protected store is `/etc/mooseoft` on Linux, `/private/etc/mooseoft` on macOS and `Mooseoft-Policy` in the Windows Program Files known folder. Restrict changes to administrators. Allow employees to read the public state. Do not copy or edit files inside this store manually.

Employees create or restore their own identities privately. Desktop shows **Managed by your organization** and lists the required recipient on Encrypt and Share. Test the first archive with synthetic data. Check company recovery using both the custodian's daily device and the [paper procedure](company-recovery.md). Repeat with a share that omits the sender. A profile with a conflicting policy will pause new writes. Check it with `mooseoft --identity FINGERPRINT provision status --json` and resolve the conflicting enrollment before use.

## Renew centrally

Every 7–14 days, have the custodian export a fresh signed card into a **new** kit directory. Copy the current signed policy, independently reconfirm the device once in IT and run `provision approve` again with a higher sequence. Keep a single increasing sequence across the fleet. A new card alone cannot renew IT confirmation. The earlier deadline controls, with a maximum of 30 days from the original timestamps.

Deploy the kit through your device management system. Run the following as a privileged recurring job, on deployment and on reconnect. Use an absolute path to the approved CLI and a locally staged complete kit. Configure the management system to collect stdout and the exit code, retry failed updates and alert IT on missed check-ins. Mooseoft does not run a background service or contact a central server.

```sh
mooseoft provision update Northstar
mooseoft provision status --json
```

Run the status command even if the update fails. Record both results. Reapplying the identical kit is safe and never restarts either clock. A rejected update retains the previous approval until expiry or revocation.

| Status exit | IT action |
| --- | --- |
| 0 | Check that `managed` is true on required machines and the expected device and sequence are present. Unmanaged personal computers also return 0. |
| 6 | New encryption is blocked. Inspect `blocked`, correct the fault and deploy a current approval. Verified decryption remains available. |
| 7 | A renewal is due within seven days or the last update failed. Retry and confirm receipt before expiry. |
| 1 or 2 | Inspect the command failure or arguments. |

Times in JSON are UTC Unix seconds. Monitor `card_expires`, `confirmation_expires`, `effective_expiry` and `last_update_failed`. Permanently disconnected machines need an authenticated offline delivery before the deadline. Employees have no renewal prompts, override or grace period. A valid update resumes encryption without restarting the app.

## Guest sharing in the lab

The [guest release hold](../guest-release.md) applies to managed and personal installations. Keep test binaries out of deployment kits. Use a disposable managed machine and synthetic files for the [custodian drill](company-recovery.md#test-guest-recovery). Do not change production enrollment for a test.

In both test clients, check the mandatory recovery identity and device, including from an alternate home. Turning off the sender copy cannot remove company access. Missing, stale, revoked, unreadable or conflicting requirements must pause creation. After a changed recipient or device, verify the new details and start a fresh review. Check that an earlier authorized copy still opens during a pause. Renewal and removal cannot recall any pair or change who can decrypt an existing file.

## Respond to changes

- **Lost recovery device.** Deploy `mooseoft provision revoke` immediately to pause new writes. A disconnected machine learns about the loss at its next update or stops at expiry. Independently confirm the replacement, issue a new kit and deploy `mooseoft provision update Northstar --approve-device "$NEW_DEVICE"`. Each machine retires the previous code. A routine update cannot replace it. The same approval flag is required for a new policy revision even when the device stays the same. A replacement card also retires its signed predecessor on a first installation.
- **New recovery identity.** Also issue a higher revision with the pinned policy authority. Retain the prior recovery kits for existing archives. Restoring an old archive preserves its signed audience. If that audience lacks the required company role, review and export the contents, then encrypt them as a new archive. Keep the original.
- **Changed authority or IT signer.** Quarantine the workstation, stop both clients and independently establish the replacement trust pins. Only IT may deliberately deprovision with `mooseoft provision remove`. This clears the machine requirement and its history, leaving per-profile policies intact. Reinstall with the current trusted revision, device and sequence before returning the machine to service. Never schedule removal as a retry step.
