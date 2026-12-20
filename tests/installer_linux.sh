#!/usr/bin/env bash
# Run only inside a fresh, disposable test container with read-only inputs.
set -euo pipefail
[[ -f /.dockerenv && -f /input/mooseoft && -f /tests/installer_check.py ]] || exit 1
export LC_ALL=C.UTF-8
case "$1" in
  deb)
    upgrade="/usr/bin/dpkg -i /input/candidate.deb"
    remove="/usr/bin/dpkg --remove mooseoft-desktop"
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y --no-install-recommends /input/previous.deb >/dev/null
    apt-get install -y --no-install-recommends python3 xvfb xdotool mesa-vulkan-drivers \
      fonts-dejavu-core dbus-daemon gnome-keyring openssl desktop-file-utils sudo >/dev/null
    ;;
  rpm)
    upgrade="/usr/bin/rpm -U /input/candidate.rpm"
    remove="/usr/bin/rpm -e mooseoft-desktop"
    dnf -qy --setopt=install_weak_deps=False install /input/previous.rpm >/dev/null
    dnf -qy --setopt=install_weak_deps=False install python3 xorg-x11-server-Xvfb xdotool \
      mesa-vulkan-drivers dejavu-sans-fonts dbus-daemon gnome-keyring openssl desktop-file-utils sudo >/dev/null
    ;;
  archlinux)
    upgrade="/usr/bin/pacman -U --noconfirm /input/candidate.pkg.tar.zst"
    remove="/usr/bin/pacman -R --noconfirm mooseoft-desktop"
    # Docker on the hosted ARM runner rejects the downloader's Landlock
    # rules. Keep the alpm user, syscall filter and package signature checks.
    download=(pacman)
    if [[ $(uname -m) == aarch64 ]]; then
      download+=(--disable-sandbox-filesystem)
    fi
    "${download[@]}" -Syu --noconfirm >/dev/null
    "${download[@]}" -U --noconfirm /input/previous.pkg.tar.zst >/dev/null
    "${download[@]}" -S --needed --noconfirm python xorg-server-xvfb xdotool vulkan-swrast \
      ttf-dejavu dbus gnome-keyring openssl desktop-file-utils sudo >/dev/null
    ;;
  *) exit 1 ;;
esac
# Run the app and Secret Service as an ordinary user. Allow only the fixed
# upgrade and removal commands inside this throwaway container.
useradd -m tester
echo "tester ALL=(root) NOPASSWD: $upgrade, $remove" > /etc/sudoers.d/installer
chmod 440 /etc/sudoers.d/installer
exec sudo -Hu tester dbus-run-session -- bash -ec '
  export DISPLAY=:99
  XDG_RUNTIME_DIR=$(mktemp -d)
  export XDG_RUNTIME_DIR
  Xvfb "$DISPLAY" -screen 0 1280x1024x24 -nolisten tcp &
  openssl rand -hex 32 | gnome-keyring-daemon --unlock --components=secrets >/dev/null
  gnome-keyring-daemon --start --components=secrets >/dev/null
  exec python3 -B /tests/installer_check.py "$@"
' check "$upgrade" "$remove"
