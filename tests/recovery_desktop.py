"""Drive the released UI only on a private X display or a disposable Windows runner."""

from contextlib import contextmanager
from pathlib import Path
import subprocess
import sys
import time

from release_exchange import linux_encrypt, windows_encrypt


@contextmanager
def desktop_process(command, **streams):
    with subprocess.Popen(command, stderr=subprocess.DEVNULL, **streams) as app:
        try:
            yield app
        finally:
            if app.poll() is None:
                app.kill()


def xdo(*args):
    return subprocess.check_output(["xdotool", *map(str, args)], text=True, timeout=20).strip()


def focus(title):
    window = xdo("search", "--sync", "--onlyvisible", "--name", f"^{title}$")
    xdo("windowfocus", "--sync", window)
    time.sleep(0.6)
    return window


def click(window, x, y):
    xdo("mousemove", "--window", window, x, y, "click", 1)


@contextmanager
def file_chooser(folder):
    # The portal only supplies file paths. Desktop still handles key selection,
    # verification, review and publication through its normal controls.
    command = [sys.executable, "-B", Path(__file__).with_name("recovery_chooser.py"), folder / "choice"]
    with desktop_process(command, stdout=subprocess.PIPE) as portal:
        if portal.stdout.readline() != b"ready\n":
            raise RuntimeError("Private file chooser failed")
        yield


def select_path(folder, action, path, window, x, y):
    choice = folder / "choice"
    choice.write_text(f"{action}\n{path}")
    click(window, x, y)
    deadline = time.monotonic() + 8
    while choice.exists():
        if time.monotonic() >= deadline:
            raise TimeoutError("Desktop did not request the expected path")
        time.sleep(0.1)
    time.sleep(0.6)


def encrypt(desktop, home, source, archive):
    command = [desktop, "--home", home, "--stdout"]
    with archive.open("xb") as output:
        if source.is_file():
            with source.open("rb") as stream, desktop_process(
                [*command, "-"], stdin=stream, stdout=output
            ) as app:
                (windows_encrypt if sys.platform == "win32" else linux_encrypt)(app)
                app.wait(timeout=30)
        else:
            with desktop_process(command, stdout=output) as app:
                window = focus("Mooseoft Encrypter")
                xdo("key", "ctrl+n")
                time.sleep(0.8)
                select_path(home.parent, "open", source, window, 886, 165)
                click(window, 906, 700)  # Save encrypted copy
                app.wait(timeout=30)
        if app.returncode != 0:
            raise RuntimeError("Desktop encryption failed")


def decrypt(desktop, home, archive, dest, words):
    with desktop_process([desktop, "--home", home, archive], stdout=subprocess.DEVNULL):
        window = focus("Mooseoft Encrypter")
        # The no-identity instructions wrap to two lines at the default width.
        click(window, 548, 249)  # Recovery words
        time.sleep(0.5)
        click(window, 330, 465)  # First word
        # The public fixture stays on this isolated X server. No secret in argv.
        with desktop_process(["xclip", "-selection", "clipboard", "-quiet"],
                             stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as clip:
            clip.stdin.write(words)
            clip.stdin.close()
            time.sleep(0.3)
            xdo("key", "ctrl+v")
            time.sleep(0.5)
        click(window, 906, 700)  # Check file and sender
        time.sleep(1.2)
        # Align the bottom of both the file and collection review with the viewport.
        xdo("windowsize", "--sync", window, 1010, 460)
        time.sleep(0.4)
        xdo("mousemove", "--window", window, 500, 300, "click", "--repeat", 15, 5)
        time.sleep(0.4)
        select_path(home.parent, "save", dest, window, 835, 402)
        deadline = time.monotonic() + 15
        while not dest.exists():
            if time.monotonic() >= deadline:
                raise TimeoutError("Desktop did not publish the reviewed export")
            time.sleep(0.2)
