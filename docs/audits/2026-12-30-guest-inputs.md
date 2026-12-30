# Guest v1 inputs · Model-assisted review addendum

## Run details

30 December 2026 · [#174](https://github.com/ricn/encrypter/issues/174) · [Candidate 1 review](2026-12-30-guest-v1.md) · [Input rules](../formats/guest-inputs-v1.md)

I reviewed the local additions as `guest_review`, the separate OpenAI Codex agent based on GPT-6 from the first review. The same [base commit](https://github.com/ricn/encrypter/tree/a760ba84ee71e9984e33fb1aba98432c4714ff7b) and review limitations apply. These SHA-256 values identify the exact inputs.

| Input | SHA-256 |
| --- | --- |
| [Wire candidate 1](../formats/guest-v1.md) | `ccc5bf1e87aaedaf9051a26e28fc4bc00968715fa726071a861186e58b0a5cc3` |
| Input profile, initial draft | `de0481667db82b08cc8f658cf27ada6ae3dd44857f3286f0948ae351a90fa827` |
| Input profile after re-review | `1856b68df37342d49faaeedae5cc628937e5e53139d56bce2e089837a9363086` |
| [Tables and examples](../../testdata/guest/inputs-v1.json), unchanged | `0bad6bc322eb1617e28acccf62b3c59975d6444b86c132c651e0881af8af8087` |

## Summary

The revised profile resolves the two input decisions for **candidate testing**. I found no remaining inconsistency with the reviewed wire rules. The file screen excludes specific inputs and cannot certify safety. A scanned credential still requires complete verification, signed guest authorization and explicit approval.

## Coverage and findings

I requested clarifications and re-read the complete revision.

- **Scanning.** Only a clean zero-result decode permits another frame. Check each callback against the current scan, file, frame and both deadlines. Manual entry cancels scanning. [Browser timers can run late](https://developer.mozilla.org/en-US/docs/Web/API/Window/setTimeout#late_timeouts). The deadlines govern acceptance. Cleanup must cover late permission grants, loss of visibility, cancellation and successful handoff. Omit Scan where the limits cannot be enforced.
- **Creation.** Refuse a symbolic link or reparse point at the selected leaf. Hard-linked regular files receive the ordinary checks. Recheck type, attributes and size on the pinned handle under the publication locks. Match size to both the initial and signed lengths. Concurrent in-place changes remain possible.
- **Reading and recovery.** Every guest-format reader must reject a blocked signed name or content prefix before trust, review or export, including paper recovery. The selected leaf and platform attributes are creation-only evidence. Freeze the portable rules with the accepted version and suite to preserve historical eligibility.

## Verification

On macOS 27.0.1 arm64, Python 3.12.14, I independently checked all 12 frame and 23 file examples, 89 suffixes and 14 complete and partial markers in memory. Two maximum RGBA8 frames leave 1,015,808 bytes of the 8 MiB application buffer budget. Three exceed it. The separate 24 MiB decoder cap equals 384 WebAssembly pages.

I checked the signed name and original leading bytes of all 14 [candidate attachments](../../testdata/packages/guest-v1/vectors.json). All pass the portable screen. Segno 1.6.6 encoded all 14 grouped payloads in byte mode at version 5-M, with 37 modules per side and 45 including the [quiet zone](https://www.qrcode.com/en/howto/code.html).

I ran `python -B tests/guest/test_inputs.py` and `python -B tests/guest/read_vectors.py`. All eight input tests and 84 access decisions passed. The input tests include stale replies across frames and retries, acceptance just before the last deadline, length changes at commit and a mode change on a pinned macOS descriptor after path replacement.

## Open questions and follow-up

No human audit or production approval is implied. Test the integrated decoder’s peak memory, late callbacks, track cleanup and timing on physical devices. Verify native selection and publication races in both clients on each OS. The [feasibility checks](../guest-feasibility.md#guest-input-checks) and synthetic tests cannot establish these properties.
