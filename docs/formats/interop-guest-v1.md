# Guest v1 compatibility checks

**Candidate 1 · 30 December 2026 · [#174](https://github.com/ricn/encrypter/issues/174)**

The [independent design review](../audits/2026-12-30-guest-v1.md) assessed the [guest attachment draft](guest-v1.md) and its revisions. This pins one set of test answers for comparison. **Production acceptance remains open.** No guest client ships with this format. The companion [input profile](guest-inputs-v1.md) supplies the QR budget and executable exclusions left open in the pinned wire draft. Its [review addendum](../audits/2026-12-30-guest-inputs.md) identifies the exact revision and [additional examples](../../testdata/guest/inputs-v1.json). The existing [signed v1 checks](interop-v1.md) and paper vectors stay unchanged.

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

The fixed set covers 14 attachments and 84 access decisions. Fresh runs with `--boundaries` cover 21 and 126. They include one byte short of, exactly at and one byte past full final segments, 65,535 and 65,536 bytes alongside the fixed 65,537 case, and the 4 MiB ceiling. The tests also vary the local membership head, exercise bad text and QR payloads, and check dispatch, slot order and encodings, size limits, truncated or appended streams, altered tags and signatures, nested CBOR and unsafe names.

## Provenance

The base checkout was `a760ba84ee71e9984e33fb1aba98432c4714ff7b` plus local guest work. The exact candidate inputs below use SHA-256 of file bytes with LF line endings. Generation used Python 3.12.14 with the versions above on macOS arm64.

| File | SHA-256 |
| --- | --- |
| [Reviewed specification](guest-v1.md) | `ccc5bf1e87aaedaf9051a26e28fc4bc00968715fa726071a861186e58b0a5cc3` |
| [Candidate index](../../testdata/packages/guest-v1/vectors.json) | `fa45afc5c1d41a5c7ffeb0393698aa58bd7ad4f91f919b55b9208778a1cce380` |
| [Python writer](../../tests/guest/write_vectors.py) | `984c24c7125689ff32c4193f10103447c5db58b8ba5c9958e6e2e77dbc6f180d` |
| [Separate reviewer's reader](../../tests/guest/read_vectors.py) | `6f3c323c6709028d0b34af65e9cec921d93fde38148f4dce999e0f5400fee1c2` |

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

Preserve candidate 1 for comparison. A changed contract needs a new reviewed revision and separately identified answers. Resolve the [device](https://github.com/ricn/encrypter/issues/171) and [browser download](https://github.com/ricn/encrypter/issues/172) trials before accepting the design. Verify the [input limits](../guest-feasibility.md#guest-input-checks) against the integrated scanner and native clients before enabling those paths. These checks end at eligibility for review. They do not operate a trust store, enforce a live company policy, exercise actual device replacement, run a guest client or request downloads. Future Rust, browser and native implementations still need the [full matrix](guest-v1.md#required-outcomes), bidirectional exchanges and release review.
