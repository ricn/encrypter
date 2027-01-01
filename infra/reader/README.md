# Test guest sharing locally

This opt-in build uses [candidate 1](../../docs/formats/interop-guest-v1.md). Use a disposable identity and synthetic files. The format decision in [#174](https://github.com/ricn/encrypter/issues/174) remains open. The [hosted sample](../open/README.md) has no guest reader. Do not send anyone there with an attachment or a key.

See the [release hold and exact test assets](../../docs/guest-release.md) and [guest instructions](../../docs/guides/guest-reader.md). For the ten-pair study, use the [facilitator guide and aggregate scorecard](../../docs/guest-usability.md). Keep both walkthroughs away from participants until the study is over.

## Run the local reader

If the test binaries and reader are already built, run only `python3 -B infra/reader/serve.py` from the repository root.

For a fresh build use the pinned Rust toolchain, Python 3.12, CMake 3.21 or newer, Make and an activated Emscripten 7.0.5 environment. Fetch the ZXing-C++ 3.2.3 archive once. The [decoder build](decoder.py) checks its SHA-256 before extraction and compiles only the QR reader. It needs no network access once the tools, source archive and locked Cargo dependencies are installed.

```sh
rustup target add wasm32-unknown-emscripten
cargo build --locked --release --workspace --features guest-candidate
mkdir -p target/guest-test
cp target/release/mooseoft target/release/mooseoft-desktop target/guest-test/
revision=ec4fed3acc534e1c53b83f2c172dfc5d2b07fb82
curl --fail --location --max-filesize 2097152 \
  "https://codeload.github.com/zxing-cpp/zxing-cpp/tar.gz/$revision" \
  -o "target/zxing-cpp-$revision.tar.gz"
python3 -B infra/reader/build.py
python3 -B infra/reader/build.py --check
python3 -B infra/reader/serve.py
```

Open [the loopback reader](http://127.0.0.1:8765/) in a private browser window. Wait for **Ready to open files offline**. You can now stop the server with Ctrl+C and disconnect. Keep the tab open. Reloading requires the server again.

## Make a pair

Use a second terminal and a private, unrecorded session. These commands create a fresh temporary profile protected by a test vault. They leave the default home alone.

```sh
trial="$(mktemp -d)"
printf 'Guest test\n' > "$trial/note.txt"
target/guest-test/mooseoft --home "$trial/home" identity create --name Sender --vault
target/guest-test/mooseoft-desktop --home "$trial/home"
```

In Desktop choose **File desk → Share**, select the note and choose **Guest · No app needed**. Keep **Include me** on if you want to open the result with your device or paper backup. Save to a new file. Keep the receipt open until both steps below are complete.

1. Use **Show in folder** to locate the encrypted file. Edit **Attachment instructions**, then **Copy instructions**. Paste into the attachment message, check the text and attach only the saved `.mguest` file. The reference and fixed loopback address are added automatically. Use the default port and start the reader on the guest computer. The public download demo cannot open the attachment.
2. Switch to a separate private conversation. Use **Copy key message** for the reference, reminder to verify the address and complete key, or follow the [phone steps](#scan-a-key-from-a-phone). **Copy key** gives just the grouped key. Clipboard history and synced devices can retain copies. Confirm **Clear key** to close the receipt. Losing the key requires a new pair.

To try the same workflow in the CLI, run these commands with the same temporary home and a fresh output name.

```sh
target/guest-test/mooseoft --home "$trial/home" encrypt --guest "$trial/note.txt" --preview
target/guest-test/mooseoft --home "$trial/home" encrypt --guest "$trial/note.txt" --out "$trial/parcel.mguest"
target/guest-test/mooseoft --home "$trial/home" decrypt "$trial/parcel.mguest" --out "$trial/recovered.txt"
cmp "$trial/note.txt" "$trial/recovered.txt"
```

- A preview makes no key. Creation requires a controlling terminal before publication. Enter `yes` to create the file and separately to reveal the key on that terminal. Shell redirection does not capture the key. Terminal recording and scrollback can.
- Success exits with 0. Cancellation, missing terminal or a publication error returns 1. A conflicting command line can return 2. A refusal before publication leaves the source and any competing destination alone. If the terminal closes after publication or a directory sync fails, check the destination. If you missed the key, create a fresh pair at a new path. This cannot revoke the old pair.
- With `--no-sender-copy` or **Include me** off, the sender has no identity access unless they are the required company custodian. There is no guest-key recovery or guest rewrap.
- Choose one regular file of up to 32 MiB. The [input rules](../../docs/formats/guest-inputs-v1.md) exclude links and executable inputs. They cannot detect all harmful files. The client signs the bytes it reads from the pinned handle. Avoid editing the source during creation.

## Test company recovery

On a disposable [enrolled profile](../../docs/guides/company-recovery.md) or [managed test computer](../../docs/guides/managed-recovery.md), turn off **Include me** or add `--no-sender-copy` to both CLI commands for preview and creation. Check the required custodian’s name and fingerprint in the preview. At save, compare the recovery device code with the verified one. An alternate home or restored profile on a managed machine has the same machine requirement.

Open the saved attachment twice without the guest key. Use **Decrypt a file** with the custodian’s device first, then the custodian’s paper words in a fresh home. In the CLI, use `decrypt --review` and add `--recovery` for the paper test. Review the sender, save to two new paths and compare both files with the original. A separate sender with **Include me** off cannot open it with their own credentials.

A valid renewal for the reviewed device keeps the draft usable. A new recipient, policy or device requires another review. If verification or machine approval lapses, creation stops. Previously authorized readers can still open existing attachments. The automated checks below use disposable vaults and a temporary machine installation without changing system policy.

## Check the attachment

Anyone with both parts can read the original. For this trial keep both local. In a delivery test use separate trusted channels and match the four-character public reference across messages. It cannot authenticate the sender.

Choose or drop the encrypted attachment in the reader. Paste or type the complete key and choose **Check file**, or scan the key as described below. Compare the checked name, size and signing name with the sender. A valid signature alone cannot establish who signed. **Go back** discards the result. **Download decrypted file** requests a browser-managed download of the checked bytes. The browser may replace an existing file or leave a partial copy. Use a private destination and check the completed file against the original.

## Scan a key from a phone

1. In the Desktop receipt, choose **Show QR**. Choose **Copy QR caption** and paste the reference and address check into a separate private conversation on the guest’s phone. On macOS and Windows, choose **Copy QR** and paste the image into the same private conversation. Linux supports displaying the QR and copying the text key. Sending the image with the attachment gives anyone who can read that message both parts.
2. Open the image on the phone. On the computer with the camera, choose the matching `.mguest` file in the local reader, then choose **Scan QR**. Allow camera access and hold just the code in view with its white border visible. The phone needs no reader or camera permission.
3. Check that the preview stops before review and that no download starts until you approve. A scan ends after 30 seconds. Try **Cancel scan**, Escape, changing the file, switching tabs and denying permission. Check that the camera turns off and no old result appears on return. A browser permission prompt may outlast cancellation. Close it before trying a new scan.
4. If Scan is unavailable or the image is hard to read, use the sender’s text key. Also try a different pair’s QR and check that no review or download is available. Use only disposable test pairs. Keep keys, QR images and camera frames out of test reports.

## Verify the build and exchange

Use the [Python exchange environment](../../docs/formats/interop-guest-v1.md#reproduce-the-checks) with Playwright 1.58.0 and installed browsers. The [integrated suite](../../docs/formats/interop-guest-v1.md#integrated-client-exchange) manages its own loopback server, browser profile and disposable vaults. To test a single installed browser, run `tests/guest/exchange.sh chrome` after building the reader.

```sh
cargo test --locked --release -p mooseoft-app --features guest-candidate,test-support --test guest_sharing --test company_policy
cargo test --locked --release -p mooseoft-app --features guest-candidate --lib guest
for browser in chrome firefox webkit; do
  tests/guest/exchange.sh "$browser"
done
```

On macOS arm64, Chrome 159, Playwright Firefox 146 and Playwright WebKit 26.0 opened personal and company attachments from both CLI and Desktop with the loopback server shut down. Edge 159 also passed the personal and company CLI checks.

For the [camera checks](../../tests/guest/test_camera.py) add `segno==1.6.6` to that Python environment. Run `python3 -B tests/guest/test_camera.py chrome` and repeat with `firefox` and `webkit`. These tests use synthetic video. Chrome additionally runs with a virtual capture device. The macOS browser exchange takes the image from the GPUI test clipboard and feeds it to the reader.

Run `python3 -B tests/guest/test_privacy.py chrome` with OpenSSL available for a disposable HTTPS origin. The [browser matrix and reproduction guide](../../docs/guest-reader-checks.md) cover the other engines, request and storage inspection, cleanup, download collisions and the remaining browser checks.

## Delivery and rollback

Use the [deployment rehearsal](DEPLOYMENT.md) to build the separate static packages, compare their provenance and exercise the hold page and restoration on isolated HTTPS. The public site stays unchanged.

The build embeds both Wasm modules, their workers, scripts, stylesheet and bundled mark in one page. It writes the response headers and a SHA-256 inventory beside the page under `target/guest-reader`. The server compares the inventory before listening. Rebuild with `--check` to compare each byte to the current sources and compiler output. To return to an earlier local build, stop the server, rebuild the desired revision in a separate worktree, run its checks, start its loopback server and open a fresh tab. An already loaded tab keeps its original code.

Startup exposes ordinary request metadata such as browser headers, loopback address and timing to the local process. The server serves only the document, keeps no request log and sets no cookies. It denies framing, network connections from the page, form submissions and microphone use. Only the reader’s own origin may request the camera. No analytics, service worker, remote assets or persistent application storage are used. The verifier holds plaintext privately until approval. Cancellation and navigation terminate the worker and discard pending results. Browser memory, extensions, clipboard, downloads and operating system buffers remain outside the page’s control. Cleanup cannot guarantee erasure.

The inventory and content policy help detect accidental changes. A compromised distributor could replace the page, hashes and policy together. The test server binds only to loopback. A reviewed HTTPS deployment, production permissions, independent review and human trials remain separate release work.
