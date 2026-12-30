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
# Verify the archive, the client inventory patch and the entire updated lock.
crate=cargo-auditable-0.7.8
curl -fsSL --retry 3 --max-time 60 --max-filesize 1048576 \
    "https://static.crates.io/crates/cargo-auditable/$crate.crate" -o "$work/tool.crate"
verify_digest "$work/tool.crate" fb53604bb3adb21bf08e2ba8277a9b6aa33e3d67345adf53f9889a71b3978cf2
tar -xzf "$work/tool.crate" -C "$work"
patch="$PWD/compat/cargo-auditable/client-tree.patch"
# Keep the archive's LF bytes even on Windows, where Git normally writes CRLF.
(cd "$work/$crate" && git -c core.autocrlf=false apply --no-index "$patch")
verify_digest "$work/$crate/src/collect_audit_data.rs" ca732f65207676640c160eb3285ea29fbd55837d8afe1e03874887b32d28f033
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

# Use the same verified packaging tools on both Linux and both Windows hosts.
case "$(python3 -c 'import sys; print(sys.platform)')" in
    linux)
        case "$(uname -m)" in
            aarch64) cpu=arm64; sha=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde ;;
            x86_64) cpu=x86_64; sha=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15 ;;
            *) exit 1 ;;
        esac
        curl -fsSL --retry 3 --max-time 120 --max-filesize 67108864 \
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_${cpu}.tar.gz" \
            -o "$work/nfpm.tar.gz"
        verify_digest "$work/nfpm.tar.gz" "$sha"
        tar -xzf "$work/nfpm.tar.gz" -C "$tools/bin" nfpm
        ;;
    win32)
        curl -fsSL --retry 3 --max-time 120 --max-filesize 67108864 \
            https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x86.exe \
            -o "$work/inno.exe"
        verify_digest "$work/inno.exe" 03446e46f5da932e408881168c01afc59cc667cb5bc927d839c5526ace5cc0d3
        MSYS2_ARG_CONV_EXCL='*' "$work/inno.exe" /PORTABLE=1 /CURRENTUSER /VERYSILENT \
            /NOICONS /SUPPRESSMSGBOXES /NORESTART "/DIR=$(cygpath -aw "$tools/inno")"
        ;;
esac
