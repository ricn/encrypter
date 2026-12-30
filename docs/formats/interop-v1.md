# Independent v1 checks

The [identity](identity-v1.md) and [package](package-v1.md) contracts are unchanged.
The existing recovery and archive fixtures remain in `testdata/`.
The [guest exchange](interop-guest-v1.md#integrated-client-exchange) checks both clients against the separate guest vectors, including signed v1 dispatch and older-client refusal.

| Boundary | Evidence | Limits |
| --- | --- | --- |
| Paper identity and membership | The Python reader checks the public root, paper recipient digest, signed device evidence and replacement notice. The writer derives an identity and generates a new device. | Both Python programs share key expansion, canonical record decoding and fingerprint helpers. |
| Hybrid recipient slot | Rust and Python each read the HPKE working group's Base example for KEM 0x0051, KDF 0x0002, AEAD 0x0002. Rust checks the raw seed import, HPKE key derivation, public key and shared secret. Python independently checks the public key and nonces. Both open all ten ciphertexts. | The example supplies its own info and AAD. Mooseoft uses different info, empty AAD and sequence zero. The CLI exchange tests cover that binding. |
| Envelope and frames | Python and the CLI exchange wrapped keys, header-bound streams, empty files, lengths around the last segment and multi-frame content. | The Python programs share the slot key schedule and Tink stream helper. The working group example checks HPKE independently of this shared code. |
| Signed collection | Python builds GNU headers and two end blocks. The CLI restores the same tree with daily, paper and retained sender credentials. Python verifies a CLI replacement device and an enrolled employee's collection through the company paper key. It checks signatures, exact signed roles, names, lengths, digests and recovered members without extracting the tar to disk. | Synthetic nested, empty and multi-frame entries. Broader parser inputs are in the separate fuzz and replay jobs. |
| Rejection | Broken signatures, missing roles, truncation, duplicate members, missing end blocks and extra padding leave no destination and emit zero plaintext to stdout. | These cases exercise the listed errors. They do not measure provider side channels or entropy quality. |

## Provenance and reproduction

Use the [draft-04 working group JSON](https://github.com/hpkewg/hpke-pq/blob/0eb81b088a12a1ff9b6379cff52cc12f9ffd9021/test-vectors.json)
referenced by [Appendix A](https://www.ietf.org/archive/id/draft-ietf-hpke-pq-04.html#appendix-A).
The [upstream license](https://github.com/hpkewg/hpke-pq/blob/0eb81b088a12a1ff9b6379cff52cc12f9ffd9021/LICENSE.md)
refers to the [IETF contribution terms](https://github.com/hpkewg/hpke-pq/blob/0eb81b088a12a1ff9b6379cff52cc12f9ffd9021/CONTRIBUTING.md).
The tests download the public inputs separately and check SHA-256
`ba1f90672903e0df25610a1eef84b5f157e44d34849c0a72a2f9b164f3213888`
before parsing them. No upstream vector file is redistributed here.

From the repo root on Linux or macOS, use a fresh Python virtual environment with assertions enabled.
Prepare the dependencies and vector file once.

```sh
cargo fetch --locked
python3 -m pip install cryptography==51.0.0 cbor2==5.9.0 tink==1.14.1
mkdir -p target
curl -fsS --max-filesize 150000 https://raw.githubusercontent.com/hpkewg/hpke-pq/0eb81b088a12a1ff9b6379cff52cc12f9ffd9021/test-vectors.json -o target/hpke-pq-04.json
```

Repeat offline with the pinned Rust toolchain. Record the revision and versions with the results.
The [Linux job](../../.github/workflows/rust.yml) uses the same tests and records the tested commit.

```sh
git rev-parse HEAD
rustc -V
python3 --version
python3 -m pip list | grep -E '^(cryptography|cbor2|tink) '
export MOOSEOFT_HPKE_VECTORS="$PWD/target/hpke-pq-04.json"
cargo test --locked --offline --release -p mooseoft-identity --test hybrid_vector -- --ignored --exact draft_four_base_receiver
python3 -B tests/hybrid_vector.py "$MOOSEOFT_HPKE_VECTORS"
cargo build --locked --offline --release -p mooseoft
python3 -B tests/signature_interop.py target/release/mooseoft
python3 -B tests/write_v1.py target/release/mooseoft
```
