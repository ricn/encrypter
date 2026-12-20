"""Install only in disposable systems. Never print credential or archive contents."""

from contextlib import nullcontext
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from native_recovery import temporary_keychain
from packaged_recovery import OWNER, device, enroll, prepare_windows_folder, run
from release_candidate import BUNDLE, BUNDLE_EXECUTABLE, digest
from recovery_desktop import encrypt as desktop_encrypt
from release_installers import UPGRADE_MARKER


def check(condition, message):
    if not condition:
        raise ValueError(message)


def command(*args):
    subprocess.run(args, check=True, timeout=120)


def exercise(folder, cli, installed, files, upgrade, remove, *, vault=False):
    """Use one profile throughout, including after the uninstaller has run."""
    if sys.platform in ("win32", "linux"):
        check(installed.read_bytes() == UPGRADE_MARKER, "Missing initial installation")
    home = folder / "profile"
    owner = [cli, "--home", home]
    password = secrets.token_hex(24).encode() if vault else None
    unlock = [(b"Vault passphrase: ", password)] if vault else []
    enroll(owner, "Installer test", OWNER["mnemonic"].encode(), password)
    before = device(owner)
    sample = folder / "sample"
    sample.write_bytes(os.urandom(256))
    archive = folder / "sample.moose"
    run(owner, "encrypt", sample, "--out", archive, replies=unlock)
    saved = {archive: digest(archive)}

    def verify_identity():
        check(device(owner) == before, "Identity changed")
        for path, expected in saved.items():
            check(digest(path) == expected, "User archive changed")
            plaintext = run(owner, "decrypt", path, "--out", "-", replies=unlock)
            check(plaintext == sample.read_bytes(), "Cannot use the original credential")

    upgrade()
    for path, original in files.items():
        check(not path.is_symlink() and digest(path) == digest(original), "Installed payload changed")
    command(installed, "--version")
    if sys.platform in ("win32", "linux"):
        # The Windows enrollment prompt detaches its private console. Use the
        # recovery driver's explicit input file and run the CLI with stdin closed.
        other = folder / "desktop.moose"
        desktop_encrypt(installed, home, sample, other)
        saved[other] = digest(other)
    elif not vault:
        # A hosted Mac has a graphical session. Keep the local check headless.
        with subprocess.Popen([installed, "--home", home], stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL) as app:
            try:
                time.sleep(3)
                check(app.poll() is None, "Desktop exited during launch")
            finally:
                if app.poll() is None:
                    app.kill()
    verify_identity()
    remove()
    check(not any(p.exists() or p.is_symlink() for p in files), "Installed files left behind")
    verify_identity()


def linux(folder, update, remove):
    installed = Path("/usr/bin/mooseoft-desktop")
    entry = Path("/usr/share/applications/com.mooseoft.encrypter.desktop")
    icon = Path("/usr/share/icons/hicolor/256x256/apps/com.mooseoft.encrypter.png")
    files = {installed: Path("/input/desktop/mooseoft-desktop"), entry: Path("/input/entry"),
             icon: Path("/input/icon")}
    for name in ("LICENSE", "DM-Sans-LICENSE.txt", "Lucide-LICENSE.txt"):
        files[Path("/usr/share/licenses/mooseoft-desktop") / name] = Path("/input/desktop") / name

    def upgrade():
        command("sudo", "-n", *update.split())
        command("desktop-file-validate", entry)

    exercise(folder, Path("/input/mooseoft"), installed, files, upgrade,
             lambda: command("sudo", "-n", *remove.split()))


def windows(folder, cli, binary, installer, previous):
    prepare_windows_folder(folder)
    dest = folder / "Mooseoft Encrypter"
    installed = dest / binary.name
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Mooseoft Encrypter.lnk"
    flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    check(not shortcut.exists(), "Use a clean Windows account")
    command(previous, *flags, f"/DIR={dest}")
    check(installed.is_file() and shortcut.is_file(), "Missing installation or Start menu link")

    def upgrade():
        command(installer, *flags)
        check(shortcut.is_file(), "Start menu link disappeared during upgrade")

    def remove():
        command(dest / "unins000.exe", *flags)
        check(not shortcut.exists(), "Start menu link left behind")

    files = {dest / p.name: p for p in binary.parent.iterdir()}
    exercise(folder, cli, installed, files, upgrade, remove)


def macos(folder, cli, binary, installer):
    mount = folder / "mount"
    mount.mkdir()
    dest = folder / "Applications" / BUNDLE
    installed = folder / "Applications" / BUNDLE_EXECUTABLE
    bundle = binary.parents[2]
    files = {dest / p.relative_to(bundle): p for p in bundle.rglob("*") if p.is_file()}
    command("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, installer)
    try:
        check(os.readlink(mount / "Applications") == "/Applications", "Missing Applications link")
        shutil.copytree(mount / BUNDLE, dest)
        command("codesign", "--verify", "--strict", dest)

        def upgrade():
            shutil.rmtree(dest)
            shutil.copytree(mount / BUNDLE, dest)
            command("codesign", "--verify", "--strict", dest)

        hosted = os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
        with temporary_keychain(folder) if hosted else nullcontext():
            exercise(folder, cli, installed, files, upgrade, lambda: shutil.rmtree(dest),
                     vault=not hosted)
    finally:
        command("hdiutil", "detach", mount)


def main():
    if sys.platform == "win32":
        check(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted",
              "Windows installer tests require a disposable hosted account")
        tempfile.tempdir = str(Path(os.environ["LOCALAPPDATA"]).resolve(strict=True))
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        if sys.platform == "linux":
            check(Path("/.dockerenv").is_file(), "Installer check requires an isolated container")
            linux(folder, *sys.argv[1:])
        elif sys.platform == "win32":
            windows(folder, *map(Path, sys.argv[1:]))
        else:
            macos(folder, *map(Path, sys.argv[1:]))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        # Some Keychain commands include a temporary password in their arguments.
        import traceback
        frames = traceback.extract_tb(error.__traceback__)
        lines = [f"{Path(frame.filename).name}:{frame.lineno}" for frame in frames
                 if Path(frame.filename).parent == Path(__file__).parent]
        code = getattr(error, "winerror", None) or getattr(error, "errno", None) or 0
        sys.exit(f"Installer check failed ({type(error).__name__}, OS {code}) at {', '.join(lines)}")
