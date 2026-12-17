#!/usr/bin/env bash
# Run from the repository root so rustup selects the workspace toolchain.
set -euo pipefail
tools="$PWD/target/release-tools"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

verify_digest() {
    python3 - "$1" "$2" <<'PY'
import hashlib
from pathlib import Path
import sys

if hashlib.sha256(Path(sys.argv[1]).read_bytes()).hexdigest() != sys.argv[2]:
    raise SystemExit("Unexpected release tool source or lockfile digest")
PY
}

# The published 0.7.8 lock predates the serde_json and rustix fixes.
# Keep the original sources and verify the entire updated lock before building.
crate=cargo-auditable-0.7.8
curl -fsSL --retry 3 --max-time 60 --max-filesize 1048576 \
    "https://static.crates.io/crates/cargo-auditable/$crate.crate" -o "$work/tool.crate"
verify_digest "$work/tool.crate" fb53604bb3adb21bf08e2ba8277a9b6aa33e3d67345adf53f9889a71b3978cf2
tar -xzf "$work/tool.crate" -C "$work"
for pin in serde_json@1.0.157 rustix@1.1.6 libc@0.2.191 linux-raw-sys@0.12.1 zmij@1.0.23; do
    cargo update --manifest-path "$work/$crate/Cargo.toml" -p "${pin%@*}" --precise "${pin#*@}"
done
verify_digest "$work/$crate/Cargo.lock" b7806834bf54df82bf1fa257870bafea6fdb4c4d22e122ab58716c2a60b799cf
cargo install --root "$tools" --locked --path "$work/$crate"
cargo install --root "$tools" --locked rust-audit-info@0.5.4
# The last published cargo-audit lock (0.23.0) includes yanked and affected
# packages. Return to a release tag once its lock passes the same checks.
cargo install --root "$tools" --locked --git https://github.com/rustsec/rustsec \
    --rev 5e1cc17be066e5cc1381c8c0cef20f003a0a3ee3 cargo-audit
