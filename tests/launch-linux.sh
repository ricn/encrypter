#!/usr/bin/env bash
# xvfb-run gives this check its own display. HOME is a temporary directory.
set -euo pipefail
unset WAYLAND_DISPLAY MOOSEOFT_HOME XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
export XDG_RUNTIME_DIR="$HOME"
"$1" --home "$HOME/profile" &
desktop=$!
trap 'kill "$desktop" 2>/dev/null || true; wait "$desktop" || true' EXIT

timeout 30s xdotool search --sync --onlyvisible --name '^Mooseoft Encrypter$'
sleep 1
kill -0 "$desktop"
xdotool search --onlyvisible --name '^Mooseoft Encrypter$'
