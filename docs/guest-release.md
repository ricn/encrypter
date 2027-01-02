# Guest sharing release decision

30 December 2026 (updated 2 January 2027 for closed beta) · [Release review #189](https://github.com/ricn/encrypter/issues/189) · [Parent #169](https://github.com/ricn/encrypter/issues/169)

**Hold GA guest sharing.** Keep it out of release builds. The opt-in clients (`--features guest-candidate`) and static beta reader are prepared for a pre-freeze closed beta at `https://open.mooseoft.com/` while independent review (#174) and human usability trials remain open. There is no GA release approval or general-availability browser list.

The [release builder](../tests/release_candidate.py) rejects either client if Cargo reports `guest-candidate` in a compiled workspace package, including cached dependencies. Keep this check until an approved decision replaces this one. This guard covers the release workflow. Anyone building from source can still opt in.

## What remains before release

1. **Independent review.** [#174](https://github.com/ricn/encrypter/issues/174) remains deferred. Obtain a decision on the exact protocol and vector revision. Separately have independent reviewers assess the integrated clients, worker, save paths and deployment controls. The [design reports](audits/README.md#guest-design-review) and automated checks below cannot supply that approval.
2. **Delivery.** There is no reviewed HTTPS origin for real attachments. Qualify deployment, rollback and the two-message handoff with the final address. Test the [QR handoff](../infra/reader/README.md#scan-a-key-from-a-phone) through the actual messaging clients. Include the QR decoder and its build inputs in the independent review.
3. **Browser and human evidence.** Complete the [browser and destination checks](guest-reader-checks.md#evidence-still-needed-for-169) and [ten-pair trial](guest-usability.md). Retest material failures with fresh participants. Use the same candidate for all release claims.
4. **Final build.** Repeat the checks on the final integrated commit and lockfiles, including other supported native systems. Obtain the actual independent review dispositions and link the results from #169 before closing it. A successful manual run alone cannot clear the hold.

## Tested configurations

| Scope | Evidence and limits |
| --- | --- |
| Native clients | macOS 27.0.1 (26A434), Apple M4, 16 GiB. Rust 1.101.0, release profile. CLI with a controlling terminal and Desktop with GPUI test dialogs, disposable vaults and simulated managed policies. Native saves require a new destination. |
| Beta and local reader | Closed beta reader origin is `https://open.mooseoft.com/` (pre-freeze format, independent security review pending). For local loopback testing, the [test server](../infra/reader/README.md#run-the-local-reader) serves the same self-contained page on `http://127.0.0.1:8765/`. Before cutover, confirm the live origin serves the exact staged bytes and headers rather than the [synthetic sample](../infra/open/README.md). |
| Input | One regular file [up to 32 MiB](guest-feasibility.md#file-size-limit). The reader rejects attachments over 33 MiB before verification. [Format limits](formats/guest-v1.md#dispatch-and-limits) and [input exclusions](formats/guest-inputs-v1.md) still apply. Manual entry and paste accept grouped or compact keys. The optional camera path accepts only the full grouped form. |
| Verification worker | The [build](../infra/reader/build.py) starts with 8 MiB of Wasm memory and caps it at 128 MiB. The [page](../infra/reader/reader.js) allows two minutes for a check and schedules revocation of a dispatched download URL after 60 seconds. Browser memory and download history may outlive the tab. |
| Camera | A [separate decoder](../infra/reader/decoder.py) has 24 MiB of fixed Wasm memory and no access to the attachment. The scanner allows 30 seconds including permission, 200 ms per frame and one live video track. [Virtual camera results and remaining device checks](guest-reader-checks.md#camera-follow-up). |
| Desktop browsers | Chrome 159.0.8154.113 (macOS) and 159.0.8154.112 (Linux), Edge 159.0.4402.72 (macOS 4 MiB; Linux 32 MiB), Playwright Firefox 146.0.1 (macOS), retail Firefox 162.0.2 (macOS 4 MiB; Linux 32 MiB) and WebKit 26.0 (macOS) passed connected and offline privacy checks with zero processing requests or application data in the inspected stores. All 32 MiB runs peaked at 79.8 MiB of Wasm memory, excluding browser and file copies. WebKit used a stopped server because offline emulation also blocks Blob reads. |
| Other browsers | WebKit automation cannot qualify Safari. [iOS simulators](guest-reader-checks.md#safari-on-the-iphone-simulator) exercised the earlier 4 MiB verifier and Safari download prompt. Desktop Safari still needs the integrated 32 MiB tests. iOS Safari and Android Chrome are untested, with no run planned. |
| Download | After approval, the reader requests one ordinary plaintext download. **Download requested** says nothing about completion. The [destination trials](guest-reader-checks.md#destination-observations) observed replacement of a competing file, partial files and empty files after failures. Check the finished bytes outside the page. |

### Build identity and delivery

**32 MiB closed-beta build (2 January 2027).** Built cleanly on Linux (`rustc 1.101.0 (4fe83d837 2026-12-22)`, Emscripten `7.0.5`, CMake `3.28.3`, Python `3.12.3`) at commit `5f06a8fedb3d24f11855e58a11ecfaa7bf2d02cd`. The table below replaces the superseded pre-32 MiB inventory (`503a902a0b22e1f10d376f30f216de76fd3614ba`) and identifies the staged beta reader and inert hold packages verified in the loopback Wrangler drill. Re-stage and record new `SHA256SUMS` digests whenever `base_commit` or any non-Markdown source input changes; `index.html`, `headers.txt`, `site/_headers`, `guest_candidate.wasm`, and `source_sha256` remain identical across Markdown-only commits.

| Input or output | Value / SHA-256 |
| --- | --- |
| Staged build commit (`base_commit`) | `5f06a8fedb3d24f11855e58a11ecfaa7bf2d02cd` |
| Reader `source_sha256` | `3dfcc4155573e91e3af472f68657aea53075cdfdaf236209b48d3b3d39166a2d` |
| Hold `source_sha256` | `110a7b5998353546e606c0d46dc122c68a76939d789c2c49f13128923c7fdd22` |
| Workspace Cargo.lock | `1da58a8a911e08bd40a4cb2467280649f5489c291be7e9f360237d58f1d8317f` |
| Fuzz Cargo.lock | `4a815b845e1e04baad15cb905c95cdab07483b4e31da3e8d00190a39b49941cd` |
| `X-Mooseoft-Reader` revision | `guest-v1-b33eeeb9824285c7debf75129779914e861f69fbb5077c6fd526bce1c1ccb365` |
| Self-contained `index.html`, 2,868,839 bytes | `df98db345abe04bb58b268c0dfb32312092ed73211919f87a9195275d71bfb33` |
| `headers.txt`, 701 bytes | `a8dda34ba3a948a118167d4ae9e950a8e9b043b43bf75d18c73d75729fb84e96` |
| Staged `site/_headers`, 722 bytes | `0f976e4747f45ac43bbb07313a0609d93219f9dd14f32d4b4f6dc4b93603960d` |
| Staged reader `SHA256SUMS` (at `5f06a8f…`) | `2102979f9b5ce1e5f2d140738b4f82213898a5426778b122d479af9147832937` |
| Staged hold `SHA256SUMS` (at `5f06a8f…`) | `778d58bdec78f95981382b4c5954faba1f0082b90fb90177dcbf0e40b4469ac0` |
| ZXing-C++ 3.2.3 source archive (`ec4fed3…`) | `4d46b95dd4e9da3fe9496b102b3ed9f2369f03c64a02d50f6105fe26d1cb390e` |
| Verification Wasm before encoding (`guest_candidate.wasm`) | `95d08d2ba23853377f43b5dfa85b459695d8ac499fddb6b7f4fad7b3d99c18c5` |

The [protocol and vector hashes](formats/interop-guest-v1.md#provenance) identify the frozen test inputs separately.

```sh
python3 -B infra/reader/build.py
python3 -B infra/reader/build.py --check
READER_SUM=$(python3 -B infra/reader/build.py --stage target/guest-deployment/reader)
HOLD_SUM=$(python3 -B infra/reader/build.py --stage target/guest-deployment/hold --hold)
python3 -B infra/reader/deployment.py target/guest-deployment/reader "$READER_SUM"
python3 -B infra/reader/deployment.py target/guest-deployment/hold "$HOLD_SUM"
sha256sum Cargo.lock fuzz/Cargo.lock target/guest-reader/index.html target/guest-reader/headers.txt \
  target/guest-deployment/reader/site/_headers \
  target/wasm32-unknown-emscripten/release/examples/guest_candidate.wasm
```

[Rebuild and compare](../infra/reader/README.md#run-the-local-reader) using Emscripten 7.0.5. A fresh `--check` rebuild matched both the preview reader and the staged reader/hold inventories byte-for-byte. The local server returned the expected page and headers and refused to start when either file differed from its inventory. A distributor could change all three. Same-origin checks cannot authenticate the deployment. The privacy tests used disposable loopback HTTPS with a test certificate.

**Isolated recovery.** Wrangler `4.177.0` ran locally with a disposable HTTPS certificate against the staged 32 MiB beta reader (`2102979f…`) and hold (`778d58bd…`) packages. Chrome `159.0.8154.112`, Playwright Firefox `146.0.1` and WebKit `26.0` each exercised reader → hold → restored reader on the same address. After the server stopped, the restored reader verified the 65,537-byte company case and downloaded exactly the expected bytes after approval with zero processing requests. No public route, credentials or cloud permissions were used. Close previous tabs after a change. Restoration cannot recall a pair or remove a download.

Before public deployment record the approved commit, build tools, artifact digests, permitted publishers, independent approval and the last known good asset set. Compare the served bytes and headers from outside the deployment. Rehearse restoring the previous reviewed page and headers together, clearing intermediary caches and testing in a fresh profile. If no approved version exists, disable the route. An already open tab can retain the old code.

## Evidence for the parent issue

[Exchange and refusal #186](formats/interop-guest-v1.md#integrated-client-exchange) · [Browser privacy and downloads #187](guest-reader-checks.md) · [Accessibility and trial scorecard #188](guest-usability.md)

The numbers follow [#169](https://github.com/ricn/encrypter/issues/169) in order. **Local** means documented or exercised within the scope above. **Partial** identifies evidence still needed. **Open** means the required result is unavailable. No row grants production approval.

| # | Status | Evidence and remaining work |
| ---: | --- | --- |
| 1 | Local | [Threat model](threat-model.md#guest-attachments-proposed) and [architecture](../ARCHITECTURE.md#guest-attachments-proposed) cover independent channels, forwarding, substitution, harmful files, history and the separate confidentiality assumptions. |
| 2 | Local | [Rust verification and measurements](guest-feasibility.md) and [resource observations](guest-reader-checks.md#browser-matrix) cover startup, bounded verification, memory, cancellation and download of a [32 MiB file](guest-feasibility.md#file-size-limit) on desktop browsers. Phones are out of scope. |
| 3 | Partial | [Download observations](guest-reader-checks.md#destination-observations) cover finished bytes, races, interruption and low storage on selected desktops. Repeat on desktop Safari. |
| 4 | Local | [Guest specification and implementation status](formats/interop-guest-v1.md#implementation-status-on-30-december-2026) define separate dispatch, bounds and final rejection. The legacy CLI rejects guest bytes. |
| 5 | Local | [Shared authorization](../crates/mooseoft-app/src/guest.rs) checks the signed guest binding for this package and credential. [Role fixtures](formats/interop-guest-v1.md#expected-access) include a successful unwrap followed by a denial. |
| 6 | Open | [Identity implementation](../crates/mooseoft-identity/src/guest.rs) and [candidate vectors](formats/interop-guest-v1.md) exercise fresh keys and distinct bindings. Independent acceptance and freeze remain deferred in #174. |
| 7 | Local | [File tests](../crates/mooseoft-file/src/guest/tests.rs) and [independent exchange](formats/interop-guest-v1.md#rust-candidate-exchange) cover framing through EOF, signature, membership, complete audience and input exclusions. |
| 8 | Local | [Sharing tests](../crates/mooseoft-app/tests/guest_sharing.rs) cover explicit selection, keyless preview, retention, retirement and reassessment before publication. |
| 9 | Local | [Company](../crates/mooseoft-app/tests/company_policy.rs) and [machine](../crates/mooseoft-app/src/managed_tests.rs) tests cover mandatory recovery with retention off, alternate homes, invalid requirements and continuing reads. |
| 10 | Local | [Publication](../crates/mooseoft-app/src/files/guest_files.rs) pins input and rechecks under both locks. [Terminal tests](../tests/guest/test_share.py) cover interruption and key delivery. Platform tests distinguish refusal from failure after publication. |
| 11 | Local | [Native exchange](formats/interop-guest-v1.md#what-the-checks-prove) covers both clients, daily and paper recovery, refusal and disabled guest rewrap. |
| 12 | Local | [Desktop tests](../apps/desktop/src/tests/guest_exchange.rs) and [Share controls](../apps/desktop/src/file_view.rs) exercise choosing Guest, review and draft retention. Verify native dialogs manually. |
| 13 | Partial | [Separate receipt actions](../apps/desktop/src/views.rs) expose the committed path, reference, masked key and deliberate text or QR reveal. The GPUI test clipboard image opens the matching attachment. Confirm Finder selection and native paste. |
| 14 | Partial | The [editable instructions, private key message and QR caption](../apps/desktop/src/guest_delivery.rs) use a common reference and the closed-beta reader address `https://open.mooseoft.com/`. The private message asks for an independent address check. Recheck both channels after live cutover. |
| 15 | Local | [Desktop handoff](guides/desktop.md#try-a-guest-attachment-locally) covers redisplay, confirmation, clipboard risks and fresh pairs after loss. There is no revocation. |
| 16 | Local | [CLI terminal checks](../tests/guest/test_share.py) cover explicit mode, conflicting flags, stream refusal, missing terminal and deliberate reveal only after publication. |
| 17 | Partial | [Static page and policy](../infra/reader/README.md#delivery-and-rollback) cover local offline startup and restrictive headers. No production origin. |
| 18 | Partial | [Provenance and recovery](#build-identity-and-delivery) passed locally. The [permission review](../infra/reader/DEPLOYMENT.md#permission-review-for-a-future-release) proposes role scopes. Verify actual grants, deployment integrity and recovery on the approved origin. |
| 19 | Local | [Reader tests](../tests/guest/test_reader.py) and [guest guide](guides/guest-reader.md) cover picker, drop, limits, ordinary signed input and local review without an account. |
| 20 | Partial | Typing, paste, retry, [QR validation](../tests/guest/test_candidate.py), [synthetic scans and cleanup](guest-reader-checks.md#camera-follow-up) passed. Check a laptop camera, OS permission denial and the capture indicator. |
| 21 | Local | [Worker](../infra/reader/worker.js) and [lifecycle tests](../tests/guest/test_privacy.py) cover result invalidation, stale replies, cancellation, navigation, history and object URL cleanup. |
| 22 | Local | [Review tests](../tests/guest/test_accessibility.py) cover sender uncertainty, initial **Go back**, progress, refusal, explicit download and retry. The browser controls the final save. |
| 23 | Local | [Exchange](formats/interop-guest-v1.md#recorded-run) covers both writers, independent readers, size boundaries, recovery and older CLI refusal. [Signed v1](formats/interop-v1.md) remains separate. |
| 24 | Local | [Negative cases](formats/interop-guest-v1.md#expected-access) and [browser trials](../tests/guest/test_reader.py) cover malformed pairs, damaged streams, missing roles, switching and cancellation without release. |
| 25 | Local | [Company policy](../crates/mooseoft-app/tests/company_policy.rs) and [managed renewal](../crates/mooseoft-app/src/managed_tests.rs) tests cover enrollment, authorization, device changes, deadlines and same-device renewal. [Native publication checks](publication-failures.md#guest-attachment-refusal-and-retry) exercise both clients, name conflicts, low space, missing terminal and interruption. Repeat on the selected release artifacts. |
| 26 | Partial | [Browser matrix](guest-reader-checks.md#browser-matrix) and current reruns above. Finish desktop Safari and the remaining destination tests on the final build. |
| 27 | Open | [Accessibility retests](guest-usability.md#automated-evidence) passed locally. **0 of 10 pairs run.** Require at least 9 independent successes, zero originals sent and zero keys in attachment messages. Check comprehension and retest material failures. |
| 28 | Partial | [Verification](#verification) and updated guides below. Independent review, final platform results and release sign-off remain outstanding. |

## Verification

**Closed beta preparation on 2 January 2027.** Updated the static reader (`infra/reader/index.html`, `infra/reader/reader.js`) and both opt-in senders (`apps/desktop`, `apps/cli`) to `https://open.mooseoft.com/` with `Beta` pre-freeze labeling and a clearer multi-line paste hint (`Paste only the single line starting with MG1- (not the full message).`) while keeping bare-root `/` enforcement and the `tests/release_candidate.py` GA guard intact. On Linux (Rust 1.101.0, Emscripten 7.0.5, Wrangler 4.177.0), formatting, Clippy with warnings denied, locked release builds and workspace tests passed in both default (189 passed, 5 ignored) and `--features guest-candidate` (220 passed, 8 ignored) configurations; `infra/reader/test_build.py` (3/3) and `tests/test_release_candidate.py` (29/29) passed; `tests/guest/exchange.sh chrome` passed all GPUI, CLI, independent-vector, accessibility, 49-trial exchange, and 32 MiB Wasm runs (79.8 MiB peak); `tests/guest/test_privacy.py` passed connected and offline checks including multi-line paste rejection on Chrome and Firefox; and `tests/guest/test_deployment.py` passed the loopback Wrangler cutover/hold/restore drill on Chrome 159.0.8154.112, Playwright Firefox 146.0.1 and WebKit 26.0.

**Size limit follow-up on 1 January 2027.** With the [32 MiB limit](guest-feasibility.md#file-size-limit), formatting, Clippy with warnings denied, locked release builds and tests passed on macOS in both configurations. The default run passed 179 tests with 3 ignored. The guest run passed 210 with 6 ignored. The small-volume and terminal checks passed for both clients. Chrome, Playwright Firefox and WebKit each passed 49 exchange trials with 29 approved downloads. Fuzzing, line coverage, Linux and Windows were not rerun locally.

**Publication follow-up on 30 December.** On macOS 27.0.1, the [isolated destination test](publication-failures.md#guest-attachment-refusal-and-retry) left 1 MiB free. Both clients refused without publishing a file or delivering a key. The CLI retried the same path after freeing space. Desktop saved the draft to another volume. The managed Desktop test refused an expired approval and accepted a same-device renewal during destination selection. Interrupting the CLI before unlock left no file. Interrupting after publication but before reveal preserved retained recovery. [Edge and Chrome results](guest-reader-checks.md#integrated-chrome-and-edge-downloads) include competing writes and interrupted downloads. Release approval remains open.

**Delivery follow-up on 30 December.** Both locked release workspace builds and test suites, formatting, Clippy and the release guard tests passed on macOS. The Desktop receipt tests covered editing, blocked key and URL paste, refusing a typed key, separate copy actions, matching references, reverse keyboard traversal and the native close warning at two text sizes. LLVM covered **197 of 202 changed executable Rust lines (97.5%)** against the camera build. QR failure paths remain unexercised. The [deployment tests](../infra/reader/test_build.py) cover missing, changed, linked and extra files, source provenance and the input-free fallback. All three desktop engines repeated the privacy, startup failure, camera, keyboard and isolated HTTPS checks. Live permissions, routing and account changes remain outside the test.

**Camera follow-up on 30 December.** Both workspace configurations, Clippy, formatting and release guard checks passed again on macOS. The three desktop engines repeated the exchange, privacy and keyboard checks and ran the [camera tests](guest-reader-checks.md#camera-follow-up). The additional GPUI image transfer is separate from the 49 original trials per browser. The opt-in Desktop coverage run exercised **102 of 110 changed executable Rust lines (92.7%)** relative to the preceding build. Gaps include QR error handling and the existing public device-code call site. The new direct PNG encoder uses the already locked png 0.18.1 on macOS and Windows. The separate pinned ZXing-C++ build sits outside the Cargo inventory.

**Earlier #189 checks before the camera change.** The following checks ran locally on 30 December on code tree `307219180a80557922f4e429be2c7fc6793998a4`. For reproduction start with [workspace verification](../AGENTS.md#verify-the-change), set `MOOSEOFT_TEST_CLI` to the absolute path of the matching release CLI and run both configurations. Repeat the build, Clippy and test commands with `--features guest-candidate` for the opt-in configuration. The [exchange script](../tests/guest/exchange.sh) supplies its own CLI.

| Check | Result |
| --- | --- |
| Workspace | Formatting, Clippy with warnings denied, locked release builds and tests passed in both configurations. The default run passed 179 tests with 3 ignored. The guest run passed 209 with 5 ignored. The separate runs below covered the ignored HPKE, Python and GPUI cases. The two system drills remained skipped. |
| Native boundaries | Controlling-terminal approval and refusal, signed v1 signature and writer interoperability, draft-04 HPKE fixture, vault compatibility and four macOS publication tests passed. These included full disk, failed sync, abrupt exit and a parent directory sync error after commit. |
| Guest exchange | The [three desktop engines](formats/interop-guest-v1.md#recorded-run) each passed 49 page trials with 29 approved downloads and 20 without download. GPUI and CLI each produced nine attachments. The independent implementation checked bytes, roles and recovery. Default and tagged v0.1.6 CLI refused guest input. |
| Native coverage | **1,323 of 1,371 changed executable lines (96.5%)** against the base above. Used [LLVM instrumentation](../CONTRIBUTING.md#measure-coverage) on the opt-in release build. Matched raw profiles to their binary signatures, exported LCOV per binary and counted each changed product line in `apps` and `crates` once. Includes the terminal, GPUI and independent fixture runs. Excludes tests, the fuzz harness, Wasm-only code and paths compiled only on other systems. |
| Coverage gaps | Uncovered lines include native close and Finder callbacks, some picker and terminal error paths, writer limits, mid-write size changes and defensive integrity errors. Role and publication checks include approval, refusal of guest evidence for native access, and interruption of a copy from staging without a destination. Line coverage alone cannot establish all branch outcomes. |
| Format tests | [Seven formats](../fuzz/README.md), seed 189, 512 executions each on nightly-2026-12-10 with cargo-fuzz 0.13.2. The guest case starts with the published retained-sender fixture and stops at review. Stable and nightly fixture replay passed. |
| Release and dependencies | 27 local release tests passed. Both clients’ default dependency trees omit the feature. Both rejected enabled Cargo records, including cached libraries. Locked inventories, dependency policy tests, pin verification, frozen cargo-vet and advisory and source checks passed for the two workspaces. No new external versions or exemptions. Five existing unmaintained-package warnings remain in the workspace scan. |

The exchange harness builds its own test binaries. GPUI drives a test window. The standalone Desktop executable still needs a hands-on run. The new role and publication test cases left the reader bytes unchanged. The earlier CLI also passed terminal, signed v1, personal and company guest checks with Chrome.

**Earlier integration comparison.** The checkout predates `main` at `896883ea81f87b10ff510f799f3a783c2624e36f`. An isolated merge with that revision used HPKE 0.15.3 in place of 0.15.2. On tree `2c31958890c7dace146aa782b91142897c66b6e1`, 30 focused guest, policy, identity, file and interoperability tests and 28 release tests passed. A separate default macOS `--audit-only` build on tree `044ffdbe1109cbe5f738c9325bf8f3fe7b3daf8d` preceded the added test cases. The embedded inventories passed with 208 CLI and 607 Desktop entries. Desktop reported existing maintenance warnings for `paste` and `ttf-parser`. Neither comparison replaces a full run on a final merged revision.

**Platform scope.** CI runs deterministic publication checks on Linux, Windows and macOS. Real small-volume and controlling-terminal checks cover Linux and macOS. Repeat on the release artifacts, including Windows storage failures. Credential and provisioning drills, OS dialogs and assistive technology and a deployed reader need separate evidence. Use the [isolated credential instructions](../CONTRIBUTING.md#native-credential-cleanup). Keep personal credential stores out of test runs.

## Review and handoff

For each independent review, record reviewer and date, exact source and asset IDs, systems examined, unresolved items, disposition and retest IDs. Include the native policy and recovery paths, protocol and vectors, worker and page lifecycle, download behavior and delivery controls. Report suspected vulnerabilities through the [private process](../SECURITY.md#reporting-a-vulnerability). Keep keys, inputs, personal paths and raw browser traces out of shared results.

Use the [Desktop](guides/desktop.md#try-a-guest-attachment-locally), [CLI](guides/cli.md#try-guest-encryption-locally), [guest reader](guides/guest-reader.md), [recovery](guides/recovery.md#recover-a-guest-attachment-in-a-local-test), [company](guides/company-recovery.md#test-guest-recovery) and [IT](guides/managed-recovery.md#guest-sharing-in-the-lab) guides for a supervised walkthrough. For the uncoached study give only the [facilitator](guest-usability.md#facilitator-setup) the setup instructions.
