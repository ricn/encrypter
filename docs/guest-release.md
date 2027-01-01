# Guest sharing release decision

30 December 2026 · [Release review #189](https://github.com/ricn/encrypter/issues/189) · [Parent #169](https://github.com/ricn/encrypter/issues/169)

**Hold guest sharing.** Keep it out of release builds and keep the reader off the public site. The opt-in clients and local reader are ready for supervised testing with disposable identities and synthetic files. There is no supported public reader address or production browser list.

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
| Local reader | On the machine running the [test server](../infra/reader/README.md#run-the-local-reader), open [http://127.0.0.1:8765/](http://127.0.0.1:8765/). This address refers to the current device. The [public sample](../infra/open/README.md) only generates synthetic downloads. Never direct a recipient there with a file or key. |
| Input | One regular file [up to 32 MiB](guest-feasibility.md#file-size-limit). The reader rejects attachments over 33 MiB before verification. [Format limits](formats/guest-v1.md#dispatch-and-limits) and [input exclusions](formats/guest-inputs-v1.md) still apply. Manual entry and paste accept grouped or compact keys. The optional camera path accepts only the full grouped form. |
| Verification worker | The [build](../infra/reader/build.py) starts with 8 MiB of Wasm memory and caps it at 128 MiB. The [page](../infra/reader/reader.js) allows two minutes for a check and schedules revocation of a dispatched download URL after 60 seconds. Browser memory and download history may outlive the tab. |
| Camera | A [separate decoder](../infra/reader/decoder.py) has 24 MiB of fixed Wasm memory and no access to the attachment. The scanner allows 30 seconds including permission, 200 ms per frame and one live video track. [Virtual camera results and remaining device checks](guest-reader-checks.md#camera-follow-up). |
| Desktop browsers | Chrome 159.0.8154.113, [Edge 159.0.4402.72](guest-reader-checks.md#integrated-chrome-and-edge-downloads), Playwright Firefox 146.0.1 and WebKit 26.0 passed connected and offline privacy checks on the page below. No processing requests or application data in the inspected stores. The [32 MiB repeat](guest-feasibility.md#file-size-limit) peaked at 79.8 MiB of Wasm memory, excluding browser and file copies. Edge has been tested at 4 MiB only. WebKit used a stopped server because offline emulation also blocks Blob reads. |
| Other browsers | [Earlier page and measurements](guest-reader-checks.md#browser-matrix) include separate retail Firefox destination checks. Recheck on the release build. WebKit automation cannot qualify Safari. [iOS simulators](guest-reader-checks.md#safari-on-the-iphone-simulator) exercised the integrated verifier and Safari download prompt. Desktop Safari still needs the integrated tests. iOS Safari and Android Chrome are untested, with no run planned. |
| Download | After approval, the reader requests one ordinary plaintext download. **Download requested** says nothing about completion. The [destination trials](guest-reader-checks.md#destination-observations) observed replacement of a competing file, partial files and empty files after failures. Check the finished bytes outside the page. |

### Build identity and delivery

**These builds predate the [32 MiB limit](guest-feasibility.md#file-size-limit).** Record a new inventory for the final build. They used the working tree recorded in `503a902a0b22e1f10d376f30f216de76fd3614ba` before integration with main. The deployment provenance records the original base `a298a981825e6496631bb58ae700221977776f33`. To reproduce that provenance, apply the patch below on that base without committing it. Record new inventories for any other checkout. The table identifies the retained test builds after the Desktop delivery and deployment rehearsal. It makes no claim that an archived release or a deployed page exists.

| Input or output | SHA-256 |
| --- | --- |
| Code and test patch specified below | `8568fac2bf24c91fdba53e270b8c9aeefe0d970abefc3e9047f5852c5fae4c42` |
| Workspace Cargo.lock | `baae4f939df8a322463479c6d9a1d90d21107612107fdc15c2d0c3b95b90bba9` |
| Fuzz Cargo.lock | `2398c9ae21fe2d27ffefb1cc0ce03dbed4838cf994abe87b011865611f007f0c` |
| Local opt-in CLI | `a14e2155a4c32cae3ccea9451e1c81013ae299f915457fc84b792bb6d7b54a35` |
| Local opt-in Desktop | `9c3addc833cde16c35324858e0b58189c70080098ca3aa9f0a6df47285b531b1` |
| Self-contained index.html, 2,868,660 bytes | `29f1530571f287fc7bf69072d43d672e88489b2ece73fd992b7a6e0eec39d638` |
| headers.txt | `0b4a43dac6e1b327b9dd6e896dc943219fee6477c1f267e827818ff2af3967b3` |
| Staged reader SHA256SUMS | `e3801a42d39d699b70c03f4cf8ccfe218a3f736735bd8d305c6a8b68c2584717` |
| Staged hold SHA256SUMS | `0aa8c7a29c2f6ec0e8207bd213b500ad5d7e3ab7e79121690483a7cff85d1d11` |
| ZXing-C++ 3.2.3 source archive | `4d46b95dd4e9da3fe9496b102b3ed9f2369f03c64a02d50f6105fe26d1cb390e` |
| Verification Wasm before encoding | `0efe19fe412216157615d5f25a95aac387b1a8eafc7b582e11190778c43968fc` |

For comparison the Git tree after applying only this patch to the base is `b00167d192044c77aac6497177801c59ef92640f`. Markdown is outside this identifier. The [protocol and vector hashes](formats/interop-guest-v1.md#provenance) identify the frozen test inputs separately.

```sh
git diff --binary a298a981825e6496631bb58ae700221977776f33 503a902a0b22e1f10d376f30f216de76fd3614ba -- \
  .github Cargo.lock Cargo.toml apps compat crates infra/reader tests testdata \
  fuzz supply-chain rust-toolchain.toml ':(exclude)*.md' | shasum -a 256
shasum -a 256 target/guest-test/mooseoft target/guest-test/mooseoft-desktop \
  target/guest-reader/index.html target/guest-reader/headers.txt
```

[Rebuild and compare](../infra/reader/README.md#run-the-local-reader) using Emscripten 7.0.5. A fresh rebuild matched the reader bytes. The local server returned the expected page and headers and refused to start when either file differed from its inventory. A distributor could change all three. Same-origin checks cannot authenticate the deployment. The privacy tests used disposable loopback HTTPS with a test certificate.

**Isolated recovery.** A second checkout of the base with the exact code patch applied produced byte-identical [reader and hold packages](../infra/reader/DEPLOYMENT.md). Wrangler 4.177.0 ran locally with a disposable HTTPS certificate. Chrome 159, Playwright Firefox 146 and WebKit 26 each exercised reader → hold → restored reader on the same address. After the server stopped, the restored reader verified the 65,537-byte company case and downloaded exactly the expected bytes after approval. No public route, credentials or cloud permissions were used. Close previous tabs after a change. Restoration cannot recall a pair or remove a download.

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
| 14 | Partial | The [editable instructions, private key message and QR caption](../apps/desktop/src/guest_delivery.rs) use a common reference and fixed local test address. The private message asks for an independent address check. Recheck both channels with the approved HTTPS address. |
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
