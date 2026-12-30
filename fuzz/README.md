# Coverage-guided format tests

The [format workflow](../.github/workflows/format-tests.yml) runs a single instrumented binary once per format. The [regular replay suite](../crates/mooseoft-file/tests/parser_replay.rs) still runs under the pinned release compiler. This directory has its own Cargo workspace and lockfile.

The envelope test reads the public file through authenticated EOF. The package test checks verified bytes, allowing equivalent framing. The collection test compares streaming and seekable structural checks on the public collection. Only the enclosing package authenticates the collection. Contact, policy and profile tests use disposable records, vaults and temporary homes. They never unlock edited credentials.

The guest check uses the public retained-sender fixture and its published test credential. Only the original bytes may reach guest review. The harness drops the review without approving an export. The separate fuzz workspace enables the candidate and test helpers for this check.

## Reproduce a run

On Linux, start in the repository root with the usual native build dependencies. Use the revision, format and seed from the job. Omit `--format` to run all seven. On macOS, set `DYLD_LIBRARY_PATH` to the nightly compiler's `rustc --print target-libdir` for the instrumented binary.

```sh
rustup toolchain install nightly-2026-12-10 --profile minimal
cargo +nightly-2026-12-10 install cargo-fuzz --version 0.13.2 --locked
cargo test --locked --release --manifest-path fuzz/Cargo.toml --lib
cargo +nightly-2026-12-10 fuzz build formats --codegen-units 16
host=$(rustc +nightly-2026-12-10 -vV | sed -n 's/^host: //p')
python3 fuzz/run.py "fuzz/target/$host/release/formats" --format package --seed 6
```

PR runs use up to 512 executions or 90 seconds per format. Scheduled and manual runs use `--nightly` for 180 seconds per format. The runner allows another 90 seconds before terminating a stuck process. Each run has a 2 GiB RSS limit, a 60-second per-input timeout, disabled core dumps and an 8 MiB limit per output file. The coverage corpus stays in memory. Temporary files, including failure diagnostics, are discarded. Only the format, seed and counts appear in the job log.

## Retain a regression

The small seed corpus in [run.py](run.py) describes edits to fixtures. Each four-byte instruction selects a little-endian offset, value and operation. Up to eight edits can change, truncate, remove or insert bytes. A seed repeats the campaign settings. Fresh keys, signatures and coverage feedback can change the exact sequence.

For a specific local edit, write only the edit instructions to a private file and run `MOOSEOFT_FORMAT=package cargo +nightly-2026-12-10 fuzz run formats /absolute/path/to/edits` in a private terminal. Keep a minimal deterministic regression beside the affected parser, using public or synthetic data. Follow [private reporting](../SECURITY.md#reporting-a-vulnerability) for suspected vulnerabilities. Never upload crash files, vaults, generated profiles or raw logs.
