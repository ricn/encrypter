#!/usr/bin/env bash
# Run only on a fresh macOS worker. The final checks change the disposable
# account's Keychain selection and provision the machine policy store.
set -euo pipefail
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "${RUNNER_OS:-}" = macOS

cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::undocumented_unsafe_blocks
cargo build --locked --release --workspace
MOOSEOFT_TEST_CLI="$PWD/target/release/mooseoft" cargo test --locked --workspace --release
./target/release/mooseoft --help

bundle=$(apps/desktop/bundle-macos.sh)
for notice in LICENSE apps/desktop/assets/DM-Sans-LICENSE.txt apps/desktop/assets/Lucide-LICENSE.txt; do
    cmp "$notice" "$bundle/Contents/Resources/${notice##*/}"
done
codesign --verify --strict "$bundle"
python3 -B tests/review_terminal.py target/release/mooseoft
python3 -B tests/native_recovery.py
python3 -B tests/managed_installation.py
