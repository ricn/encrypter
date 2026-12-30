#!/usr/bin/env bash
# Run only in the hosted workspace job. Never mount a volume over existing data.
set -euo pipefail
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
umask 077

# Resolve the exact executables even with a separate coverage target directory.
cargo_executable() {
    cargo "$@" --locked --release --message-format=json-render-diagnostics |
        jq -ser '[.[] | select(.reason == "compiler-artifact" and .executable) | .executable] |
                 if length == 1 then .[0] else error("expected one test target") end'
}

desktop=$(cargo_executable test --no-run -p mooseoft-desktop --features guest-candidate --bin mooseoft-desktop)
cli=$(cargo_executable build -p mooseoft --features guest-candidate --bin mooseoft)
args=("$cli" "$desktop")
if [[ "$RUNNER_OS" == Linux ]]; then
    platform=$(cargo_executable test --no-run -p mooseoft-platform --lib)
    scratch=$(mktemp -d)
    sudo mount -t tmpfs -o "size=8m,mode=0700,uid=$(id -u),nodev,nosuid,noexec" tmpfs "$scratch"
    trap 'sudo umount "$scratch" && rmdir "$scratch"' EXIT
    args+=(--tmpfs "$scratch" --platform "$platform")
else
    # Linux already exercises the guest CLI terminal in exchange.sh.
    python3 -B tests/guest/test_share.py "$cli"
fi

python3 -B tests/guest/test_space.py "${args[@]}"
