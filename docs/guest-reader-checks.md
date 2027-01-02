# Guest reader privacy and download checks

30 December 2026 · [#187](https://github.com/ricn/encrypter/issues/187) · [Tracker #169](https://github.com/ricn/encrypter/issues/169) · [Earlier feasibility tests](guest-feasibility.md) · [Client exchange](formats/interop-guest-v1.md#integrated-client-exchange)

**Keep public activation on hold.** The integrated candidate opened verified files offline on four desktop configurations. Each completed both runs with zero observed processing requests and no entries in the inspected application stores. The browser can overwrite a competing file or leave an incomplete download. The review screen now warns about both outcomes.

The [30 December decision in #169](https://github.com/ricn/encrypter/issues/169) supersedes the earlier requirement in #187 that a browser guarantee an untouched destination. After approval, the reader can say **Download requested** and direct the guest to Downloads. It cannot certify success, exclusivity or cleanup of a partial file. Native CLI and Desktop publication still requires a new path.

**1 January 2027 · 32 MiB files.** Chrome 159, Playwright Firefox 146 and WebKit 26 repeated the privacy and exchange checks with the [new size limit](guest-feasibility.md#file-size-limit), connected and disconnected. Each opened and downloaded the largest file exactly with zero observed processing requests. Chrome also repeated the [destination tests](../tests/guest/test_destinations.py) with their 4 MiB sample and replaced the competing file again. Results below this line used the earlier 4 MiB limit unless noted. Phones are [outside the test scope](guest-feasibility.md#file-size-limit).

**2 January 2027 · Linux 32 MiB Edge, retail Firefox and Chrome.** On Ubuntu 24.04.5 LTS (`x86_64`, Linux 6.12.120+, 4-vCPU Intel Xeon, 15 GiB RAM) at `4016d27` with Rust 1.101.0, Emscripten 7.0.5 and ZXing-C++ 3.2.3 (rebuilt and verified with `--check`: `index.html` 2,868,611 bytes SHA-256 `7bb271be0594b0875b76deaed86c02b088b5c37127eeda828c6d0f6078db9892`, `headers.txt` SHA-256 `a746cb0ad15d7761a66a9ce8954cdc9c07c5ed5e8d5d996597ed3e6b8e421553`, embedded `guest_candidate.wasm` SHA-256 `95d08d2ba23853377f43b5dfa85b459695d8ac499fddb6b7f4fad7b3d99c18c5`), Edge 159.0.4402.72, retail Firefox 162.0.2 (via geckodriver 0.37.1 with a manual proxy denying external HTTP(S)) and Chrome 159.0.8154.112 completed the 32 MiB connected and disconnected privacy runs and the 32 MiB destination suite.

| Browser (Ubuntu 24.04.5 x86_64) | Startup ms (conn / disc) | 32 MiB Wasm MiB | 32 MiB browser-tree peak RSS MiB (conn / disc) | 32 MiB destinations (occupied · race · low · cancel · interrupt) |
| --- | ---: | ---: | ---: | --- |
| Edge 159.0.4402.72 | 382 / 375 | 79.8 | 1,254.7 / 1,255.0 | Separate exact · replaced marker · 524,288 B partial · no new file · 815,104 B partial |
| Retail Firefox 162.0.2 | 227 / 218 | 79.8 | 1,338.6 / 1,343.2 | Separate exact · preserved marker, separate exact · no leftover file · untested (no CDP cancel) · 163,840 B `.part` |
| Chrome 159.0.8154.112 | 371 / 321 | 79.8 | 1,209.6 / 1,211.5 | Separate exact · replaced marker · 524,288 B partial · no new file · 462,848 B partial |

All three passed mixed-script, stale-asset, parameterized-URL and observer fault controls, refused 33 MiB + 1 byte before key entry, observed zero processing requests and zero entries across all eight inspected stores, passed the real 60-second URL cleanup timer and delivered all 33,554,432 bytes exactly on both passes. Retail Firefox 162.0.2 verified 32 MiB in 1,041 ms connected / 1,096 ms disconnected (cancel click 1 / 4 ms) and also passed the offline [download probe](../tests/guest/download.html). Edge 159 and Chrome 159 additionally passed [worker fresh checks](../tests/guest/test_candidate.py) (32 MiB check/retry: Edge 1,626 / 878 ms; Chrome 1,530 / 890 ms), personal and company [CLI reader checks](../tests/guest/test_reader.py), [accessibility checks](../tests/guest/test_accessibility.py), [synthetic and virtual-camera checks](../tests/guest/test_camera.py) (Edge decode 12 ms, Chrome 12 ms) and [save/OPFS checks](../tests/guest/save.py). Non-`low` 32 MiB destination trials used a separate 48 MiB `tmpfs` mount so Chromium wrote chunk-by-chunk rather than renaming from `/tmp`; `low` used the isolated 8 MiB `tmpfs` with ~512 KiB free. Every pre-existing marker kept its inode and bytes outside the Chromium `race` replacement, and every non-empty partial file matched the expected prefix.

## Camera follow-up

The [current test build](guest-release.md#build-identity-and-delivery) adds **Scan QR** after a guest attachment is selected. Its response permits the camera on the reader’s own origin and denies microphone access. Typing and pasting need no camera. Both workers are embedded. The decoder takes one packed frame at a time in a fixed 24 MiB Wasm memory. At the maximum resolution the canvas and one transferred plane hold 7,372,800 bytes of pixels. These limits exclude the browser’s internal video and graphics buffers. See the [scan budget](formats/guest-inputs-v1.md#hard-limits-per-scan).

On the same Mac, Chrome 159, Playwright Firefox 146 and WebKit 26 passed the [offline camera tests](../tests/guest/test_camera.py) using synthetic video. The verifier received a scanned credential after the tracks stopped. Review required separate download approval. The resulting bytes matched the source, with no observed network requests or application storage entries. The macOS [exchange test](../apps/desktop/src/tests/guest_exchange.rs) also sent a GPUI clipboard PNG through a simulated tilted phone display for the maximum-size company case.

- Denied access left text entry usable. The suite canceled pending permission, stopped late tracks and exercised extra tracks, Escape, blank Enter, switching to typing, changing files, a hidden tab, page teardown and simulated restoration. No old result opened review.
- Oversized frames, an invalid pixel span, stalled or late replies, multiple codes, structured append, a URL, a compact key, trailing bytes, a bad checksum, a different pair’s key and an invalid signed binding produced no download.
- Chrome also used its own capture API with a virtual video device and a permission grant in a disposable profile. Two runs timed out during concurrent builds and tests. The second stopped before the first frame reached the decoder. A standalone rerun and six timed repeats succeeded. The repeats took 6–7 ms from submitting the synthetic frame to receiving a key. The cause of the intermittent delay remains unconfirmed. Keep the 200 ms frame deadline and check for timeouts under load with a physical camera.

Follow the [phone walkthrough](../infra/reader/README.md#scan-a-key-from-a-phone) with a real phone and laptop. Test autofocus, glare, low light, cropping, messaging-app compression, camera disconnection, the actual permission prompt and camera indicator, and a switch to manual entry. Check that the OS releases capture on every exit. The tests above used neither a physical camera nor a real messaging service.

## Tested build

The [original matrix](#browser-matrix) describes the earlier #187 build. The [simulator follow-up](#safari-on-the-iphone-simulator) covers the integrated candidate. The [accessibility follow-up](guest-usability.md#automated-evidence) records the rebuilt document and header hashes and the connected and disconnected privacy reruns.

The Apple M4 Mac ran macOS 27.0.1 (26A434) with 16 GiB RAM. The checkout was `a298a981825e6496631bb58ae700221977776f33` plus local guest changes. The [local build](../infra/reader/build.py) used Rust 1.101.0, the workspace lockfile and Emscripten 7.0.5. Rebuilding with `--check` matched all bytes.

| Candidate asset | SHA-256 |
| --- | --- |
| Self-contained document, 2,393,589 bytes | `dc6d3114855f3230e599a2be0c0c21a399c0328000f7d9cc50139d2cddb00384` |
| Response headers | `5e09bb201a6e5d194b3765132ad8b951805b0472e6aca5d731ae089ea62fbf5a` |
| Embedded Wasm before encoding | `0efe19fe412216157615d5f25a95aac387b1a8eafc7b582e11190778c43968fc` |

The runner used the exact document and header inventory over loopback HTTPS with an ephemeral self-signed certificate accepted in that test context. It compared each served document and header to disk. The script, worker and Wasm ship inside the document. The policy blocks network connections and framing, permits Blob workers, disables camera access and specifies no storage of the response. A party able to change the delivered code can change its checks too. These tests give no assurance about a future public origin, certificate or deployment permissions.

## Browser matrix

The first timing in each pair covers navigation through the first enabled file chooser with the server available. The second covers a fresh profile before disconnection. Both include the startup worker and its termination. The two samples per row describe this machine during testing. The measured Wasm column gives the largest reported linear memory at review, excluding JavaScript, the filesystem outside Wasm, Blob copies and browser overhead.

| Browser | OS | Startup in ms | Wasm MiB | Integrated evidence |
| --- | --- | ---: | ---: | --- |
| Chrome 159.0.8154.113 | macOS 27.0.1 | 204 / 275 | 12.5 | Privacy, offline mode, exact downloads and destination tests |
| Edge 159.0.4402.72 | macOS 27.0.1 | 455 / 435 | 12.5 | Privacy, offline mode, exact downloads and destination tests |
| Playwright Firefox 146.0.1 | macOS 27.0.1 | 179 / 150 | 12.5 | Privacy, offline mode and exact downloads |
| Firefox 162.0.2 | macOS 27.0.1 | Unmeasured | Unmeasured | Destination tests with the server stopped |
| Playwright WebKit 26.0 | macOS 27.0.1 | 234 / 242 | 12.5 | Privacy and exact downloads with the server stopped |
| Safari 27.0.1 | macOS 27.0.1 | Unmeasured | Unmeasured | Automation disabled. [Earlier sample only](guest-feasibility.md#desktop-safari-downloads) |
| Mobile Safari | iOS 27.0 simulator, iPhone 17 | Unmeasured | Unmeasured | Readiness only in this run. [Later integrated tests](#safari-on-the-iphone-simulator) |
| iOS Safari | Physical iPhone | Unmeasured | Unmeasured | [Earlier sample only](guest-feasibility.md#iphone-safari-downloads) |
| Android Chrome | Physical Android | Unmeasured | Unmeasured | No integrated measurements |

In a separate run during a simulator boot and Rust compilation, Firefox exceeded the harness's original 10-second wait for review. The harness now allows the reader's own 30-second timeout to fire first. Both runs passed on retry with startup times of 2,495 and 292 ms. The original simulator run used the loopback HTTP server. Its automation timed out during setup and the run ended after visually confirming readiness.

For the 4 MiB selection through completed download, the [macOS sampler](../tests/guest/verify.py) observed the following peaks in MiB. It polls the process tree about every 10 ms plus the time for `ps`. These sums include shared pages and other browser allocations and may miss short peaks. No total memory bound for mobile or other engines follows from them.

| Browser | Renderer peak, connected / disconnected | Browser tree peak, connected / disconnected |
| --- | ---: | ---: |
| Chrome | 302.6 / 208.9 | 616.6 / 398.8 |
| Edge | 301.6 / 173.8 | 619.3 / 320.5 |

This build allowed one regular file of up to 4 MiB, a 5 MiB attachment and up to 32 MiB of Wasm linear memory. The reader refused 5 MiB plus one byte before key entry. The [exchange suite](formats/interop-guest-v1.md#integrated-client-exchange) covers the creation ceiling and segment boundaries. Missing worker, URL cleanup or download support blocked selection. API presence cannot guarantee that browser settings permit the final write.

## Observations during processing

- In a fresh profile the only allowed network operation was one document GET per actual page load. Attachment selection, denied paste, key entry, a mismatched key, cancellation, retry, review and download required no network. The connected pass also navigated away from review, returned using Back and reloaded with a populated key field. Both passes exercised same-document history traversal and simulated a persisted page restore. The old action released nothing. A real browser may reload on Back.
- At each checkpoint the [observer](../tests/guest/observe_reader.js) checked cookies, local and session storage, IndexedDB enumeration, Cache Storage, service worker registrations, origin-private files, the address and history state. All four engines exposed these checks. No application entries appeared. These observations cover page and context events and accessible stores. They cannot exclude OS traffic, memory remnants, browser-managed history, downloads, extensions or crash reports.
- In the original #187 build the observer denied programmatic camera and clipboard calls. The reader attempted neither. A paste without usable data left manual retry available. That build disabled camera capture. [Direct QR payload checks](../tests/guest/test_candidate.py) exercise the worker only. See the [later camera results](#camera-follow-up) for capture and cleanup.
- Workers terminated and worker URLs were revoked on cancellation, failure, handoff and simulated page exit. An empty download exercised the real 60-second URL cleanup timer. The maximum download exercised immediate cleanup on exit. Both completed files matched every expected byte outside the page. A failed check, cancellation or stale review produced no download. WebKit can report an aborted local Blob load when cancellation beats worker startup.
- A separate profile deliberately introduced a mismatched script, storage entry, unreleased URL, clipboard call and unexpected navigation. The checks detected each fault. Removing or damaging any inventory member stopped the server before it listened. A mismatched script left the controls disabled and the static reload instructions visible.

## Destination observations

These runs used the integrated reader in separate headless browser profiles with prompts off and default browser naming. The server stopped after readiness. Chrome and Edge also used offline mode. Retail Firefox used geckodriver 0.37.1 with a proxy denying external HTTP(S). Each row used a fresh temporary directory. The race started empty. The other cases first downloaded an empty file under the same suggested name. The original empty file kept its file ID and bytes throughout.

| Filesystem after the 4 MiB request | Chrome | Edge | Firefox 162.0.2 |
| --- | --- | --- | --- |
| Occupied name | Separate complete file | Separate complete file | Separate complete file |
| New competing file during download | Replaced marker | Replaced marker | Preserved marker, saved separate file |
| Low space | 1,245,184-byte `.crdownload` | 1,245,184-byte `.crdownload` | Second zero-byte file |
| Browser stopped during write | 163,840-byte `.crdownload` | 262,144-byte `.crdownload` | 98,304-byte `.part` |
| Cancellation requested at the browser download event | Completed before cancellation took effect | Completed before cancellation took effect | Untested |

Every complete file matched the original. Every nonempty partial file matched the corresponding prefix. The page reported **Download requested** even when the disk lacked space. A stopped browser gave no reliable page result. The race and interruption outcomes depend on timing. No guarantee about future destination behavior follows from a preserved marker.

## Integrated Chrome and Edge downloads

On 30 December 2026 Chrome 159.0.8154.113 and Edge 159.0.4402.72 ran the [current reader](guest-release.md#build-identity-and-delivery) from `8feea73` on macOS 27.0.1, Apple M4, 16 GiB. The document and header digests match the simulator run below. The [destination tests](../tests/guest/test_destinations.py) used six fresh headless profiles per browser with prompts off, default browser naming, a stopped server and browser offline mode. The test clicked **Download decrypted file** after review. It checked the actual directory independently.

| Action | Chrome | Edge |
| --- | --- | --- |
| Empty file | Exact, zero bytes | Exact, zero bytes |
| 4 MiB with an occupied name | Original intact, separate exact file | Original intact, separate exact file |
| Create a competing file exclusively during the write | Replaced marker with exact file | Replaced marker with exact file |
| Leave 1 MiB free | Canceled, 1,048,576 bytes remained | Canceled, 1,048,576 bytes remained |
| Cancel at the browser download event | Canceled, no new file | Canceled, no new file |
| Interrupt the browser after observing 32,768 bytes | 131,072 bytes remained | 262,144 bytes remained |

Each partial file matched the expected prefix. The pre-existing marker kept its bytes and file ID in every trial that started with one. The competing file was created **after** the browser started writing. Its replacement, the partial sizes and whether cancellation wins are timing-dependent. The page reported **Download requested** even when the browser canceled. There was no reliable page result after process interruption.

Edge also completed the [49 exchange cases](formats/interop-guest-v1.md#integrated-client-exchange), keyboard checks and the [isolated HTTPS rollback](../infra/reader/DEPLOYMENT.md). Connected and disconnected privacy runs observed zero processing requests or application storage entries. Readiness took 184 and 160 ms. The reported Wasm peak was 12.5 MiB. Sampled renderer peaks were 366.1 and 367.4 MiB and whole-browser peaks were 807.0 and 785.1 MiB, respectively.

Two Edge virtual camera attempts timed out before submitting a frame while other tests were running. Two subsequent standalone suite runs reached review, stopped capture and passed. The cause remains unconfirmed. A [deterministic camera test](../tests/guest/test_camera.py) advances the test clock by 200 ms during pixel capture. Chrome, Edge, Playwright Firefox 146 and WebKit 26 discarded the frame before worker transfer, stopped capture, returned focus to the key field and accepted a typed retry. Keep physical-camera and loaded-system checks open.

## Safari on the iPhone simulator

On 30 December 2026 the [integrated candidate at 88582fd](https://github.com/ricn/encrypter/commit/88582fdd3d9992247c0b4a237e44199000cc8edc) ran on iPhone 17 simulators in Xcode 27.0 on an Apple M4 Mac with 16 GiB and macOS 27.0.1. The [current reader](guest-release.md#build-identity-and-delivery) had document SHA-256 `75679b70d12556d6fb3aaf35d23eb11781fd93abf1f4edb1a63a14425c24f4e7` and header inventory SHA-256 `2d8710c77917093274e97bd05c44a61871b60c78089155d9f27ab2230c079fe7`. The loopback HTTP server stopped at readiness, before file selection. The simulator still had its network connection.

### Verification and cancellation

On fresh simulators the file chooser was enabled within 4,135 ms of navigation on iOS 26.2 (23C54) and 3,315 ms on iOS 27.0 (24A434). The maximum Wasm heap reported by the verification worker was 12.5 MiB. Each cell gives the elapsed time in milliseconds followed by combined host resident memory (RSS) in MiB before the test, at the highest sample during it and 500 ms after it.

| Original bytes and action | iOS 26.2 · ms and RSS | iOS 27.0 · ms and RSS |
| --- | ---: | ---: |
| Empty · review | 114 · 1080.7/1305.6/1486.4 | 184 · 1261.0/1374.6/1376.0 |
| 65,536 · review | 135 · 1486.2/1618.3/1319.3 | 111 · 1376.0/1383.5/1384.4 |
| 65,537 · company review | 123 · 1437.0/1508.8/1489.9 | 90 · 1384.4/1388.8/1423.0 |
| 4 MiB · wrong key | 115 · 1495.8/1712.2/1121.9 | 170 · 1427.5/1778.1/1780.6 |
| 4 MiB · cancel during verification | 107 · 1121.9/1127.0/1123.3 | 80 · 1748.1/1913.9/1929.1 |
| 4 MiB · retry and review | 237 · 1123.3/1134.0/1132.4 | 259 · 1929.3/2096.6/1941.4 |

The [runner](../tests/guest/simulator.py) sets the file input through Safari WebDriver and enters a synthetic key in the page. Timing runs from **Check file** to the first observed review, error or cancellation, polling every 5 ms. The memory window starts before file selection and includes cleanup through 500 ms after returning to key entry. The sampler sums MobileSafari and the same simulator’s WebContent, Networking and GPU processes every 10 ms plus the time for `ps`. Other tabs and services can contribute, shared pages can count twice and short peaks can be missed. These are host observations. They establish no phone memory budget.

On both runtimes, the review showed the expected name and size with **Go back** focused. A wrong key produced an error. Cancellation fired at the worker’s verifying message. Retry succeeded. After each refusal or return from review, the [observer](../tests/guest/observe_reader.js) found no active worker, live object URL, download request or entry in the inspected application stores. These checks cover application state. They cannot establish memory erasure.

During a separate 4 MiB review the runner navigated to a blank page and used **Back** with the server stopped. Both browsers reported an actual persisted page restore. The file, key and review fields were clear. Clicking the previous download control produced no request. This run used no network capture and the observer was installed after startup. Repeat the network and storage audit on the final origin.

### Files and native download confirmation

A separate iOS 26.2 run used native taps and typing. In a fresh simulator without a signed-in account, put the synthetic attachments in **On My iPhone**. Open the reader, stop the server at readiness and check that the address is unreachable. Use **Choose file → Choose File → Browse**. Enter the matching key from the [independent fixtures](../tests/guest/test_privacy.py) in a private session. Keep keys out of command arguments, screenshots and logs. These steps exercise Safari’s actual picker and download prompt separately from the automated verifier above.

| Action | Observed result |
| --- | --- |
| Wrong key, then a matching key and **Go back** | Key cleared. No download appeared. |
| **Download decrypted file**, then dismiss Safari’s prompt | The reader continued to say **Download requested**. No output file appeared. |
| Repeat, accept **Download** for the empty file, then accept the 4 MiB file and the 65,537-byte company case | Safari listed same-name downloads separately. Each completed file matched the expected bytes. Earlier files retained their IDs and bytes. |
| Leave the next 4 MiB prompt open for at least 80 seconds, then accept | The entire file arrived, even past the reader’s scheduled 60-second URL cleanup. |
| Reload with the server stopped, then quit Safari | Reload failed. All four accepted files still matched after Safari exited. |

From selection through the first approved 4 MiB download, the combined RSS started at 693.5 MiB and peaked at 775.3 MiB. WebContent peaked at 286.4 MiB. The sampler collected 773 observations at intervals of 25 ms plus collection time. Safari WebDriver and the native UI have different overhead.

Inspect Safari’s Downloads list and the disposable browser’s data container from `xcrun simctl get_app_container "$id" com.apple.mobilesafari data`. In this run each accepted file occupied its own directory under `Library/Safari/Downloads` with the same basename `sample.bin`. Compare each file outside the browser with the sequence of bytes 0 through 255 repeated and truncated to the expected length. Preserve only counts and results. The occupied-name check covers this simulator’s download location. Concurrent writers, interruption, low storage, other Files providers and physical phones were not tested.

### Reproduce the simulator checks

Use the [reader build](../infra/reader/README.md#run-the-local-reader) and [Python environment](formats/interop-guest-v1.md#reproduce-the-checks). Run in an unrecorded test account with Xcode selected, Playwright 1.58.0 installed for the shared fixtures and WebDriver diagnostics off. Run one fresh simulator at a time. Substitute `iOS-26-2` for `iOS-27-0` to change the runtime. The runner requires the exact ID of a booted iOS simulator. It leaves physical devices and browser settings alone.

```sh
(
  set -e
  id=$(xcrun simctl create "Guest Safari test" com.apple.CoreSimulator.SimDeviceType.iPhone-17 \
    com.apple.CoreSimulator.SimRuntime.iOS-27-0)
  trap 'xcrun simctl shutdown "$id" || true
        xcrun simctl delete "$id"' EXIT
  xcrun simctl boot "$id"
  xcrun simctl bootstatus "$id"
  # Let startup services settle as in the measurements above.
  sleep 9
  python3 -B tests/guest/simulator.py "$id"
)
```

## Reproduce

Use the [local build instructions](../infra/reader/README.md#run-the-local-reader) and [Python environment](formats/interop-guest-v1.md#reproduce-the-checks) with Python 3.12, Playwright 1.58.0, installed browsers and `openssl`. Use a disposable OS account. Disable tracing, debugging and recording. The runner needs about two minutes per browser for the real cleanup timers. Omit `--rss` outside macOS. For an extracted signed Edge distribution, set `MOOSEOFT_TEST_EDGE` to the absolute path of its executable.

```sh
python3 -B infra/reader/build.py --check
python3 -B tests/guest/test_privacy.py chrome --rss
python3 -B tests/guest/test_privacy.py msedge --rss
python3 -B tests/guest/test_privacy.py firefox
python3 -B tests/guest/test_privacy.py webkit
python3 -B tests/guest/test_destinations.py chrome
python3 -B tests/guest/test_destinations.py msedge
python3 -B tests/guest/test_firefox.py --rss
tests/guest/exchange.sh chrome
```

The destination runners create private disk images on macOS (32 MiB for `low`, 64 MiB for 32 MiB trials). On a disposable Linux runner pass `--tmpfs` with the [empty 8 MiB mount](publication-failures.md#guest-attachment-refusal-and-retry) for `low` and `--download-volume` with a separate empty 48 MiB `tmpfs` mount for 32 MiB mid-write trials (`race` and `interrupt`). For retail Firefox install `geckodriver` (or pass `--geckodriver` / `--firefox`). The interruption test stops only the browser launched by its own driver. A missed race or interruption requires another run. Record the observed result even if the browser finishes before cancellation.

The [privacy runner](../tests/guest/test_privacy.py) generates disposable pairs with the independent writer. It allows only the loopback document and local Blobs through browser routing. The second run stops the server before selection and enables browser offline emulation except on WebKit, where that would also disable Blob reads. The host network stays unchanged. Playwright downloads use unique temporary paths, so repeat the destination checks separately.

1. Use two directories with the same basename `sample.bin`. Leave one file empty and write bytes 0 through 255 repeated 16,384 times to the other. Create separate pairs following the [CLI guide](../infra/reader/README.md#make-a-pair). Keep keys off the command line and out of recordings. Compare downloads against the [expected hashes](guest-feasibility.md#try-the-download-on-a-device).
2. In an isolated browser profile, use an empty disposable download directory with ordinary naming. For Chromium automation use the default download behavior, with the directory set in the test profile. Stop the local server after readiness. Verify and approve each file separately. Record the browser result and inspect the directory independently.
3. For the race create an 11-byte marker at the suggested name with exclusive creation as soon as the first new temporary file appears. On Firefox watch for `.part`. If the name is already taken the race was missed. Record that separately.
4. For low space use a disposable 32 MiB HFS+ image with 1,273,856 bytes free before the second download. Never exhaust a personal volume. For interruption use a separate image with adequate space. Stop only the disposable browser process on observing a nonempty incomplete write. Inspect after two seconds, then eject and discard the image. For cancellation try the browser prompt or download control and record whether it took effect.

## Evidence still needed for #169

Repeat the integrated 32 MiB checks on retail macOS Safari (including permission prompts, history restore, low storage and interruptions), plus interactive download permission prompts, user UI cancellation and physical-camera checks under load across desktop Chrome, Edge, retail Firefox and Safari. iOS Safari and Android Chrome are [untested by decision](guest-feasibility.md#file-size-limit). Name only tested browsers as supported. Test denied permissions and interactive cancellation with the release assets. Repeat the network and storage inspection on the reviewed HTTPS deployment, with sanitized counts only. Avoid HAR files, screenshots of keys, browser profiles and downloaded content in evidence. Keep the [public sample](../infra/open/README.md) separate. The [usability trial](https://github.com/ricn/encrypter/issues/188), [deferred protocol review](https://github.com/ricn/encrypter/issues/174) and [independent release review](https://github.com/ricn/encrypter/issues/189) remain open. See the [release hold](guest-release.md) for the current assets and scope.
