"""Observe real Chromium download outcomes independently of the guest reader."""
import argparse
from contextlib import nullcontext
import os
from pathlib import Path
import signal
import subprocess
from tempfile import TemporaryDirectory
import time

from limited_volume import low_space, volume

# Browser download behavior, on a volume too small for the largest attachment.
EXPECTED = bytes(range(256)) * 16384
MARKER = b"occupied"


def check_process(rows, runner, browser):
    """Only the disposable browser launched by this run's Playwright driver."""
    parents = dict(tuple(map(int, row.split())) for row in rows.splitlines())
    driver = parents.get(browser)
    if browser <= 1 or not driver or parents.get(driver) != runner:
        raise ValueError("Refusing to interrupt a browser outside this test")


def inspect_downloads(folder):
    """Report only the marker state and lengths. Every other byte must match."""
    marker = "absent"
    lengths = []
    for path in folder.iterdir():
        assert path.is_file() and not path.is_symlink() and path.stat().st_size <= len(EXPECTED)
        data = path.read_bytes()
        if path.name == "sample.bin" and data == MARKER:
            marker = "preserved"
        else:
            assert data == EXPECTED[:len(data)], "unexpected download contents"
            lengths.append(len(data))
    return marker, sorted(lengths)


def wait_for_write(folder, target):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        for path in folder.iterdir():
            if path == target:
                continue
            try:
                length = path.stat().st_size
            except FileNotFoundError:
                continue
            if 0 < length < len(EXPECTED):
                return length
    raise AssertionError("Missed the partial write. Rerun the timing trial.")


def trial(engine, mount, folder, case, pair):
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
            elif case in ("race", "interrupt"):
                length = wait_for_write(folder, target)
                if case == "race":
                    with target.open("xb") as file:
                        file.write(MARKER)
                    events.append("created")
                else:
                    # A clean browser exit can wait for downloads to finish.
                    events.append("closing")
                    os.kill(pid, signal.SIGKILL)
                print(case, "observed partial bytes", length, flush=True)

        session.once("Browser.downloadWillBegin", begin)
        session.on("Browser.downloadProgress", lambda event: events.append(event["state"]))
        with low_space(mount) if case == "low" else nullcontext():
            try:
                page.locator("#download").click()
                page.get_by_text("Download requested", exact=False).wait_for()
                deadline = time.monotonic() + 10
                while not {"completed", "canceled"}.intersection(events) and time.monotonic() < deadline:
                    page.wait_for_timeout(25)
                page.wait_for_timeout(2000)
            except Error:
                if case != "interrupt" or "closing" not in events:
                    raise
            assert "begin" in events
            if case == "interrupt":
                time.sleep(2)
                assert "closing" in events and not page.context.browser.is_connected()
            else:
                assert events[-1] in ("completed", "canceled")
                audit.expected = 1
                audit.clean()
                audit.inspect(pending_url=True)
            marker, lengths = inspect_downloads(folder)
            print(case, "browser", events[-1], "marker", marker, "bytes", lengths, flush=True)
            if case == "race":
                assert "created" in events, "missed the competing write"
            if case not in ("empty", "race"):
                assert marker == "preserved" and target.stat().st_ino == identity
            if case in ("empty", "occupied", "race"):
                assert "completed" in events
                assert lengths == [0 if case == "empty" else len(EXPECTED)]
                assert all(file.suffix == ".bin" for file in folder.iterdir())
                if case == "empty":
                    assert target.is_file()
            if case == "low":
                assert "completed" not in events and len(EXPECTED) not in lengths


if __name__ == "__main__":
    if not __debug__ or os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Enable assertions and disable browser diagnostics")
    from test_privacy import fixtures

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", choices=("chrome", "msedge", "chromium"))
    parser.add_argument("--tmpfs", type=Path, help="empty 8 MiB tmpfs on a disposable Linux runner")
    args = parser.parse_args()
    with TemporaryDirectory() as root, volume(args.tmpfs) as mount:
        empty, sample = fixtures(Path(root), ("guest-only", f"size-{len(EXPECTED)}"))
        for case in ("empty", "occupied", "race", "low", "cancel", "interrupt"):
            with TemporaryDirectory(dir=mount) as folder:
                trial(args.browser, mount, Path(folder), case, empty if case == "empty" else sample)
