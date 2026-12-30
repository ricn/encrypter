#!/bin/sh
# Run from the repository root with the preinstalled interop environment.
set -eu
umask 077
export CARGO_NET_OFFLINE=true
unset MOOSEOFT_GUEST_FIXTURES MOOSEOFT_GUEST_BROWSER DEBUG PWDEBUG
case "${1:-chrome}" in
    --native-only) ;;
    chrome|chromium|msedge|firefox|webkit) export MOOSEOFT_GUEST_BROWSER="${1:-chrome}" ;;
    *) echo 'Usage: tests/guest/exchange.sh [chrome|chromium|msedge|firefox|webkit|--native-only]' >&2; exit 2 ;;
esac
trial="$(mktemp -d)"
trap 'rm -rf "$trial"' EXIT
git rev-parse HEAD
if ! git diff --quiet HEAD -- apps crates tests infra/reader Cargo.toml Cargo.lock; then
    echo "Includes local changes"
fi
rustc -V
python3 -B - <<'PY'
from hashlib import sha256
from importlib.metadata import version
from pathlib import Path
import sys
if not __debug__:
    sys.exit("Enable Python assertions")
print("Python", sys.version.split()[0], *(f"{p} {version(p)}" for p in ("cryptography", "cbor2", "tink")))
for path in ("tests/guest/read_vectors.py", "tests/guest/write_vectors.py", "testdata/packages/guest-v1/vectors.json"):
    print(path, sha256(Path(path).read_bytes()).hexdigest())
PY
if [ -n "${MOOSEOFT_LEGACY_CLI:-}" ]; then
    "$MOOSEOFT_LEGACY_CLI" --version
fi
if [ -n "${MOOSEOFT_GUEST_BROWSER:-}" ]; then
    python3 -B infra/reader/build.py --check
fi
target="$(cargo metadata --offline --locked --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
cargo build --offline --locked --release -p mooseoft
python3 -B tests/guest/test_inputs.py
python3 -B tests/guest/test_vectors.py "$target/release/mooseoft"
cargo test --offline --locked --release -p mooseoft-app --features guest-candidate --test guest_candidate
python3 -B tests/guest/write_vectors.py "$trial/fresh" --boundaries
MOOSEOFT_GUEST_FIXTURES="$trial/fresh" cargo test --offline --locked --release -p mooseoft-app \
    --features guest-candidate --test guest_candidate -- --include-ignored
cargo build --offline --locked --release -p mooseoft --features guest-candidate
cp "$target/release/mooseoft" "$trial/mooseoft"
export MOOSEOFT_TEST_CLI="$(cd "$trial" && pwd)/mooseoft"
cargo build --offline --locked --release -p mooseoft
python3 -B tests/guest/test_share.py "$MOOSEOFT_TEST_CLI"
cargo test --offline --locked --release -p mooseoft --features guest-candidate --bin mooseoft managed_preview_and_stream
cargo test --offline --locked --release -p mooseoft-desktop --features guest-candidate --bin mooseoft-desktop \
    -- --include-ignored --nocapture --test-threads=1 guest_exchange guest_share share_card_refresh_preserves
if [ -n "${MOOSEOFT_GUEST_BROWSER:-}" ]; then
    python3 -B tests/guest/test_reader.py "$MOOSEOFT_GUEST_BROWSER" "$MOOSEOFT_TEST_CLI"
    python3 -B tests/guest/test_accessibility.py "$MOOSEOFT_GUEST_BROWSER"
    python3 -B tests/guest/test_candidate.py "$MOOSEOFT_GUEST_BROWSER" --fresh
fi
