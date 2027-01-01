# Guest v1 compatibility checks

**Candidate 1 · 30 December 2026 · [#174](https://github.com/ricn/encrypter/issues/174)**

The [model-assisted design review](../audits/2026-12-30-guest-v1.md) assessed the [guest attachment draft](guest-v1.md) and its revisions. This pins one set of test answers for comparison. **Production acceptance remains open.** No guest client ships with this format. The companion [input profile](guest-inputs-v1.md) supplies the QR budget and executable exclusions left open in the pinned wire draft. Its [review addendum](../audits/2026-12-30-guest-inputs.md) identifies the exact revision and [additional examples](../../testdata/guest/inputs-v1.json). The existing [signed v1 checks](interop-v1.md) and paper vectors stay unchanged.

## Implementation status on 30 December 2026

The statement that no client implements this format in the [pinned draft](guest-v1.md) describes the design review snapshot. This update supersedes that status only. The draft, input rules and candidate 1 vectors retain their published hashes. The [release decision](../guest-release.md) identifies the opt-in implementations and remaining approvals.

The local clients use `MOOSEGT` version 1, suite 1 for one regular file up to 32 MiB. The 33 MiB attachment preflight cap does not relax the tighter framing limits. `MOOSECT` stays on the signed v1 path. Neither dispatch retries the other on failure. The browser checks the signed guest role for the supplied credential and package before review. Native recovery requires the matching retained or company role. Guest rewrap is unsupported. The reader accepts grouped or compact text after the prefix. Camera input passes the single 73-byte grouped payload to the QR parser. The compact form is manual only.

## Reproduce the checks

Use a fresh Python 3.12 environment on macOS or Linux, from the repository root. Enable assertions. The [Linux job](../../.github/workflows/rust.yml) reuses the signed v1 dependencies.

```sh
python3 -m pip install cryptography==51.0.0 cbor2==5.9.0 tink==1.14.1
cargo build --locked --release -p mooseoft
python3 -B tests/guest/test_inputs.py
python3 -B tests/guest/test_vectors.py target/release/mooseoft
```

Once built, the checks run offline with synthetic data, temporary paths and no personal profile. Omit the CLI argument to run the Python checks alone. The [test driver](../../tests/guest/test_vectors.py) checks the pinned index, rebuilds every published byte in a temporary directory, runs the reader, checks malformed inputs and repeats the exchange with new randomness. It also checks that the current signed v1 CLI refuses a retained-sender attachment renamed to `.moose` even with the correct paper credential, leaving no destination and emitting no plaintext to stdout.

To run the programs separately, choose unused output paths. The writer refuses to overwrite a directory.

```sh
python3 -B tests/guest/read_vectors.py
python3 -B tests/guest/write_vectors.py target/guest-replay --replay
diff -qr testdata/packages/guest-v1 target/guest-replay
python3 -B tests/guest/write_vectors.py target/guest-fresh --boundaries
python3 -B tests/guest/read_vectors.py target/guest-fresh
```

## Rust candidate exchange

The opt-in `guest-candidate` feature exercises candidate 1 against synthetic data while [#174](https://github.com/ricn/encrypter/issues/174) remains open. The default builds leave it off. See the [local test guide](../../infra/reader/README.md) to enable it in both native clients. The [credential code](../../crates/mooseoft-identity/src/guest.rs) implements the grouped text, QR bytes, wrapping and binding from [#175](https://github.com/ricn/encrypter/issues/175). The [reader](../../crates/mooseoft-file/src/guest.rs) and [writer](../../crates/mooseoft-file/src/guest/writer.rs) share the framing, audience and input rules for [#177](https://github.com/ricn/encrypter/issues/177) and [#178](https://github.com/ricn/encrypter/issues/178). The [application](../../crates/mooseoft-app/src/guest.rs) compares the actual opening evidence with the signed role.

Run these commands from the repository root in the activated Python environment above. The first two commands use the checked-in fixtures offline. The remaining steps use a fresh directory and the Python reader on the same machine.

```sh
cargo test --locked --release -p mooseoft-file -p mooseoft-identity --features guest-candidate --lib guest::
cargo test --locked --release -p mooseoft-app --features guest-candidate --test guest_candidate
trial="$(mktemp -d)"
python3 -B tests/guest/write_vectors.py "$trial/fresh" --boundaries
MOOSEOFT_GUEST_FIXTURES="$trial/fresh" cargo test --locked --release -p mooseoft-app \
  --features guest-candidate --test guest_candidate -- --include-ignored
```

On 30 December 2026 on macOS arm64, the [Rust exchange](../../crates/mooseoft-app/tests/guest_candidate.rs) matched all 84 pinned and 126 fresh decisions, including the refusal phase. The signed binding mismatch denied the guest and preserved both sender paths. The test overwrote the source buffer before approving each eligible guest result and compared the released digest with the original. It also checked a restored membership and a daily key presented for paper access.

In the opposite direction, Rust staged nine fresh attachments from open regular files. The [Python check](../../tests/guest/check_rust.py) received the synthetic pairs over a private pipe, verified the signatures and header commitment, checked every original byte and compared the signed audience and native openings. The cases covered all six audience combinations, empty and one-byte files, both framing boundaries and the largest permitted file. The [browser experiment](../guest-feasibility.md#guest-candidate-worker) separately tests the same Rust guest authorization in WebAssembly.

## Integrated client exchange

[Run the offline suite](../../tests/guest/exchange.sh) from the repository root on macOS or Linux. Prepare the Python environment above, fetch the locked Cargo dependencies once and use a disposable account without a system recovery policy. For browser runs, follow the [local reader build](../../infra/reader/README.md#run-the-local-reader) through the build step, activate Emscripten 7.0.5 and install Playwright 1.58.0 and the chosen browser. The suite starts its own loopback server and shuts it down before selecting any file.

```sh
tests/guest/exchange.sh --native-only
tests/guest/exchange.sh chrome
```

The [Linux workflow](../../.github/workflows/rust.yml) uses `--native-only` for the CLI, GPUI and independent Python exchange. A browser run includes those checks. Substitute `firefox`, `webkit`, `chromium` or `msedge` for an installed engine. Each run builds the signed-only CLI and the opt-in CLI offline, passes the latter to the Desktop tests by absolute path, and restores the default CLI. The integrated Python helper has a five-minute deadline. Its test homes, sample files, approved exports and browser profile are temporary. Keep the helper attached to its test parent. Desktop supplies the keys and references through a private pipe. The CLI reveals them on a private test terminal. No fixture update, screenshot, trace or persistent key file is required.

To check the older release as well, use an existing local checkout with the v0.1.6 tag and cached dependencies for both lockfiles. Build the tagged source from the current repository root with the pinned toolchain. Supply its absolute path for one test run.

```sh
older="$(mktemp -d)"
git archive 0a3ff5e6a064ab656e9df47ead1071882218a91f | tar -xf - -C "$older"
cargo build --offline --locked --release --manifest-path "$older/Cargo.toml" --target-dir "$older/target" -p mooseoft
MOOSEOFT_LEGACY_CLI="$older/target/release/mooseoft" tests/guest/exchange.sh chrome
```

### What the checks prove

- The [GPUI test](../../apps/desktop/src/tests/guest_exchange.rs) saves nine attachments. The [terminal driver](../../tests/guest/test_exchange.py) creates nine more with the same disposable profiles. For each client the source lengths are 0, 1, 4,027, 4,028, 4,029, 65,535, 65,536, 65,537 and 33,554,432 bytes. Both refuse a source one byte over the limit. The [independent reader adapter](../../tests/guest/check_rust.py) checks the original counting bytes, signed name, signatures, header commitment, reference, guest binding and complete ordered identity roles against the public memberships. It independently opens the paper slots. Daily credentials stay in their test vaults and the native clients exercise daily access.
- The [Python writer](../../tests/guest/write_vectors.py) also addresses the test custodian’s public device and paper keys. The CLI and Desktop recover the file and reject malformed signed content inside otherwise authenticated streams. Refusal checks compare the contact book before and after, check that the destination stays absent and check for zero stdout bytes. A new device restored from the same words cannot use the old daily slot. The original paper credential can export the contents. Guest rewrap is unavailable.
- The [offline page](../../tests/guest/test_reader.py) receives both clients’ outputs, the 14 pinned cases and additional independent inputs. It checks each requested download byte for byte, including an empty file. The same public label on two pairs never authorizes a swapped key. The test holds a worker result, switches files and delivers the stale callback. The [worker checks](../../tests/guest/test_candidate.py) also submit malformed QR payloads directly to Wasm. In the macOS browser run the [camera check](../../tests/guest/test_camera.py) also takes the last GPUI clipboard PNG over the private test pipe, presents it on synthetic video and checks the approved maximum-size company download. It never uses the physical camera.
- A signed v1 archive named `.mguest` still takes the signed path in both native clients and the page asks for a guest copy. The signed-only CLI and the optional older CLI reject guest bytes named `.moose` even with the correct recovery words. The [ordinary v1 exchange](interop-v1.md) continues to run separately.

### Recorded run

On 30 December 2026 on macOS arm64, the base revision was `a298a981825e6496631bb58ae700221977776f33` plus local guest changes. The older CLI was built from v0.1.6 at `0a3ff5e6a064ab656e9df47ead1071882218a91f`. Rust 1.101.0, Python 3.12.14 and the pinned dependencies above reproduced the candidate hashes below. Chrome 159, Playwright Firefox 146 and Playwright WebKit 26 each passed 49 page trials with 29 approved downloads. The remaining 20 trials produced no download. These are local results with synthetic inputs. Physical-device trials remain open. See the [release hold](../guest-release.md) for the tested assets and limits.

## Expected access

The [index](../../testdata/packages/guest-v1/vectors.json) lists six decisions for each `<id>.mguest`. It includes SHA-256 for each complete attachment, both public memberships, the replay inputs, the checked source, credential encodings, recipient header, signed header commitment, inner package and manifest. The reader checks a separate set of expected decisions and the intended failure phase. A whole-file hash mismatch fails the test before any protocol decision can count.

- `review` means the checked original is eligible for sender review. Only approval can release the exact `content_length` bytes with `content_sha256`. Even a valid zero-byte file requires approval.
- `unwrap` means the credential could not open a unique matching wrap. Every case includes a wrong guest credential. All omitted identities fail here with both credentials.
- `integrity` means the stream and signatures verified in these cases, but a signed value disagreed with the received package.
- `role` means the key opened and the signed evidence verified, but the audience or the reader's role failed. No failure permits review, trust changes, plaintext release or a download.

| Attachment | Result with the matching credentials |
| --- | --- |
| `guest-only`, `retained-sender` | Both guests reach review. Only the second allows sender daily and paper access. The public references deliberately match. Swapping the guest credentials fails both ways. |
| `required-company`, `all-three` | Guest and company daily and paper access work with retention off. The second also includes both sender paths. |
| `sender-as-company`, `combined-roles` | The sender is the custodian. One daily and paper pair serves role 2 or 3. Both retain mandatory access. |
| `mismatched-binding` | The guest credential opens the wrap. The signer bound the other credential. Guest review fails while the retained sender can read. |
| `missing-guest`, `foreign-retained`, `duplicate-key` | Missing guest, retention on the wrong root and repeated key digest each invalidate the audience for everyone who unwraps. |
| `wrong-daily`, `wrong-paper` | One signed company digest differs. The guest remains eligible. Daily access requires both digests. Paper alone works only in the first case. Supplying the matching local head also requires both digests. |
| `wrong-package`, `changed-header` | A valid signature covers another package ID or another stream header. Authentication of the received stream succeeds. Review fails on the signed comparison. |

The fixed set covers 14 attachments and 84 access decisions. Fresh runs with `--boundaries` cover 22 and 132. They include one byte short of, exactly at and one byte past full final segments, 65,535 and 65,536 bytes alongside the fixed 65,537 case, a 4 MiB file and the 32 MiB ceiling. The tests also vary the local membership head, exercise bad text and QR payloads, and check dispatch, slot order and encodings, size limits, truncated or appended streams, altered tags and signatures, nested CBOR and unsafe names.

## Provenance

The base checkout was `a760ba84ee71e9984e33fb1aba98432c4714ff7b` plus local guest work. The exact candidate inputs below use SHA-256 of file bytes with LF line endings. Generation used Python 3.12.14 with the versions above on macOS arm64.

| File | SHA-256 |
| --- | --- |
| [Specification](guest-v1.md) | `36c481644f5a9f70c7770b9b38da65f1827fb2ef9392763ae852b30975717e8f` |
| [Candidate index](../../testdata/packages/guest-v1/vectors.json) | `a217b9010064aecd095b6d49e8385715b4bd27b81eaff02aa75d5ab5c32f36fa` |
| [Python writer](../../tests/guest/write_vectors.py) | `a3a7d425012632423083b9411c72c2f5a35ac2b087caee90c4663ed4f94ed798` |
| [Separate reviewer's reader](../../tests/guest/read_vectors.py) | `ec10b7a368e55df75c6b1b31f7db0ce2adfb2350c0dcdde0847286ac898403b7` |

On 1 January 2027 the file limit rose to 32 MiB. The specification, size constants and index reference above changed. All 14 attachments, both signed memberships and the replay inputs stayed byte-identical. The [design review](../audits/2026-12-30-guest-v1.md) covered the earlier 4 MiB limits and names the earlier hashes.

Both programs are independent of Mooseoft's Rust writer. The reviewer wrote the reader separately from the Python writer. They share the [v1 Python helpers](../../tests/signature_interop.py) for key expansion, identity fingerprints and the HPKE schedule, the same provider libraries and synthetic input recipe. Run the [pinned HPKE example and v1 exchange](interop-v1.md#provenance-and-reproduction) alongside these checks. The writer builds the stream with HKDF and AES-GCM so it can commit to the stream header before signing. The reader uses [Tink streaming AEAD](https://developers.google.com/tink/streaming-aead/aes_gcm_hkdf_streaming) and parses the signed bytes independently.

### Public inputs for a second implementation

All fixture credentials are reproducible by anyone. Never use these identities, test derivations or values to protect data. The `salt` field is a public 16-byte corpus identifier in hex, separate from the stream salt. For an ASCII label, compute the following test value.

```text
seed(label) = SHA256("Mooseoft guest v1 public test fixture" || 0x00 || unhex(salt) || label)
```

- Source byte at offset `i` is `i mod 256`. Each basename is `sample.bin`.
- Use the published [recovery example](../../testdata/identity/recovery-v1.json) for the sender and the second public example in the [writer](../../tests/guest/write_vectors.py) for the company. Apply the unchanged [v1 root and paper derivation](identity-v1.md#recovery-derivation). Use the identity name (`sender` or `company`), a slash and `daily`, `signing`, `management`, `endpoint` or `generation` as the seed label. Use the first 16 bytes for the generation and the v1 hybrid expansion for the daily key.
- Append a slash and the case ID to each of `guest`, `wrong`, `file`, `package`, `nonce`, `salt` and `prefix`. Take the first 32, 32, 32, 16, 12, 32 and 7 bytes for the guest credential, wrong credential, file key, package ID, guest nonce, stream salt and nonce prefix. For `retained-sender` copy the first three package ID bytes from `guest-only` to force the reference collision.
- The [public replay file](../../testdata/packages/guest-v1/public-inputs.bin) contains the sender and company membership signatures in that order. Then, in index order, each case contributes its native encapsulations in wire order followed by the manifest signature. Encapsulations are 1,665 bytes and signatures are 4,627 bytes. Replay verifies each signature against the newly encoded message and uses the synthetic recipient to recover each encapsulated shared secret. It recomputes the wraps, stream, attachments and index. No provider randomness override is needed.
- Fresh generation uses a new corpus salt, encapsulations and signatures. Compare the decisions, source bytes, structure and lengths across runs. Exact ciphertext equality applies only to replay.

## Remaining work

Preserve candidate 1 for comparison. A changed contract needs a new reviewed revision and separately identified answers. Resolve the [device](https://github.com/ricn/encrypter/issues/171) and [browser download](https://github.com/ricn/encrypter/issues/172) trials before accepting the design. Verify the [input limits](../guest-feasibility.md#guest-input-checks) against the integrated scanner and native clients before enabling those paths. The [native workflow tests](../../crates/mooseoft-app/tests/guest_sharing.rs) cover personal creation, private staging, trust reassessment, exclusive publication and recovery. The [company policy checks](../../crates/mooseoft-app/tests/company_policy.rs) and [managed tests](../../crates/mooseoft-app/src/managed_tests.rs) cover enrolled and managed creation in the opt-in build. Use the [integrated exchange](#integrated-client-exchange) alongside the [required outcomes](guest-v1.md#required-outcomes) during release review.
