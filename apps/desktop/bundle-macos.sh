#!/bin/sh
# Build a local Finder-launchable app. Pass --debug for a development build.
set -eu
cd "$(dirname "$0")/../.."
case "${1:-}" in
    --debug) profile=debug; cargo build --locked -p mooseoft-desktop ;;
    '') profile=release; cargo build --locked --release -p mooseoft-desktop ;;
    *) echo "Usage: $0 [--debug]" >&2; exit 2 ;;
esac
out="${CARGO_TARGET_DIR:-target}/$profile"
bundle="$out/Mooseoft Encrypter.app/Contents"
mkdir -p "$bundle/MacOS" "$bundle/Resources"
cp apps/desktop/Info.plist "$bundle/Info.plist"
cp "$out/mooseoft-desktop" "$bundle/MacOS/Mooseoft Encrypter"
cp apps/desktop/assets/Mooseoft.icns "$bundle/Resources/"
codesign --force --sign - "$bundle/.."
printf '%s\n' "$out/Mooseoft Encrypter.app"
