"""Exchange a synthetic file using only the two executables extracted from the ZIPs."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def exchange(cli, desktop):
    # Compile before isolating HOME. Only the test can enroll without a user prompt.
    build = subprocess.check_output([
        "cargo", "test", "--locked", "--release", "-p", "mooseoft-app",
        "--test", "packaged_clients", "--no-run", "--message-format=json-render-diagnostics",
    ])
    [binary] = [msg["executable"] for msg in map(json.loads, build.splitlines())
                if msg.get("executable") and msg["target"]["name"] == "packaged_clients"]
    command = [binary, "--ignored", "--exact", "desktop_to_cli", "--nocapture"]
    env = dict(os.environ, MOOSEOFT_PACKAGED_CLI=str(cli), MOOSEOFT_PACKAGED_DESKTOP=str(desktop),
               MOOSEOFT_TEST_PYTHON=sys.executable)
    with tempfile.TemporaryDirectory() as home:
        if sys.platform == "linux":
            for key in ("WAYLAND_DISPLAY", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME",
                        "GNOME_KEYRING_CONTROL", "DBUS_SESSION_BUS_ADDRESS"):
                env.pop(key, None)
            env.update(HOME=home, XDG_RUNTIME_DIR=home)
            command = ["xvfb-run", "-a", "dbus-run-session", "--", "bash", "-ec", """
                openssl rand -hex 32 | gnome-keyring-daemon --unlock --components=secrets >/dev/null
                gnome-keyring-daemon --start --components=secrets >/dev/null
                exec "$@"
            """, "exchange", *command]
        result = subprocess.run(command, env=env, stdout=subprocess.PIPE, check=True, timeout=120)
        if b"test result: ok. 1 passed; 0 failed;" not in result.stdout:
            raise ValueError("Packaged client test did not run")
    print("Packaged Desktop encrypted a file and the packaged CLI restored identical bytes")


def linux_encrypt(process):
    def xdo(*args):
        return subprocess.check_output(["xdotool", *args], text=True, timeout=35).strip()

    window = xdo("search", "--sync", "--onlyvisible", "--name", "^Mooseoft Encrypter$")
    xdo("windowfocus", "--sync", window)
    xdo("key", "ctrl+n")
    time.sleep(1)
    # Save encrypted copy is anchored to the bottom right of the file view.
    size = dict(line.split("=") for line in xdo("getwindowgeometry", "--shell", window).splitlines())
    xdo("mousemove", "--window", window, str(int(size["WIDTH"]) - 100),
        str(int(size["HEIGHT"]) - 28), "click", "1")


def windows_encrypt(process):
    import ctypes as c
    from ctypes import wintypes as w

    # Target only the child window. Never send input to the foreground application.
    user = c.WinDLL("user32", use_last_error=True)
    user.FindWindowExW.restype = w.HWND
    user.FindWindowExW.argtypes = [w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR]
    end = time.monotonic() + 30
    while True:
        hwnd = None
        while handle := user.FindWindowExW(None, hwnd, None, "Mooseoft Encrypter"):
            hwnd = w.HWND(handle)
            owner = w.DWORD()
            user.GetWindowThreadProcessId(hwnd, c.byref(owner))
            if owner.value == process.pid and user.IsWindowVisible(hwnd):
                break
        else:
            if process.poll() is not None or time.monotonic() >= end:
                raise RuntimeError("Packaged Desktop did not show a window")
            time.sleep(0.25)
            continue
        break
    rect = w.RECT()
    if not user.GetClientRect(hwnd, c.byref(rect)):
        raise c.WinError(c.get_last_error())
    scale = user.GetDpiForWindow(hwnd) / 96

    def click(x, y):
        point = round(x) | (round(y) << 16)
        for message, flags in [(0x0200, 0), (0x0201, 1), (0x0202, 0)]:  # move, press, release
            if not user.PostMessageW(hwnd, message, flags, point):
                raise c.WinError(c.get_last_error())

    time.sleep(1)
    click(350 * scale, 190 * scale)  # Encrypt on the File desk
    time.sleep(1)
    click(rect.right - 100 * scale, rect.bottom - 28 * scale)  # Save encrypted copy


def desktop_to_cli(home, cli, desktop):
    # Redirect both handles explicitly, including for the Windows GUI subsystem.
    sample = b"Mooseoft package exchange\x00\xff\r\n"
    archive = home.parent / "test.moose"
    with archive.open("xb") as output, subprocess.Popen(
        [desktop, "--home", home, "--stdout", "-"], stdin=subprocess.PIPE, stdout=output,
        stderr=subprocess.DEVNULL,
    ) as process:
        try:
            process.stdin.write(sample)
            process.stdin.close()
            (linux_encrypt if sys.platform == "linux" else windows_encrypt)(process)
            if process.wait(timeout=30):
                raise ValueError("Desktop did not finish encryption")
        finally:
            if process.poll() is None:
                process.kill()
    result = subprocess.run([cli, "--home", home, "decrypt", archive, "--out", "-"],
                            capture_output=True, timeout=30, check=True)
    if result.stdout != sample:
        raise ValueError("Packaged CLI recovered different bytes")


if __name__ == "__main__":
    desktop_to_cli(*map(Path, sys.argv[1:]))
