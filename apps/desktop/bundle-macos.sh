#!/bin/sh
# Build a local Finder-launchable app. Pass --debug for a development build.
set -eu
cd "$(dirname "$0")/../.."
# Use a single stamp for both the executable and Finder's Get Info panel.
export MOOSEOFT_BUILD_NUMBER="${MOOSEOFT_BUILD_NUMBER:-${SOURCE_DATE_EPOCH:-$(date +%s)}}"
out="${CARGO_TARGET_DIR:-target}"
case "${1:-}" in
    --debug) out="$out/debug"; cargo build --locked -p mooseoft-desktop ;;
    '') out="$out/release"; cargo build --locked --release -p mooseoft-desktop ;;
    --from-release)
        # Package the already audited build in a fresh staging directory.
        out=${2:?expected directory containing mooseoft-desktop}
        test ! -e "$out/Mooseoft Encrypter.app"
        ;;
    *) echo "Usage: $0 [--debug | --from-release DIR]" >&2; exit 2 ;;
esac
bundle="$out/Mooseoft Encrypter.app/Contents"
mkdir -p "$bundle/MacOS" "$bundle/Resources"
cp apps/desktop/Info.plist "$bundle/Info.plist"
version=$("$out/mooseoft-desktop" --version)
version=${version##* }
version=${version%%[-+]*}
plutil -insert CFBundleShortVersionString -string "$version" "$bundle/Info.plist"
plutil -insert CFBundleVersion -string "$MOOSEOFT_BUILD_NUMBER" "$bundle/Info.plist"
cp "$out/mooseoft-desktop" "$bundle/MacOS/Mooseoft Encrypter"
cp apps/desktop/assets/Mooseoft.icns "$bundle/Resources/"
install -m 644 LICENSE apps/desktop/assets/DM-Sans-LICENSE.txt apps/desktop/assets/Lucide-LICENSE.txt "$bundle/Resources/"
codesign --force --sign - "$bundle/.."
printf '%s\n' "$out/Mooseoft Encrypter.app"
