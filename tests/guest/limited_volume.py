"""Small disposable destinations for the guest publication and browser tests."""
from contextlib import contextmanager
import os
from pathlib import Path
from shutil import disk_usage
import subprocess
import sys
from tempfile import NamedTemporaryFile, TemporaryDirectory


@contextmanager
def volume(tmpfs=None):
    if sys.platform == "linux":
        if not tmpfs or not tmpfs.is_mount() or not (6 << 20) <= disk_usage(tmpfs).total <= (8 << 20):
            raise ValueError("Supply a fresh 8 MiB test tmpfs")
        if any(tmpfs.iterdir()):
            raise ValueError("Expected an empty test volume")
        yield tmpfs
        return
    if sys.platform != "darwin" or tmpfs is not None:
        raise ValueError("Use macOS or a disposable Linux runner")
    with TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        image, mount = root / "guest.dmg", root / "volume"
        subprocess.run(["hdiutil", "create", "-quiet", "-size", "32m", "-fs", "HFS+",
                        "-volname", "GuestTest", image], check=True)
        subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-owners", "on", "-mountpoint",
                        mount, image],
                       check=True)
        try:
            yield mount
        finally:
            subprocess.run(["hdiutil", "detach", "-quiet", mount], check=True)


@contextmanager
def low_space(mount):
    usage = disk_usage(mount)
    if not mount.is_mount() or not (5 << 20) < usage.free <= usage.total <= (32 << 20):
        raise ValueError("Refusing to fill anything except a small test volume")
    with NamedTemporaryFile(dir=mount) as filler:
        filler.write(os.urandom(usage.free - (512 << 10)))
        filler.flush()
        if disk_usage(mount).free >= 1 << 20:
            raise RuntimeError("Could not limit available space")
        yield
