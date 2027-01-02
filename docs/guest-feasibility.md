# Guest attachment feasibility

30 December 2026 · [Tracker #169](https://github.com/ricn/encrypter/issues/169) · [Proposed workflow](../ARCHITECTURE.md#guest-attachments-proposed) · [Threat model](threat-model.md#guest-attachments-proposed)

**Decision on [#169](https://github.com/ricn/encrypter/issues/169)** · Allow browser-managed downloads for verified guest plaintext. Guests need no installation. CLI and Desktop retain [exclusive publication](../ARCHITECTURE.md#opening-and-export) for files and directories, including encrypted attachments and recovery. The [wire draft](formats/guest-v1.md) and [input rules](formats/guest-inputs-v1.md) remain candidates. The original verification experiment uses signed v1 archives. The [candidate worker](#guest-candidate-worker) separately exercises synthetic guest attachments.

## File size limit

**Decision on 1 January 2027: one original file of up to 32 MiB.** Attachments can reach 33 MiB. The reader allows 128 MiB of WebAssembly memory and two minutes per check. This replaces the 4 MiB, 5 MiB, 32 MiB and 30-second trial values for [#171](https://github.com/ricn/encrypter/issues/171). Ordinary signed archives have no such limit. Guest files need one because the browser holds the whole attachment and the checked copy in memory.

Guest sharing is a browser feature, and desktop browsers are its test scope. **No physical phone or Android run is planned.** Describe iOS Safari and Android Chrome as untested, and never list them as supported on the strength of the results here. The earlier iPhone and simulator observations below used smaller files.

These single observations used the largest permitted file on macOS 27.0.1, Apple M4, 16 GiB, at `1fef021` plus the limit change. The [worker run](../tests/guest/test_candidate.py) measured checking and retry. The [privacy run](../tests/guest/test_privacy.py) measured Wasm memory and compared every downloaded byte, connected and disconnected.

| Browser | Check | Retry after cancellation | Peak Wasm memory |
| --- | ---: | ---: | ---: |
| Chrome 159.0.8154.113 | 1,194 ms | 640 ms | 79.8 MiB |
| Playwright Firefox 146.0.1 | 8,523 ms | 8,352 ms | 79.8 MiB |
| Playwright WebKit 26.0 | 668 ms | 598 ms | 79.8 MiB |

Selecting, checking and downloading the file raised Chrome's renderers from 310.0 to 434.9 MiB connected and from 322.3 to 431.8 MiB disconnected. The whole browser peaked at 800.6 and 815.9 MiB. The [sampling limits](#verification-and-download-memory) apply. Cancelling returned within timer precision, and a fresh worker then opened the same file.

On 2 January 2027 on Ubuntu 24.04.5 LTS (`x86_64`, 4-vCPU Intel Xeon, 15 GiB RAM) at `4016d27`, Edge 159.0.4402.72, retail Firefox 162.0.2 (via geckodriver 0.37.1) and Chrome 159.0.8154.112 completed the 32 MiB connected and disconnected privacy runs and 32 MiB destination suite ([Linux 32 MiB matrix](guest-reader-checks.md)). Peak Wasm linear memory was 79.8 MiB on all three; 32 MiB check/retry took 1,626 / 878 ms on Edge, 1,530 / 890 ms on Chrome and 1,041–1,096 ms on retail Firefox. Desktop Safari still has results at 4 MiB only.

## Local client trial

Follow the [local test guide](../infra/reader/README.md) to build the opt-in Desktop and CLI senders and run the standalone reader with synthetic inputs. Enter the guest key manually or [scan the code on a phone](../infra/reader/README.md#scan-a-key-from-a-phone) with the computer’s camera. The loopback server and the public sample site have separate builds. No changes to the hosted site are required.

The [integrated reader matrix](guest-reader-checks.md) records the exact build, network and storage checks, startup and memory measurements and what happened to downloads during conflicts, interruptions and low storage. The [Safari simulator runs](guest-reader-checks.md#safari-on-the-iphone-simulator) cover the integrated verifier, cancellation, history restoration and download confirmation. The sample experiments below used earlier builds.

The [guest handoff trial](guest-usability.md) covers Desktop and browser accessibility, the ten planned setups and aggregate scoring. Human trials are pending. The [release decision](guest-release.md) keeps guest sharing off.

## Decision still open for #174

Guest v1 keeps a fresh sender-generated key per attachment. [Browser-generated identities](https://github.com/ricn/encrypter/issues/208) are a separate proposal. The [design review](audits/2026-12-30-guest-v1.md) and [input review](audits/2026-12-30-guest-inputs.md) cover candidate 1. At `f21a99f` the specification, input rules, examples, vector index and independent reader still matched the reviewed hashes. The [compatibility run](formats/interop-guest-v1.md) reproduced the 14 pinned cases byte for byte and checked 21 fresh cases. All 210 access decisions passed.

Keep [#174](https://github.com/ricn/encrypter/issues/174) open. The reviews covered the earlier 4 MiB limits. Include the [32 MiB limit](#file-size-limit) in the next review. Finish the [desktop browser checks](#browser-evidence). Record the approved revision, vector set and remaining limitations together. Repeat the relevant review if a decision changes. The model-assisted review and synthetic experiments provide no release approval.

## Saving a verified file

[Issue #172](https://github.com/ricn/encrypter/issues/172) evaluates a local download. Check for offline readiness, the required worker, WebAssembly, Blob and object URL support and a usable download mechanism before asking for the key. If unavailable, explain **“This browser can’t download the decrypted file locally. Try a supported browser.”** Never upload the file or require a native save picker. Capability checks cannot predict every browser setting or policy.

1. Keep the staged bytes private through full verification, the signed guest role check and sender review. Cancellation, changed input, stale results and failed checks prevent handoff.
2. On **Download decrypted file**, release the exact approved bytes once. Use a local `application/octet-stream` Blob and suggest only the checked basename. Never preview, auto-open or stream unchecked bytes to a destination.
3. After issuing the request, say **“Download requested. Check your browser’s downloads.”** Report a detectable failure to issue the request. The browser handles path selection, collisions, renaming or replacement, cancellation and completion. The page cannot guarantee exclusive creation or a completed save.
4. Release the worker and application buffers. [Revoke the Blob URL](https://developer.mozilla.org/en-US/docs/Web/URI/Reference/Schemes/blob#memory_management) without interrupting the browser's use of it. Test that timing on each target. Require fresh verification and approval for a retry. The reader cannot cancel an already dispatched download or remove its history or partial files.

### Comparison with other mechanisms

The original experiment checked whether a browser could guarantee native exclusive publication. None of the APIs below established that guarantee. The revised contract ends at the approved download request.

| Candidate | Who controls the destination and what the page can establish |
| --- | --- |
| [Download](https://developer.mozilla.org/en-US/docs/Web/API/HTMLAnchorElement/download) | The browser and its settings control the path, conflict handling and progress. The page suggests a name and can say it requested a download. It cannot certify a new path or completion. |
| [Save picker](https://developer.mozilla.org/en-US/docs/Web/API/Window/showSaveFilePicker) | The user can select an existing file in the browser or OS dialog. An [exclusive writable stream](https://developer.mozilla.org/en-US/docs/Web/API/FileSystemFileHandle/createWritable) can lock a writer to that file and still replace it. A successful close does not prove the name was free. |
| Directory picker | The user grants access to a directory. [Getting a handle with creation enabled](https://developer.mozilla.org/en-US/docs/Web/API/FileSystemDirectoryHandle/getFileHandle) can open an existing file. A prior absence check races another writer. An empty file is also an occupied name. |
| [Origin-private file system](https://developer.mozilla.org/en-US/docs/Web/API/File_System_API/Origin_private_file_system) (OPFS) | Browser storage is invisible as an ordinary user file. Moving a staged entry there cannot deliver the file to the guest. Persistent browser staging also conflicts with the privacy requirement. |
| [System share sheet](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/share) | The OS and receiving app control where the bytes go. Handoff can expose plaintext to another service and gives the page no proof of exclusive local publication. |

### Browser evidence

The selected route is a local download on all targets. Phone rows record past observations. [No further phone runs are planned](#file-size-limit). The probe checks synthetic downloads without a production reader. [MDN compatibility data](https://github.com/mdn/browser-compat-data/blob/main/api/Window.json) and the [Chromium API guide](https://developer.chrome.com/docs/capabilities/web-apis/file-system-access) informed the picker comparison. Picker support does not determine download eligibility.

| Browser | Download evidence | Still to verify |
| --- | --- | --- |
| Desktop Chrome | 159.0.8154.113 (macOS, 4 & 32 MiB) and 159.0.8154.112 (Linux, 32 MiB) delivered empty and maximum files offline. Naming, races, low storage, interruption and forced paths tested. | Interactive prompts and user cancellation |
| Desktop Edge | 159.0.4402.72 (macOS 4 MiB; Linux 4 & 32 MiB) delivered empty and maximum files offline. Naming, races, low storage, interruption and forced paths tested. | Interactive prompts and user cancellation |
| Desktop Firefox | Playwright Firefox 146.0.1 (macOS, 4 & 32 MiB) and 162.0.1 delivered offline. Retail 162.0.2 (macOS 4 MiB; Linux 32 MiB) delivered offline with the server stopped. Naming, races, low storage and interruption tested. | Interactive prompts and user cancellation |
| Desktop Safari | [Safari 27.0.1 in Private Browsing](#desktop-safari-downloads) delivered both files with the server stopped. Permission cancellation, retry and naming conflicts tested. | Disconnected network, low storage and mid-write interruption |
| iOS Safari | [Both samples downloaded offline](#iphone-safari-downloads). Safari asked for confirmation and renamed the second file. Both SHA-256 values matched. | Out of test scope |
| Android Chrome | API review only, untested | Out of test scope |

To complete #172, repeat ordinary downloads in clean profiles with disposable data, offline after startup. Record the browser, OS, settings, user gestures and any extra steps. Test empty and maximum files, an occupied name, concurrent writers, user cancellation, low storage and interruptions. Independently compare completed bytes, inspect existing files and record leftovers. Separate those observations from page-visible results. Repeat with the integrated reader in [#187](https://github.com/ricn/encrypter/issues/187), including denial before handoff, retry, network and storage checks. No target is release-qualified by this probe alone.

### Try the download on a device

For the hosted test, see the [synthetic deployment and rollback guide](../infra/open/README.md). [open.mooseoft.com](https://open.mooseoft.com/) generates empty and 4 MiB samples locally after checking its worker and Wasm assets. It has no guest file or key input. Use the separate local probe below to exercise the preparation step.

1. Use a disposable OS account or device with an empty download folder. Copy just [download.html](../tests/guest/download.html) to an isolated local test origin. Use HTTPS or loopback. The page has no external assets, file input or key field.
2. Select **Check browser**. It starts a local Blob worker and validates an empty WebAssembly module. Only after the ready message, disconnect the network. The production reader must separately demonstrate that all its assets and the real verification worker are ready.
3. Select **Prepare empty file**. No download should start. Select **Download decrypted file** twice. Only one request should appear. Repeat with **Prepare 4 MiB file**. Both suggest `probe.bin`, so record any conflict handling before inspecting both files.
4. Compare both saved files with the expected bytes or SHA-256 hashes below. Record the page message separately from the browser's result.

The hosted and local tests use the same [sample bytes](../infra/open/sample.wat). The 4 MiB file contains bytes 0 through 255 repeated 16,384 times.

| Sample | Expected bytes | Expected SHA-256 |
| --- | ---: | --- |
| Empty file | 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 4 MiB file | 4,194,304 | `2b07811057df887086f06a67edc6ebf911de8b6741156e7a2eb1416a4b8b1b2e` |

In Chrome 159, Edge 159, Firefox 146 and WebKit 26, removing either Worker or Blob support prevented preparation. Replacing a prepared action invalidated the old button even if code retained it. Playwright WebKit's offline setting also blocked startup of a new Blob worker. For the download runs the worker check finished before switching offline. The earlier Playwright Firefox 162 run omitted this startup and retained-button check.

### Disposable save observations

[The save probe](../tests/guest/save.py) switches a disposable Playwright profile offline after loading its test page. It models review with synthetic bytes and deliberately leaves an invalidated button clickable. In Chrome, Edge, both Firefox builds and Playwright WebKit, decline, cancellation before handoff, file or key replacement and a late result each produced zero download requests and zero download events. An approved click dispatched a local Blob through a temporary link. A second click produced no extra download. Automation observed no remote request from the page during these checks.

The harness set Playwright to accept downloads into a temporary directory. No additional confirmation appeared. For both the empty Blob and the 4 MiB binary Blob, automation checked the suggested name `probe.bin` and every completed byte after the page revoked the URL and removed the link. The one-second cleanup delay is an experimental setting. The model omits the real worker, role and approval checks. These observations do not establish a universal safe delay, collision behavior or support for the integrated reader.

In Chrome, Edge, Firefox 146 and WebKit, forcing object URL creation to throw produced **Download request failed**. Restoring the API and clicking again did nothing. A newly staged and approved attempt worked. Every successful dispatch reported **Download requested**.

#### Default naming, limited storage and interruption

On 30 December 2026, Chrome, Edge and retail Firefox ran headless on an M4 Mac with macOS 27.0.1. Each trial used a fresh profile, a disposable destination and prompts off. Automation clicked the [sample page](../tests/guest/samples.html) buttons. Both suggested the same random name. Chrome and Edge used default Chromium download behavior and Playwright offline mode after startup. Firefox used geckodriver 0.37.1 with a temporary download directory and a proxy blocking external HTTP(S). For its ordinary and low-storage runs the loopback server also stopped after the page loaded.

| Observation outside the page | Chrome | Edge | Firefox |
| --- | --- | --- | --- |
| Empty file followed by 4 MiB | Kept both, added ` (1)` before the extension | Same | Kept both, added `(1)` without a space |
| Competing writer during a separate 4 MiB request | Kept the marker and renamed the download | Replaced the marker | Kept the marker and saved a separate file |
| Low storage after the empty file | Canceled, left a 1,245,184-byte `.crdownload` | Same | Left a second, renamed **zero-byte** file |
| Browser stopped mid-write after the empty file | Hidden 524,288-byte temporary file | Same | 65,536-byte `.part` |

All completed downloads matched the expected bytes. The original empty file survived both failure trials. The partial files matched the corresponding prefixes and remained after two seconds. Even with insufficient space the page reported **Download requested**. Interruption disconnected automation before a reliable page result. Warn about possible replacement and partial files. A suggested name, an entry in Downloads or a successful click cannot prove the file was saved.

For the race, create an 11-byte marker exclusively at Chromium's `Browser.downloadWillBegin` event or on first observing Firefox's `.part` file. For low storage, use a disposable 32 MiB HFS+ image with 1,273,856 bytes free before the second request. Detach and discard it afterward. Never fill a personal volume. For interruption, watch the isolated directory for a new file with a nonzero, incomplete prefix and stop only the disposable browser process. Inspect again after two seconds. These manual experiments depend on timing and browser settings.

#### Desktop Safari downloads

On 30 December 2026, Safari 27.0.1 (22625.1.29.11.28) ran in a private window on the same Mac. After the [sample page](../tests/guest/samples.html) loaded, the loopback server was stopped and confirmed unreachable. The Mac stayed connected. Each click prompted for download permission.

| Action | Safari and filesystem observations |
| --- | --- |
| Cancel the first empty download | Safari showed **Unknown stopped**. No sample file appeared. The page still said **Download requested**. |
| Click again and allow | The suggested name appeared in Downloads with zero bytes. |
| Request 4 MiB under the same name and allow | Safari inserted `-2` before the extension. The original empty file kept its file ID. The second file matched [all 4,194,304 expected bytes](#try-the-download-on-a-device). |
| Create an 11-byte file exclusively under a fresh suggested name while the [worker test](#desktop-safari-verification) permission prompt is open, then allow | The competing file retained its ID and bytes. Safari again added `-2` and delivered the exact 4 MiB marker. The page confirmed URL revocation. |

There was no additional save or replacement dialog and no observed preview or auto-open. The competing write took place during the permission prompt, before Safari started writing. Its outcome cannot guarantee collision safety during a write. Low storage and forced interruption still need a disposable environment.

#### iPhone Safari downloads

On 30 December 2026, a tester loaded [open.mooseoft.com](https://open.mooseoft.com/) in Safari on a physical iPhone and downloaded the empty and 4 MiB samples offline. The page suggested the same `.bin` filename for both. Safari asked for confirmation and renamed the second file. The tester found both downloads in the Files app and confirmed that their SHA-256 hashes matched the [expected values](#try-the-download-on-a-device).

To repeat the [hosted trial](../infra/open/README.md#try-it), wait for **Ready for offline use**, disconnect and keep the tab open. Tap **Download** once for each sample. In Shortcuts, run **Select File → Generate Hash (SHA256) → Copy to Clipboard** separately on each saved file and compare the full hashes.

The device model, iOS and Safari versions and download location were unconfirmed for this run. The result covers synthetic downloads only. The [signed v1 verifier trial](#physical-iphone-air) ran separately. Guest authorization and download of the reviewed plaintext still need an [integrated test](https://github.com/ricn/encrypter/issues/187).

#### Forced destination checks

[Playwright normally assigns a unique filename](https://playwright.dev/python/docs/api/class-download#download-path). For `--check-targets`, the harness uses [Chromium DevTools](https://chromedevtools.github.io/devtools-protocol/tot/Browser/#method-setDownloadBehavior) to force the suggested name inside a fresh temporary directory for each case. In Chrome and Edge on macOS, automation observed the following results for 4 MiB requests.

| Condition | State after the browser finished |
| --- | --- |
| A file already occupied the name | Replaced with the exact requested bytes |
| A competing writer exclusively created the file at the download start event | Replaced with the exact requested bytes |
| Automation requested cancellation at the start event | Browser reported cancellation, directory empty |
| An empty directory occupied the filename | Browser reported cancellation, original directory intact |

No additional files remained. The page reported **Download requested** in all four cases. Forcing a destination changes the browser's naming policy. The ordinary naming and mid-write trials above cover different conditions. Interactive cancellation in a browser dialog remains untested.

#### Private storage comparison

The optional OPFS comparison uses a unique private directory. It never opens a host picker. The OPFS measurements exercise handle semantics only. The [File System Standard](https://fs.spec.whatwg.org/#files-and-directories) leaves interactions with external applications to implementations.

| Exercise | Chrome and Edge | Firefox (both builds) and Playwright WebKit |
| --- | --- | --- |
| Request downloads offline | Both suggested names and both files matched | Same |
| Open an exclusive writer, then request another before close | Second writer raised `NoModificationAllowedError` | Second writer opened and was aborted |
| Write to that occupied entry | Original bytes until close, then replacement | Same |
| Check absence, let another tab create the file, open with creation enabled | Found competitor bytes and replaced them | Same |
| Move a complete stage onto an occupied name | Stage disappeared, destination replaced | Same |
| Abort after writing a prefix | New name remained empty, existing file kept original bytes | Same |
| Close the writing tab before closing the stream | New name remained empty, existing file kept original bytes | Same |
| Write a prefix then 1 MiB under a 64 KiB origin quota | `QuotaExceededError`. New name remained empty, existing file kept original bytes. | Untested |

Only automation could inspect the completed download. The remaining rows concern OPFS. Aborting a stream models cancellation after selection and the quota test limits browser storage. Neither tests OS dialog cancellation, a full host volume or a process crash. These observations explain the limits of direct writing. They do not predict how a browser handles files in Downloads.

### Firefox startup and worker loading on macOS

On macOS 27.0.1, Firefox 146.0.1 timed out before it opened the test page. Even a blank launch with a temporary profile and a separate `HOME` stalled. Firefox 162.0.1 reported a missing profile folder. Firefox also looks up shared application data outside the profile, consistent with [Playwright issue 42768](https://github.com/microsoft/playwright/issues/42768).

Pointing `CFFIXED_USER_HOME` at a fresh test directory let both builds start in about one second. The [harness](../tests/guest/browser.py) sets this and `HOME` only for Firefox on macOS. It creates the standard folders up front so macOS does not attach deletion restrictions that prevent cleanup. The 15-second timeout and browser protections stay in place. No change to the user's profile or permissions is required.

A separate worker check on Firefox 146.0.1 loaded the worker and fetched a local test asset, but the synchronous `importScripts()` request never reached Playwright's in-memory route. It failed with `NetworkError`. Firefox 162.0.1 routed all three requests. The [QR](../tests/guest/qr_probe.py) and [verification](../tests/guest/verify.py) probes now send each worker with its JavaScript dependency in one local response. The WebAssembly files still load separately.

## Running the Rust verifier

For [#171](https://github.com/ricn/encrypter/issues/171), the [test example](../crates/mooseoft-file/examples/guest_probe.rs) calls the existing [stream reader](../crates/mooseoft-file/src/envelope.rs) and [package verifier](../crates/mooseoft-file/src/package.rs), including the [identity signature checks](../crates/mooseoft-identity/src/signed.rs). By default the worker returns only status and resource measurements. The optional [download experiment](#verification-and-download-memory) adds a generated marker. A successful result here means the v1 file checks passed. There is no guest role, identity trust decision or plaintext export. Those decisions stay in [mooseoft-app](../crates/mooseoft-app/src/files.rs).

- The locked `wasm32-unknown-unknown` release check failed. The filesystem capability dependencies pull in `errno` and `io-extras`, `rand` pulls in `getrandom` without browser support, and the AWS-LC C build lacked target standard headers.
- `wasm32-unknown-emscripten` with Emscripten 7.0.5 built the same crates and AWS-LC with the existing lockfile. The experiment uses Emscripten's in-memory filesystem for input, a bounded Rust slice for private staging and the public recovery fixture for opening v1. A shipping reader must isolate portable verification from native selection, profiles, credentials, locks and publication. It must never ask for recovery words.
- The [worker](../tests/guest/worker.js) verified the [published file](../testdata/packages/signed-v1.moose) and synthetic single files. It rejected a collection, truncated final segment, modified content, changed manifest signature and changed root-signed membership. The last three changes were re-encrypted with valid stream authentication to reach the inner checks. A valid 16 MiB + 1 byte payload exhausted the staging limit. A synthetic input one byte over 17 MiB was refused before reading its buffer.

### Measurements

Base revision `a760ba8` plus this probe, Rust 1.101.0 release, Apple M4 with 16 GiB, macOS 27.0.1 arm64. The uncompressed module was 1,445,896 bytes plus 55,556 bytes of generated JavaScript. These are individual observations, rounded to milliseconds. Each input gets a new worker. Cold start measures the first worker through runtime readiness in a fresh profile. Subsequent columns measure Rust execution including fixture key derivation, verification and staging cleanup. Desktop runs used the [combined worker scripts](#firefox-startup-and-worker-loading-on-macos) and in-memory routes in Playwright 1.58.0, except Firefox 162.0.1 which used Playwright 1.66.1. Each browser ran separately. The earlier simulator measurement used loopback HTTP, separate scripts and synthetic blobs, with other builds running on the host.

| Runtime | Cold start | Empty | 4 KiB | 65,537 B | 1 MiB | 4 MiB | 16 MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chrome 159.0.8154.113 | 32 | 20 | 22 | 22 | 40 | 92 | 289 |
| Edge 159.0.4402.72 | 30 | 21 | 21 | 22 | 37 | 89 | 267 |
| Playwright Firefox 146.0.1 | 58 | 130 | 129 | 141 | 365 | 1,024 | 3,825 |
| Playwright Firefox 162.0.1 | 40 | 16 | 16 | 18 | 37 | 101 | 290 |
| Playwright WebKit 26.0 | 41 | 17 | 16 | 19 | 37 | 94 | 306 |
| Safari, iPhone 17 simulator, iOS 27.0 (24A434) | 297 | 36 | 30 | 36 | 63 | 168 | 542 |

Loading the 16 MiB case into the worker before Rust execution took another 5, 13, 10, 8, 5 and 18 ms respectively. All desktop builds passed all 16 cases. The simulator runs on the Mac. It establishes no phone memory or latency budget.

At `f21a99f`, retail Firefox 162.0.2 passed all 16 cases headless through geckodriver 0.37.1 on the same Mac. The [loopback test](#reproduce) used the same Wasm module as the iPhone run below. Cold start took 26 ms. Rust execution took 16, 15, 18, 39, 92 and 282 ms for the six sizes above. Loading 4 and 16 MiB added 2 and 8 ms. The slower Playwright Firefox 146 measurement did not recur here.

#### Desktop Safari verification

Safari 27.0.1 in Private Browsing passed all 16 [loopback cases](#reproduce) at `ef3ed4b` on macOS 27.0.1 (26A434), Apple M4 with 16 GiB. The Wasm digest matched the iPhone run below. The first worker started in 43 ms. Cancellation returned within timer precision, no result arrived in the next 500 ms and a fresh worker verified the public fixture.

| Signed v1 synthetic payload | Empty | 4 KiB | 65,537 B | 1 MiB | 4 MiB | 16 MiB stress |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Input loading (ms) | 1 | 1 | 1 | 0 | 2 | 6 |
| Rust execution (ms) | 16 | 16 | 17 | 35 | 84 | 279 |
| Wasm linear memory (MiB) | 8 | 8 | 8 | 8 | 8 | 22.1 |

A separate manual run used a temporary loopback page. Load the combined [verifier worker](../tests/guest/worker.js) and [QR worker](../tests/guest/qr_probe.js) with their Wasm assets. After both report ready, stop the server, confirm it is unreachable, run the [synthetic QR cases](#qr-experiment) and terminate the decoder. Copy the native probe's generated `4194304` fixture to a fresh `.moose` path and select it through Safari's file picker. Pass that `File` and `marker: true` to the ready verifier. Offer the generated [download marker](#desktop-safari-downloads) only after verification.

The disk-backed file took **1,004 ms to load** and **93 ms to verify**, with an 8 MiB Wasm heap. The input was 4,238,285 bytes. The table above used fetched Blobs. Allow for file loading when assessing latency. These single observations cannot establish a typical delay, total browser peak or operation with network connectivity disabled.

The [repeatable offline check](#verify-after-stopping-the-server) covers verification and the marker download with a preloaded Blob. It omits the QR and file picker steps of this Safari run.

#### Physical iPhone Air

On 30 December 2026, Safari 27.2 on an iPhone Air running iOS 27.2.1 passed all 16 cases in a complete foreground run. The first attempt ended in an unclassified failure. The repeat recorded one numeric result per case. It rejected the collection, four corruptions and both size violations. Cancellation returned within timer precision, no result arrived in the next 500 ms and a fresh worker verified the public fixture. This run covered signed v1 verification. The [iPhone Safari download trial](#iphone-safari-downloads) used separate synthetic files.

| First worker startup | Empty | 4 KiB | 65,537 B | 1 MiB | 4 MiB | 16 MiB stress |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 410 ms | 264 ms | 266 ms | 292 ms | 682 ms | 1,982 ms | 7,494 ms |

The trial used the probe at `92ba4e3`, WebAssembly SHA-256 `4b9b73990fe90dd9e45b5e90f20ecc15a90a543c8bd5ce4c5bd6133a42cc6f4a`. Each worker fetched its assets over local Wi-Fi. Startup includes that transfer. The remaining columns measure execution after input loading. Loading the 4 and 16 MiB cases added 6 and 15 ms. The 4 MiB case used 8 MiB of linear memory plus a 4,238,285-byte input buffer. Linear memory reached 23,199,744 bytes in the stress case. These are allocation counts. Total device peak, reclamation and export copies remain unknown.

#### Desktop memory and cancellation

**Memory and copies.** WebAssembly linear memory started at 8 MiB and stayed there through 4 MiB inputs. It grew to 23,199,744 bytes for the largest accepted case. The worker checked that MEMFS shared the 16,871,325-byte input buffer. Those two live allocations total 38.2 MiB. Budget another 16.1 MiB if the source is memory-backed. A separate export buffer would add another 16 MiB. These counts exclude engine overhead and any internal browser copies.

In a separate Chrome run, sampling the sum of the three renderer processes' resident sizes with `ps` approximately every 10 ms plus sampling overhead gave 318.2 MiB before the 16 MiB run, 358.1 MiB at the observed peak and 320.5 MiB half a second after cleanup. The same processes reached 359.1 MiB during cancellation and settled at 321.0 MiB. Sampling can miss peaks and count shared pages more than once. Physical mobile peaks remain unmeasured.

**Cancellation.** Terminate the worker immediately after it opens the stream and allocates its stage. Across the tested desktop browsers the terminate call returned within timer precision, no late result arrived during the next 500 ms and a fresh worker verified the public fixture. Termination time is not evidence of erasure or immediate memory reclamation.

#### Verification and download memory

On 30 December 2026 on the same Mac, the `f21a99f` [probe](../tests/guest/verify.py) ran a bad digest, a valid 4 MiB file, cancellation during a second verification and a fresh retry. Only successful verification made a download available. After Rust released its private stage, the worker generated a separate 4 MiB pattern and transferred the buffer to the page. The page terminated the worker and built an octet-stream Blob. One second after the click it revoked the URL and removed the link. Automation checked every downloaded byte. Neither rejection nor cancellation caused a download. This measures a possible transfer path without releasing fixture contents. The integrated guest verifier, actual stage lifetime and approval step still need measurement.

Chrome, Edge and Playwright Firefox 146 went offline after each new worker and Wasm runtime were ready, before the worker received the file. Playwright WebKit 26.0 failed a local Blob read with `NotReadableError` when switched offline at that point. The probe now reports an unreadable input immediately. In a separate WebKit run the harness blocked HTTP(S) during verification and enabled offline mode for the click. All four builds passed under those conditions. No HTTP(S) request was observed during verification. The updated harness also watches the click and URL cleanup. In Chrome, Playwright Firefox 146 and WebKit, an injected HTTP request at click time failed the check. The [retail Safari run](#desktop-safari-verification) successfully read a local file with the server stopped. Playwright offline emulation and a stopped server exercise different conditions.

Each cell gives the browser tree's resident memory **before / highest sampled during the operation / 500 ms after** in MiB. The first download starts after the bad digest. Chromium used the file picker in the harness. Retail Firefox used a separate WebDriver run after the 16 cases, fetched synthetic Blobs over loopback with external HTTP(S) blocked and checked the temporary destination after each click.

| Desktop build | First 4 MiB download | Cancel before transfer | Fresh 4 MiB download |
| --- | ---: | ---: | ---: |
| Chrome 159.0.8154.113 | 684.8 / 716.5 / 715.6 | 715.6 / 730.2 / 716.8 | 716.8 / 734.0 / 726.5 |
| Edge 159.0.4402.72 | 597.6 / 768.6 / 759.9 | 761.8 / 787.7 / 742.6 | 742.6 / 758.0 / 753.1 |
| Firefox 162.0.2 | 1964.2 / 1993.5 / 1980.4 | 1980.4 / 1985.2 / 1923.9 | 1923.9 / 1939.2 / 1956.4 |

The sampler ran `ps` every 10 ms plus collection time and summed resident sizes for the disposable browser and its current descendants. Chrome had seven processes, Edge six to ten and Firefox nine. Edge started additional processes during the first download, so its increase cannot be attributed to file copies. The harness reports renderer totals separately when the renderer set matches before and after the trial and each original renderer appears in every sample. If a renderer exits, the browser tree measurement remains available. Sampling can miss peaks, double-count shared pages and omit detached services. Memory can rise after the observation window. These values cannot establish a memory ceiling or erasure.

### Original trial limits

The [32 MiB decision](#file-size-limit) supersedes the sizes in this section. The enforcement steps still apply.

Use **4 MiB of original bytes, 5 MiB of attachment bytes and one 4 MiB private stage** on both ends for the next trial. This stays within the observed initial linear memory and leaves room to measure delivery copies. Keep one operation active. The 16 MiB run is a stress case. These are provisional budgets, pending real device, save and protocol review.

1. On the sender, check the pinned file size and bound actual bytes read, framing overhead and staged ciphertext with checked arithmetic. Refuse growth beyond either limit before publication or key disclosure.
2. On the reader, check the file size before materializing a buffer. Recheck in Rust, validate lengths before allocation, and count actual input and staged bytes through authenticated EOF. Stop on overflow or exhaustion.
3. For the trial, retain the v1 4,096-byte segment and 65,536-byte frame and signed-record ceilings. Budget at most 64 KiB of recipient header, two signed records, 1,024 content frames and 255 UTF-8 bytes for the original basename. Require the total caps even when individual fields fit. Confirm these budgets against the eventual guest design. No v1 limits change.

## Guest candidate worker

The [opt-in Rust exchange](formats/interop-guest-v1.md#rust-candidate-exchange) adds a separate experiment for [#171](https://github.com/ricn/encrypter/issues/171) and [#180](https://github.com/ricn/encrypter/issues/180). The [Wasm example](../crates/mooseoft-app/examples/guest_candidate.rs) runs the application’s signed guest role check without the platform crate, profile or contact history. A [single-use worker](../infra/reader/worker.js) loads only synthetic inputs into memory. Rust holds the checked bytes until the test simulates approval. A second approval cannot retrieve them again.

On 30 December 2026, [Playwright 1.58.0](../tests/guest/test_candidate.py) ran 22 fixed and 29 fresh trials per engine on macOS 27.0.1, Apple M4 with 16 GiB. Each trial used a new worker. The harness read the fixture into an ArrayBuffer, switched offline, then transferred the buffer and credential to the worker. Automation observed only the two expected worker startup requests per trial. Each approved download matched the expected name, length and SHA-256 outside the page. Refusal, decline and cancellation produced zero downloads. A new worker succeeded after cancellation. Both tests used public synthetic credentials. No real file or key went to a website.

The table reports single observations in milliseconds in the fresh run. The first column measures the first worker through Wasm startup. Verification starts at dispatch and ends at the review result. It excludes the initial file read and subsequent download. Other workspace checks ran on the same host.

| Runtime | First worker | Empty | 4 MiB | 4 MiB retry |
| --- | ---: | ---: | ---: | ---: |
| Chrome 159.0.8154.113 | 55 | 12 | 195 | 170 |
| Playwright Firefox 146.0.1 | 91 | 16 | 2,425 | 2,187 |
| Playwright WebKit 26.0 | 160 | 7 | 107 | 76 |

Wasm linear memory grew from 8 to 12.5 MiB for the maximum case. The in-memory filesystem and Rust input buffer can coexist with the private stage. After approval, the filesystem output, transfer buffer and download Blob can also add copies. Chrome’s seven-process tree measured **696.0 / 713.3 / 704.8 MiB** before, at the highest sample and 500 ms after the first 4 MiB trial. The corresponding figures were **708.8 / 728.0 / 710.8** for cancellation and **710.8 / 740.4 / 719.1** for retry. The [sampling limits](#verification-and-download-memory) apply. The test terminated the worker on the verification-start message and watched for late results for 500 ms. This cannot prove erasure or establish a mobile memory ceiling.

### Reproduce the worker experiment

Use the [Python exchange environment](formats/interop-guest-v1.md#reproduce-the-checks) with the [browser and Emscripten setup](#reproduce). The run used `a298a98` plus the candidate changes, Rust 1.101.0 and Emscripten 7.0.5. The 1,292,257-byte Wasm module had SHA-256 `9b6133f1f318f71142e5a27c0eda1478187dc0892eaf40c5aa32aaf6e088479b`.

```sh
cargo rustc --release --locked -p mooseoft-app --features guest-candidate --example guest_candidate \
  --target wasm32-unknown-emscripten -- \
  -C link-arg=-sSTACK_SIZE=2097152 -C link-arg=-sINITIAL_MEMORY=8388608 \
  -C link-arg=-sALLOW_MEMORY_GROWTH=1 -C link-arg=-sMAXIMUM_MEMORY=33554432 \
  -C link-arg=-sEXPORTED_FUNCTIONS=_main,_mooseoft_approve_sample \
  -C link-arg=-sEXPORTED_RUNTIME_METHODS=FS,callMain,HEAPU8 \
  -C link-arg=-sENVIRONMENT=worker
python3 -B tests/guest/test_candidate.py chrome
python3 -B tests/guest/test_candidate.py chrome --fresh --rss
```

Repeat both runs with `firefox`, `webkit` or an installed `msedge`. Omit `--rss` outside Chromium on macOS. This experiment used temporary profiles, simulated approval, synthetic QR payloads and automated download acceptance. It did not test Edge, retail Safari, physical phones, camera input, navigation races, the user-facing review or a deployed reader. Keep public activation blocked. To repeat it with the [current limit](#file-size-limit), set `MAXIMUM_MEMORY` to 134217728.

## Guest input checks

For [#174](https://github.com/ricn/encrypter/issues/174) the [reviewed input profile](formats/guest-inputs-v1.md) defines separate limits for scanning. The reader can accept typed or pasted credentials even on a device where scanning cannot meet those limits. No camera or QR decoder is needed for file verification. The [integrated scanner](guest-reader-checks.md#camera-follow-up) uses a separate build of ZXing-C++. The earlier experiment below measured a different decoder build.

### QR experiment

On 30 December 2026 on an Apple M4 running macOS 27.0.1, the [probe](../tests/guest/qr_probe.py) loaded a digest-pinned ZXing-WASM 3.1.9 build into an isolated [worker](../tests/guest/qr_probe.js). Playwright switched to offline mode after startup. Safari used a stopped loopback server. Segno 1.6.6 supplied version 5-M symbols with 73 dummy bytes, a four-module margin and six pixels per module. No guest secret, real camera or user file was involved. Each cell shows the longest of ten decoder calls in the [desktop configurations above](#measurements). Single and double symbols returned the correct byte strings and counts. Blank and noise frames returned zero results.

| Synthetic RGBA8 frame | Chrome 159.0.8154.113 | Edge 159.0.4402.72 | Firefox 146.0.1 | Firefox 162.0.1 | WebKit 26.0 | Safari 27.0.1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 640 × 480, one symbol | 7.7 ms | 7.6 ms | 7 ms | 4 ms | 6 ms | 9 ms |
| 1,280 × 720, one symbol | 2.7 ms | 2.5 ms | 11 ms | 3 ms | 2 ms | 2 ms |
| 720 × 1,280, one symbol | 2.4 ms | 2.1 ms | 12 ms | 3 ms | 2 ms | 2 ms |
| 1,280 × 720, two symbols | 2.8 ms | 2.4 ms | 13 ms | 3 ms | 2 ms | 2 ms |
| 1,280 × 720, blank | 2.4 ms | 2.2 ms | 10 ms | 3 ms | 2 ms | 3 ms |
| 1,280 × 720, synthetic noise | 4.2 ms | 3.8 ms | 34 ms | 5 ms | 4 ms | 4 ms |

The [private Safari run](#desktop-safari-verification) used the same pinned decoder, symbols and worker with the Wasm path relative to the temporary test directory. The server was stopped after startup. All 60 results matched the expected counts and payloads. Each set of ten calls reached a maximum of 22,282,240 bytes of linear memory.

The five Playwright runs reported 22,282,240 bytes of WebAssembly linear memory after each decode. The proposed 24 MiB decoder cap leaves 2.75 MiB above that observation. Two full-size RGBA8 frames use 7,372,800 bytes of the separate 8 MiB buffer allowance. A third would exceed it. The 200 ms deadline includes frame handling and delivery. A 200 ms minimum interval bounds admissions to five per second. The 30-second scan window follows [Desktop's public-code flow](../apps/desktop/src/device_code.rs) with a separate decoder and credential parser for guest secrets.

These are desktop measurements of individual decoder calls after startup. The probe constructs frames in memory and checks raw bytes. It does not enforce the production memory ceiling or scan lifecycle, test malformed symbols exhaustively or measure native camera buffers, total memory, permission handling, background suspension or track cleanup. A real decoder must enforce the budget before allocation. The test package is only a measurement tool. Before enabling Scan in a release, repeat with actual camera input, poor lighting, multiple codes, permission races and cancellation on a desktop or laptop camera.

### File and scanner decisions

The [offline tests](../tests/guest/test_inputs.py) run the [input examples](../testdata/guest/inputs-v1.json) against a [test-only model](../tests/guest/input_profile.py) and the existing candidate credential and basename parsers. They check frame sizes and deadlines, stale replies, ambiguous and malformed payloads, suffix and prefix exclusions, short reads, OS metadata decisions and mismatched lengths. A macOS run also changed the mode of a disposable open file after replacing its path. The original handle reflected the changed mode.

The model uses synthetic Windows attributes and Unix modes. Future [creation](https://github.com/ricn/encrypter/issues/181) and [reader](https://github.com/ricn/encrypter/issues/177) checks must exercise actual handles, links, streams, metadata changes at commit and correctly signed blocked files through both clients and browser review. Check that refusal releases no data and leaves trust unchanged.

### Reproduce the input checks

Use the [candidate Python environment](formats/interop-guest-v1.md#reproduce-the-checks). Only the optional browser experiment requires the extra packages below. Prepare the archive once. The probe verifies its SHA-256 before loading any code. All browser assets are served locally from memory.

```sh
python3 -B tests/guest/test_inputs.py
python3 -m pip install segno==1.6.6 playwright==1.58.0
python3 -m playwright install firefox webkit
mkdir -p target
npm pack zxing-wasm@3.1.9 --ignore-scripts --pack-destination target
python3 -B tests/guest/qr_probe.py chrome target/zxing-wasm-3.1.9.tgz
python3 -B tests/guest/qr_probe.py msedge target/zxing-wasm-3.1.9.tgz
python3 -B tests/guest/qr_probe.py firefox target/zxing-wasm-3.1.9.tgz
python3 -B tests/guest/qr_probe.py webkit target/zxing-wasm-3.1.9.tgz
```

For the second Firefox run, use a separate Python 3.12 environment with Playwright 1.66.1 and Segno 1.6.6. Run `python3 -m playwright install firefox` in that environment and repeat the same Firefox commands. Use the [matching browser for each Playwright version](https://playwright.dev/python/docs/browsers).

## Reproduce

Run from the repository root with the pinned Rust toolchain. The ordinary package tests cover the native fixture and staging checks offline. The browser probes are opt-in. Use Python 3.9 or later with Playwright 1.58.0 and its Firefox and WebKit builds, local Chrome and Edge installs for their respective runs and an activated [Emscripten SDK](https://emscripten.org/docs/getting_started/downloads.html) 7.0.5. Install the Rust target once with `rustup target add wasm32-unknown-emscripten`. The save probe can run independently without Rust or Emscripten.

```sh
cargo test --locked --release -p mooseoft-file
cargo build --locked --release -p mooseoft-file --example guest_probe
cargo rustc --release --locked -p mooseoft-file --example guest_probe \
  --target wasm32-unknown-emscripten -- \
  -C link-arg=-sSTACK_SIZE=2097152 -C link-arg=-sINITIAL_MEMORY=8388608 \
  -C link-arg=-sALLOW_MEMORY_GROWTH=1 -C link-arg=-sMAXIMUM_MEMORY=33554432 \
  -C link-arg=-sEXPORTED_RUNTIME_METHODS=FS,callMain,HEAPU8 \
  -C link-arg=-sENVIRONMENT=worker

for browser in chrome msedge firefox webkit; do
  python3 -B tests/guest/save.py "$browser"
  python3 -B tests/guest/verify.py "$browser"
  python3 -B tests/guest/verify.py "$browser" --handoff
done
python3 -B tests/guest/verify.py chrome --rss
python3 -B tests/guest/verify.py chrome --rss --handoff
python3 -B tests/guest/verify.py msedge --rss --handoff

# Optional forced destinations inside disposable Chromium test directories
python3 -B tests/guest/save.py chrome --check-targets
python3 -B tests/guest/save.py msedge --check-targets

# Optional comparison against browser-private file handles
python3 -B tests/guest/save.py chrome --compare-opfs
python3 -B tests/guest/save.py msedge --compare-opfs
python3 -B tests/guest/save.py firefox --compare-opfs
python3 -B tests/guest/save.py webkit --compare-opfs
```

The [desktop harness](../tests/guest/browser.py) intercepts asset requests and uses temporary profiles. The Edge measurements used the signed macOS binary from an extracted package with Playwright’s executable path set explicitly. The commands above use the installed channel. Browser helpers can run outside the profile. Use a disposable OS account for isolation. The [verification runner](../tests/guest/verify.py) generates disposable inputs and checks all 16 outcomes. The optional `--handoff` run checks [four transfer outcomes](#verification-and-download-memory). Use `--rss` separately on Chromium browsers with the DevTools process list and macOS `ps`. For the failed bare target check, use `cargo check --release --locked -p mooseoft-file --target wasm32-unknown-unknown --keep-going` with that Rust target installed.

Run `python3 -B tests/guest/test_device.py` for the local server and memory accounting checks. For a desktop browser or simulator, use `python3 -B tests/guest/verify.py serve` and open the printed loopback address. For a phone on a trusted private network, pass the Mac's specific private IPv4 address, for example `python3 -B tests/guest/verify.py serve --bind "$(ipconfig getifaddr en0)"` when Wi-Fi uses en0. The random path is temporary. Stop with Ctrl+C or let it expire after one hour.

1. Open the address in the browser and keep the tab visible. The [benchmark](../tests/guest/simulator.html) loads synthetic fixtures and a fresh worker per case. Capture the result table, device, OS and browser version. The reusable server accepts no result uploads.
2. Select **Continue to the download test**. When the [sample page](../tests/guest/samples.html) loads, disconnect the network. Test browser cancellation if offered, then the empty and 4 MiB samples. Keep both files and decline any replacement. Record prompts, renaming, previews, sizes, errors and leftovers separately from the page message. Compare with the [independent byte expectations](#try-the-download-on-a-device).
3. Reconnect after the test. This temporary HTTP server is for synthetic observations only. It cannot establish HTTPS readiness, trust in the deployment or offline operation of a complete reader. Repeat the secure-context check separately before qualifying a browser.

### Verify after stopping the server

The [offline page](../tests/guest/offline.html) loads a synthetic signed v1 file with a 4 MiB payload and starts the Rust verifier in a worker. It waits for a click before sending the Blob to the worker. The download uses a separate test pattern generated inside the worker. The page accepts no files or keys and receives no plaintext from the fixture.

1. After the builds above, run `python3 -B tests/guest/verify.py serve`. Open the printed address in a disposable browser profile and select **Try verification with the server stopped**. To skip the benchmark, append `offline.html` to the printed address.
2. Wait for **Ready to disconnect**. You can cancel while the sample loads. If the transfer takes longer than 15 seconds, the page stops the request. Reconnect and reload to retry.
3. Stop the server with Ctrl+C. Keep the tab visible and select **Verify sample** within two minutes. Record the result, timings and WebAssembly heap size. The heap excludes other browser memory.
4. Only a verified sample should offer **Download marker**. Select it once. Check the browser's downloads and compare the file with the [independent 4 MiB byte expectations](#try-the-download-on-a-device). Record the browser result separately from the page's request message.

Run `python3 -B tests/guest/test_offline.py chrome` with the same Playwright setup as above. Repeat with `msedge`, `firefox` and `webkit`. The [automated check](../tests/guest/test_offline.py) watches requests from navigation through download cleanup. It allows each expected startup asset once and shuts down the loopback server before verification. Chrome, Edge and Firefox also use Playwright offline mode. WebKit runs with the server stopped because [offline emulation prevents local Blob reads](#verification-and-download-memory). Stopping the server leaves the device's network settings unchanged.

On 30 December 2026, Chrome 159.0.8154.113, Edge 159.0.4402.72, Playwright Firefox 146.0.1 and Playwright WebKit 26.0 each passed six cases with the server stopped and two simulated stalls at `d94891c` on an Apple M4 with macOS 27.0.1.

- A simulated stalled fetch stopped on timeout or explicit cancellation. Neither case started a worker.
- After a simulated 20-second delay, verification succeeded. Two clicks on the same button produced one download request and one file. Every byte matched after the page revoked the object URL and removed the link.
- Automation saw no download link clicks or browser download events after a bad digest, cancellation before or just after dispatch to the worker, simulated expiry or a simulated page hide. The page hide test clicked a retained reference to the old button.
- Automation observed no network request after readiness. In separate runs, all four browsers caught an extra request at readiness or at download, a different fixture and omitted calls to send the input, terminate the worker or revoke the download URL.
