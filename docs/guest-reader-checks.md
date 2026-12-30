# Guest reader privacy and download checks

30 December 2026 · [#187](https://github.com/ricn/encrypter/issues/187) · [Tracker #169](https://github.com/ricn/encrypter/issues/169) · [Earlier feasibility tests](guest-feasibility.md) · [Client exchange](formats/interop-guest-v1.md#integrated-client-exchange)

**Keep public activation on hold.** The integrated candidate opened verified files offline on four desktop configurations. Each completed both runs with zero observed processing requests and no entries in the inspected application stores. The browser can overwrite a competing file or leave an incomplete download. The review screen now warns about both outcomes.

The [30 December decision in #169](https://github.com/ricn/encrypter/issues/169) supersedes the earlier requirement in #187 that a browser guarantee an untouched destination. After approval, the reader can say **Download requested** and direct the guest to Downloads. It cannot certify success, exclusivity or cleanup of a partial file. Native CLI and Desktop publication still requires a new path.

## Camera follow-up

The [current test build](guest-release.md#build-identity-and-delivery) adds **Scan QR** after a guest attachment is selected. Its response permits the camera on the reader’s own origin and denies microphone access. Typing and pasting need no camera. Both workers are embedded. The decoder takes one packed frame at a time in a fixed 24 MiB Wasm memory. At the maximum resolution the canvas and one transferred plane hold 7,372,800 bytes of pixels. These limits exclude the browser’s internal video and graphics buffers. See the [scan budget](formats/guest-inputs-v1.md#hard-limits-per-scan).

On the same Mac, Chrome 159, Playwright Firefox 146 and WebKit 26 passed the [offline camera tests](../tests/guest/test_camera.py) using synthetic video. The verifier received a scanned credential after the tracks stopped. Review required separate download approval. The resulting bytes matched the source, with no observed network requests or application storage entries. The macOS [exchange test](../apps/desktop/src/tests/guest_exchange.rs) also sent a GPUI clipboard PNG through a simulated tilted phone display for the maximum-size company case.

- Denied access left text entry usable. The suite canceled pending permission, stopped late tracks and exercised extra tracks, Escape, blank Enter, switching to typing, changing files, a hidden tab, page teardown and simulated restoration. No old result opened review.
- Oversized frames, an invalid pixel span, stalled or late replies, multiple codes, structured append, a URL, a compact key, trailing bytes, a bad checksum, a different pair’s key and an invalid signed binding produced no download.
- Chrome also used its own capture API with a virtual video device and a permission grant in a disposable profile. Two runs timed out during concurrent builds and tests. The second stopped before the first frame reached the decoder. A standalone rerun and six timed repeats succeeded. The repeats took 6–7 ms from submitting the synthetic frame to receiving a key. The cause of the intermittent delay remains unconfirmed. Keep the 200 ms frame deadline and check for timeouts under load on physical devices.

Follow the [phone walkthrough](../infra/reader/README.md#scan-a-key-from-a-phone) with a real phone and laptop. Test autofocus, glare, low light, cropping, messaging-app compression, camera disconnection, the actual permission prompt and camera indicator, and a switch to manual entry. Check that the OS releases capture on every exit. The tests above used neither a physical camera nor a real messaging service.

## Tested build

The measurements below describe the original #187 build. The [accessibility follow-up](guest-usability.md#automated-evidence) records the rebuilt document and header hashes and the connected and disconnected privacy reruns.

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
| Mobile Safari | iOS 27.0 simulator, iPhone 17 | Unmeasured | Unmeasured | Reached offline readiness with the server stopped. No file or download result |
| iOS Safari | Physical iPhone | Unmeasured | Unmeasured | [Earlier sample only](guest-feasibility.md#iphone-safari-downloads) |
| Android Chrome | Physical Android | Unmeasured | Unmeasured | No integrated measurements |

In a separate run during a simulator boot and Rust compilation, Firefox exceeded the harness's original 10-second wait for review. The harness now allows the reader's own 30-second timeout to fire first. Both runs passed on retry with startup times of 2,495 and 292 ms. The simulator used the loopback HTTP server. Its automation timed out during setup and the run ended after visually confirming readiness. Keep physical-device qualification open.

For the 4 MiB selection through completed download, the [macOS sampler](../tests/guest/verify.py) observed the following peaks in MiB. It polls the process tree about every 10 ms plus the time for `ps`. These sums include shared pages and other browser allocations and may miss short peaks. No total memory bound for mobile or other engines follows from them.

| Browser | Renderer peak, connected / disconnected | Browser tree peak, connected / disconnected |
| --- | ---: | ---: |
| Chrome | 302.6 / 208.9 | 616.6 / 398.8 |
| Edge | 301.6 / 173.8 | 619.3 / 320.5 |

The provisional limits remain one regular file of up to 4 MiB, a 5 MiB attachment and up to 32 MiB of Wasm linear memory. The reader refused 5 MiB plus one byte before key entry. The [exchange suite](formats/interop-guest-v1.md#integrated-client-exchange) covers the creation ceiling and segment boundaries. Missing worker, URL cleanup or download support blocked selection. API presence cannot guarantee that browser settings permit the final write.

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

## Reproduce

Use the [local build instructions](../infra/reader/README.md#run-the-local-reader) and [Python environment](formats/interop-guest-v1.md#reproduce-the-checks) with Python 3.12, Playwright 1.58.0, installed browsers and `openssl`. Use a disposable OS account. Disable tracing, debugging and recording. The runner needs about two minutes per browser for the real cleanup timers. Omit `--rss` outside macOS. For an extracted signed Edge distribution, set `MOOSEOFT_TEST_EDGE` to the absolute path of its executable.

```sh
python3 -B infra/reader/build.py --check
python3 -B tests/guest/test_privacy.py chrome --rss
python3 -B tests/guest/test_privacy.py msedge --rss
python3 -B tests/guest/test_privacy.py firefox
python3 -B tests/guest/test_privacy.py webkit
tests/guest/exchange.sh chrome
```

The [privacy runner](../tests/guest/test_privacy.py) generates disposable pairs with the independent writer. It allows only the loopback document and local Blobs through browser routing. The second run stops the server before selection and enables browser offline emulation except on WebKit, where that would also disable Blob reads. The host network stays unchanged. Playwright downloads use unique temporary paths, so repeat the destination checks separately.

1. Use two directories with the same basename `sample.bin`. Leave one file empty and write bytes 0 through 255 repeated 16,384 times to the other. Create separate pairs following the [CLI guide](../infra/reader/README.md#make-a-pair). Keep keys off the command line and out of recordings. Compare downloads against the [expected hashes](guest-feasibility.md#try-the-download-on-a-device).
2. In an isolated browser profile, use an empty disposable download directory with ordinary naming. For Chromium automation use the default download behavior, with the directory set in the test profile. Stop the local server after readiness. Verify and approve each file separately. Record the browser result and inspect the directory independently.
3. For the race create an 11-byte marker at the suggested name with exclusive creation as soon as the first new temporary file appears. On Firefox watch for `.part`. If the name is already taken the race was missed. Record that separately.
4. For low space use a disposable 32 MiB HFS+ image with 1,273,856 bytes free before the second download. Never exhaust a personal volume. For interruption use a separate image with adequate space. Stop only the disposable browser process on observing a nonempty incomplete write. Inspect after two seconds, then eject and discard the image. For cancellation try the browser prompt or download control and record whether it took effect.

## Evidence still needed for #169

Repeat on retail Safari, physical iOS Safari and Android Chrome, including device disconnection, permission prompts, low storage and interruptions. Measure full-process memory on the remaining targets. Check actual history cache restoration, denied permissions and interactive cancellation with the release assets. Repeat the network and storage inspection on the reviewed HTTPS deployment, with sanitized counts only. Avoid HAR files, screenshots of keys, browser profiles and downloaded content in evidence. Keep the [public sample](../infra/open/README.md) separate. The [usability trial](https://github.com/ricn/encrypter/issues/188), [deferred protocol review](https://github.com/ricn/encrypter/issues/174) and [independent release review](https://github.com/ricn/encrypter/issues/189) remain open. See the [release hold](guest-release.md) for the current assets and scope.
