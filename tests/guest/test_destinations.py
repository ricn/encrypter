"""Observe real Chromium download outcomes independently of the guest reader."""
import argparse
from contextlib import contextmanager, nullcontext
import os
from pathlib import Path
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from limited_volume import low_space, volume

# Default to the 32 MiB guest limit; only the low-space case uses the small volume.
LIMIT = 32 * 1024 * 1024
EXPECTED = bytes(range(256)) * (LIMIT // 256)
MARKER = b"occupied"


def check_process(rows, runner, browser):
    """Only the disposable browser launched by this run's Playwright driver."""
    parents = dict(tuple(map(int, row.split())) for row in rows.splitlines())
    driver = parents.get(browser)
    if browser <= 1 or not driver or parents.get(driver) != runner:
        raise ValueError("Refusing to interrupt a browser outside this test")


def inspect_downloads(folder, expected=EXPECTED):
    """Report only the marker state and lengths. Every other byte must match."""
    marker = "absent"
    lengths = []
    for path in folder.iterdir():
        assert path.is_file() and not path.is_symlink() and path.stat().st_size <= len(expected)
        data = path.read_bytes()
        if path.name == "sample.bin" and data == MARKER:
            marker = "preserved"
        else:
            assert data == expected[:len(data)], "unexpected download contents"
            lengths.append(len(data))
    return marker, sorted(lengths)


def watch_partial_write(folder, target, size, allow_complete, stop, action):
    """Poll directly from the click to catch fast local writes before rename."""
    deadline = time.monotonic() + 15
    while not stop.is_set() and time.monotonic() < deadline:
        for path in folder.iterdir():
            if path == target:
                continue
            try:
                length = path.stat().st_size
            except FileNotFoundError:
                continue
            if 0 < length < size or (allow_complete and length == size):
                action(length)
                return
        time.sleep(0.0005)


@contextmanager
def download_volume(mount, size, separate=None):
    """Provide a separate mount large enough for 32 MiB when exercising mid-write cases."""
    if size <= 4 * 1024 * 1024 and separate is None:
        yield mount
        return
    if separate is not None:
        if not separate.is_mount() or any(separate.iterdir()):
            raise ValueError("Supply an empty mounted disposable volume")
        yield separate
        return
    if sys.platform == "darwin":
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            image, target = root / "guest-downloads.dmg", root / "volume"
            subprocess.run(["hdiutil", "create", "-quiet", "-size", "64m", "-fs", "HFS+",
                            "-volname", "GuestDownloads", image], check=True)
            subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-owners", "on",
                            "-mountpoint", target, image], check=True)
            try:
                yield target
            finally:
                subprocess.run(["hdiutil", "detach", "-quiet", target], check=True)
        return
    with TemporaryDirectory() as tmp:
        yield Path(tmp).resolve()


def trial(engine, mount, folder, case, pair, expected=EXPECTED):
    from threading import Event, Thread
    from playwright.sync_api import Error
    from browser import browser
    from test_privacy import Audit, serve_https

    target = folder / "sample.bin"
    if case not in ("empty", "race"):
        target.write_bytes(MARKER)
        identity = target.stat().st_ino
    with browser(name=engine, local_https=True, native_downloads=folder) as page:
        session = page.context.browser.new_browser_cdp_session()
        session.send("Browser.setDownloadBehavior", {"behavior": "default", "eventsEnabled": True})
        with serve_https() as url:
            audit = Audit(page, url)
            audit.ready(page.goto(url))
        page.context.set_offline(True)
        audit.choose(pair)
        audit.review(pair)
        events = []
        if case == "interrupt":
            processes = session.send("SystemInfo.getProcessInfo")["processInfo"]
            pid, = [p["id"] for p in processes if p["type"] == "browser"]
            check_process(subprocess.check_output(["ps", "-axo", "pid=,ppid="]), os.getpid(), pid)

        def begin(event):
            assert event["suggestedFilename"] == "sample.bin"
            events.append("begin")
            if case == "cancel":
                session.send("Browser.cancelDownload", {"guid": event["guid"]})

        stop_watch = Event()
        watch_error = []

        def on_partial(length):
            try:
                if case == "race":
                    with target.open("xb") as file:
                        file.write(MARKER)
                    events.append("created")
                else:
                    # A clean browser exit can wait for downloads to finish.
                    events.append("closing")
                    os.kill(pid, signal.SIGKILL)
                print(case, "observed partial bytes", length, flush=True)
            except BaseException as exc:
                watch_error.append(exc)

        watcher = None
        if case in ("race", "interrupt"):
            watcher = Thread(
                target=watch_partial_write,
                args=(folder, target, len(expected), case == "race", stop_watch, on_partial),
                daemon=True,
            )

        session.once("Browser.downloadWillBegin", begin)
        session.on("Browser.downloadProgress", lambda event: events.append(event["state"]))
        with low_space(mount) if case == "low" else nullcontext():
            try:
                if watcher is not None:
                    watcher.start()
                page.locator("#download").click()
                page.get_by_text("Download requested", exact=False).wait_for()
                deadline = time.monotonic() + 30
                while not {"completed", "canceled"}.intersection(events) and time.monotonic() < deadline:
                    page.wait_for_timeout(25)
                page.wait_for_timeout(2000)
            except Error:
                if case != "interrupt" or "closing" not in events:
                    raise
            finally:
                stop_watch.set()
                if watcher is not None:
                    watcher.join(timeout=5)
            if watch_error:
                raise watch_error[0]
            assert "begin" in events
            if case == "interrupt":
                time.sleep(2)
                assert "closing" in events and not page.context.browser.is_connected()
            else:
                assert events[-1] in ("completed", "canceled")
                audit.expected = 1
                audit.clean()
                audit.inspect(pending_url=True)
            marker, lengths = inspect_downloads(folder, expected)
            print(case, "browser", events[-1], "marker", marker, "bytes", lengths, flush=True)
            if case == "race":
                assert "created" in events, "missed the competing write"
            if case not in ("empty", "race"):
                assert marker == "preserved" and target.stat().st_ino == identity
            if case in ("empty", "occupied", "race"):
                assert "completed" in events
                assert lengths == [0 if case == "empty" else len(expected)]
                assert all(file.suffix == ".bin" for file in folder.iterdir())
                if case == "empty":
                    assert target.is_file()
            if case == "low":
                assert "completed" not in events and len(expected) not in lengths


if __name__ == "__main__":
    if not __debug__ or os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Enable assertions and disable browser diagnostics")
    from test_privacy import fixtures

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", choices=("chrome", "msedge", "chromium"))
    parser.add_argument("--tmpfs", type=Path, help="empty 8 MiB tmpfs on a disposable Linux runner")
    parser.add_argument("--download-volume", type=Path,
                        help="optional separate empty mount (e.g. 48 MiB tmpfs) for 32 MiB cases")
    parser.add_argument("--size", choices=("4m", "32m"), default="32m",
                        help="non-empty payload size to exercise (default: 32m)")
    args = parser.parse_args()
    size = (4 if args.size == "4m" else 32) * 1024 * 1024
    expected = EXPECTED[:size]
    with TemporaryDirectory() as root, volume(args.tmpfs) as mount, \
            download_volume(mount, size, args.download_volume) as downloads:
        empty, sample = fixtures(Path(root), ("guest-only", f"size-{size}"))
        for case in ("empty", "occupied", "race", "low", "cancel", "interrupt"):
            parent = mount if case == "low" else downloads
            with TemporaryDirectory(dir=parent) as folder:
                trial(args.browser, mount, Path(folder), case,
                      empty if case == "empty" else sample, expected)
