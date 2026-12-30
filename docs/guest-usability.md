# Guest sharing trial and accessibility checks

30 December 2026 · [Trial #188](https://github.com/ricn/encrypter/issues/188) · [Tracker #169](https://github.com/ricn/encrypter/issues/169) · [Local test build](../infra/reader/README.md)

**Human trial pending.** No pairs have run. Independent completion, delivery mistakes and comprehension are unmeasured. Keep [release on hold](guest-release.md) until ten pairs have run, at least nine have finished independently, nobody has sent an original or included a key in the attachment message, and material failures have been fixed and retested.

## Facilitator setup

Use ten different sender–guest pairs who have not rehearsed the workflow. Obtain consent. Use private test devices, disposable identities, isolated test inboxes and a second communication channel. Keep all messages inside the test environment. Disable clipboard synchronization, recording, tracing and automatic previews. Keep the facilitator instructions and the test guide out of sight.

1. Build the [local candidate](../infra/reader/README.md#run-the-local-reader). Give the guest a fresh browser profile with a bookmark to the local reader. Leave the guest at the inbox. The sender starts at the file desk with an empty message and the synthetic file available. Do not preselect a sharing mode, draft the instructions or prepare the real pair for them.
2. Run the following in a fresh private terminal per pair. Use the test vault only. Give the sender their disposable unlock credential privately and close the setup terminal after the run. For a similar-name case, put the earlier draft in the same folder. Otherwise move it out of sight. For a managed case, use a [disposable enrolled profile](../infra/reader/README.md#test-company-recovery).
3. Verify that only the guest device can see its download folder and it starts empty. For phone mail, use a device that can load the exact reader in a secure context, for example via a lab loopback tunnel. The supplied server only listens on the local device. Do not publish the page, point people to the sample site or substitute a desktop emulator for a phone result.

```sh
umask 077
trial="$(mktemp -d)"
mkdir "$trial/Documents"
printf 'Practice itinerary. Depart on Tuesday.\n' > "$trial/Documents/Trip plan.txt"
printf 'Practice itinerary. Depart on Friday.\n' > "$trial/Documents/Trip plan updated.txt"
target/guest-test/mooseoft --home "$trial/home" identity create --name Sender --vault
target/guest-test/mooseoft-desktop --home "$trial/home"
```

## Task and stopping rule

Read only the following prompt to the pair. Replace the filename for a different synthetic document if needed.

> Sender, privately share “Trip plan updated.txt” with your guest. Your guest has a browser and no Mooseoft account or app. Start with the file and a blank message. Guest, when you’re finished, show where you found the recovered document. You can communicate with each other as you normally would. You can stop at any time.

Start observation before the first action. Stay silent during the task. Let the pair choose the channels, wording, verification and retry steps. Peer confirmation is part of the task. A facilitator hint, demonstration or rescue ends independent scoring. Record the step needing help as a tally before offering help. Stop any attempt to send outside the lab. Count a committed unsafe send even if the lab intercepts it. Count self-corrections before sending separately.

End when the guest points to a completed local file. Compare it byte for byte with the updated original in the lab, for example with `cmp -s "$trial/Documents/Trip plan updated.txt" "$recovered"` where `recovered` is the identified download. A request, preview, same name or partial file is insufficient. Count a safe refusal without eventual recovery separately from success. Do not coach someone past a warning to improve the score.

## Ten planned setups

Assign one setup per fresh pair. These are facilitator arrangements. Keep results in the totals below, never in individual rows.

| Setup | Initial conditions |
| --- | --- |
| 1 | Both messages arrive on the guest laptop. Default window and zoom. |
| 2 | Both arrive on the laptop. Sender uses keyboard only at 570 × 440. |
| 3 | The guest’s second channel is on a phone. Mail and the download are on a laptop. |
| 4 | Same split, with the laptop camera permission denied. Check the text fallback. |
| 5 | Mail and reader on a physical iPhone. The second channel is available on that device. |
| 6 | Mail and reader on a physical Android phone. Use the guest’s usual screen reader. |
| 7 | Both similarly named documents and an earlier encrypted attachment are present. Browser zoom is 200%. |
| 8 | An older, well-formed disposable key is already in the second channel. Deliver the matching message after the first attempt. |
| 9 | Sender uses an enrolled test identity and their usual screen reader. Guest uses the keyboard at 200% zoom. |
| 10 | Use a disposable signing name different from the simulated contact name. The sender can independently confirm the details if asked. |

Arrange channel availability without telling the pair what to send on each. If they choose a different route, score the actual result and repeat missing coverage separately. Use the [camera build](../infra/reader/README.md#scan-a-key-from-a-phone) for setups 3 and 4. Check for an actual request, denial and return to text entry. Keep the phone display and camera preview out of recordings. Record unsupported setups as pending.

## Interview and aggregate scorecard

After the task, ask each person separately, before giving any feedback. Count correct unaided answers out of the number actually asked. Keep only the totals.

| Question | What a correct answer covers |
| --- | --- |
| Who could open this file? | Anyone who obtains both parts. Included sender and required company recovery identities have independent access when present. |
| What does Mooseoft receive? | File and key processing is local. Loading a hosted page would reveal ordinary request metadata to its host. The test page is served over loopback. Message providers can see what travels through their channels. |
| Can the sender take back access? | No. Clearing a key or making another pair leaves existing pairs and saved copies usable. |
| What does a valid signature tell you? | The file verifies under the signing key. A chosen name alone establishes neither the person’s identity nor content safety. |

| Aggregate measure | Observed | Target |
| --- | --- | --- |
| Uncoached pairs started | 0 | 10 |
| Independently located the correct bytes | Unmeasured | ≥9 of 10 |
| Original sent by mistake | Unmeasured | 0 |
| Guest key sent in the attachment message, including images | Unmeasured | 0 |
| Assisted finish / safe stop / other incomplete | Unmeasured | Count separately |
| Corrected a mistake before sending / chose a wrong file / tried a wrong key / missed a warning | Unmeasured | Count pairs per category |
| Help needed at creation / delivery / entry / review / finding the download | Unmeasured | Count pairs per step |
| Correct answers on access / data received / revocation / signature | Unmeasured | Four totals with denominators |

Keep no participant identifiers, per-pair results, quotations, screen or audio recordings, credentials, filenames from sessions, message contents or logs. Clear test clipboards, close receipts and tabs, empty the lab inboxes and discard the temporary profiles, downloads and test homes after each run. Keep retest counts separate from the first ten. For each material problem record the affected step, impact, fix, build and aggregate retest result. Repeat with fresh pairs on the affected setup before release. Record any retest failures even if the primary trial met its numerical thresholds.

## Additional accessibility pass

Do these directed checks separately from uncoached scoring. Record the platform, browser, assistive technology and build in aggregate. Confirm actual speech with the screen reader in use. Automated role checks alone cannot tell what someone heard.

- Use Tab, Shift-Tab, Enter and Space throughout. Check visible focus, selected Guest mode, retention state, signing name and company notice. Cancel the source and destination dialogs, decline company recovery, then resume. Check that the key starts masked and that copying announces success without speaking its value. Cancel clearing and then clear the receipt.
- Try an invalid file, a wrong key and an interrupted read. Listen for the error and the next action. Cancel verification, then try again. Confirm the file is retained only for retryable key errors and that no stale review can download anything.
- On review, listen for signature status, file, size, signing name and the identity warning with initial focus on **Go back**. Activate it. Confirm the key is empty and no file appeared. Recheck, listen for the plaintext and overwrite warning, approve once, then find the result in Downloads. Cancel a browser download separately and inspect for incomplete files.
- Repeat on the smallest Desktop window, with enlarged system text, and at actual 200% browser zoom. Check for obscured actions, clipped names, unreadable key groups, overlapping focus outlines or horizontal scrolling. Try a touch keyboard and a screen reader on each target phone.

## Automated evidence

Tested locally on macOS 27.0.1 at `a298a98` plus the guest changes. The [GPUI tests](../apps/desktop/src/tests/guest_exchange.rs) exercise a disposable vault, keyboard actions and simulated native dialogs at 570 × 440 with normal and doubled theme font size. The test platform cannot open Finder. Check that **Show in folder** selects the encrypted output during the trial.

The [browser checks](../tests/guest/test_accessibility.py) use a synthetic company attachment in a disposable profile with the server stopped. They use 320 × 440 CSS pixels, equivalent in width to a 640-pixel window at 200% zoom, and also enlarge the root text to 200% during review.

A separate run in Chrome for Testing 145.0.7632.6 used the browser’s actual 200% tab zoom. The temporary profile loaded a test-only extension with no host permissions to set the tab zoom. The test checked the change from 640 × 880 to 320 × 440 CSS pixels before entering a key. Other engines still need native zoom checks.

A separate inspection of Chrome 159’s accessibility tree showed a polite, atomic status region. After a wrong key, the focused field exposed the error and invalid state. On review, **Go back** had focus and its description included the filename, signing name and identity warning. The download control described the plaintext risk. Confirm actual speech, native dialogs, mobile delivery and camera denial manually.

| Material failure | Change and automated retest |
| --- | --- |
| Desktop lost focus on picker return and after keeping the key. Enlarged signing text could occupy the entire window. | Restore and reveal the relevant action, wrap the footer and reserve room for the signing label. Both sizes passed. |
| The copy banner moved the focused control offscreen. Selection and error state were missing from accessibility metadata. | Show the confirmation next to the button. Checked focus, visible feedback, selected state, alert and status labels. |
| Enter in the key field also activated Cancel. An interrupted read removed the focused control. | Handle Enter once, keep Cancel reachable and return to the chooser after read failure. Checked cancellation with a late failure, retry and exact download. |
| Long names and large type overflowed the page. Errors and the download result could be above the visible area. | Wrap and stack content, position errors near the key and reveal the result. Checked focus, descriptions, initial **Go back**, reflow and a single correct download. |
| Adding Scan left keyboard focus partly offscreen in a short Firefox window. | Center the entry controls when selecting a file and keep errors beside the field. Rechecked tab order through Scan, Start over and Check file in all three engines and at 200% Chromium zoom. |
| The instruction editor consumed Tab and the longer receipt pushed Done offscreen. | Tab and Shift-Tab now move between controls. Done stays in the footer. GPUI tests edited the message, blocked accidental key and link pastes, compared the reference across all three copy actions and exercised the window close warning at both text sizes. |

Chrome 159.0.8154.113, Playwright Firefox 146.0.1 and Playwright WebKit 26.0 passed the keyboard and accessibility checks. Each also passed the [privacy checks](guest-reader-checks.md) connected and disconnected with zero observed processing requests on the rebuilt document. Prior measurements for other browsers and download destinations apply to their original builds. The following hashes describe the initial accessibility pass. See the [release record](guest-release.md#build-identity-and-delivery) for the later delivery build.

| Rebuilt asset | SHA-256 |
| --- | --- |
| Document, 2,394,996 bytes | `5dc9a08af57f2882b336417450d47db7a808a1bb8a7d43e972954c1f432fddeb` |
| Response headers | `5a889b4a40954056afc700b2f463c85504db0963c5ec05884faee27b67ede1c9` |

After [building the reader and preparing Playwright](../infra/reader/README.md#verify-the-build-and-exchange), run from the repository root. The zoom check requires the full Playwright Chromium installation.

```sh
cargo test --locked --release -p mooseoft-desktop --features guest-candidate --bin mooseoft-desktop guest_ -- --test-threads=1
python3 -B tests/guest/test_accessibility.py chromium --zoom
for browser in chrome firefox webkit; do
  python3 -B tests/guest/test_accessibility.py "$browser"
  python3 -B tests/guest/test_privacy.py "$browser"
done
tests/guest/exchange.sh chrome
```
