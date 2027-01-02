"""Audit the assembled guest reader and downloads in retail Firefox via geckodriver."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import ssl
import subprocess
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

from limited_volume import low_space, volume
from test_destinations import (
    EXPECTED, LIMIT, MARKER, check_process, download_volume, inspect_downloads,
)
import verify

HERE = Path(__file__).resolve().parent


def firefox_capabilities(download_dir, binary=None):
    """Headless disposable retail Firefox blocking all external HTTP(S)."""
    options = {
        "args": ["-headless"],
        "prefs": {
            "browser.download.folderList": 2,
            "browser.download.dir": str(download_dir),
            "browser.download.useDownloadDir": True,
            "browser.download.always_ask_before_handling_new_types": False,
            "browser.helperApps.neverAsk.saveToDisk": "application/octet-stream",
            "browser.download.manager.showWhenStarting": False,
            "dom.disable_open_during_load": False,
        },
    }
    if binary:
        options["binary"] = str(binary)
    return {
        "browserName": "firefox",
        "acceptInsecureCerts": True,
        "proxy": {
            "proxyType": "manual",
            "httpProxy": "127.0.0.1:1",
            "sslProxy": "127.0.0.1:1",
            "noProxy": ["127.0.0.1"],
        },
        "moz:firefoxOptions": options,
    }


@contextmanager
def serve_audited_https(body=None, headers=None):
    """Serve the built reader (or a single test document) over loopback HTTPS and count requests."""
    from test_reader import OUT, reader

    requests = []
    with TemporaryDirectory() as tmp:
        cert, key = Path(tmp) / "cert.pem", Path(tmp) / "key.pem"
        subprocess.run(
            ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
             "-subj", "/CN=127.0.0.1", "-keyout", key, "-out", cert],
            check=True, stderr=subprocess.DEVNULL, timeout=15,
        )
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert, key)
        if body is None:
            cm = reader()
        else:
            class Handler(BaseHTTPRequestHandler):
                def do_GET(self):
                    requests.append((self.command, self.path, bool(self.headers.get("Cookie")), 0))
                    self.send_response(200)
                    self.send_header("Content-Type", "text/html; charset=utf-8")
                    for name, value in (headers or {}).items():
                        self.send_header(name, value)
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)

                def log_message(self, *args):
                    pass

            cm = ThreadingHTTPServer(("127.0.0.1", 0), Handler)

        with cm as server:
            if body is None:
                original_handler = server.RequestHandlerClass

                class AuditedHandler(original_handler):
                    def do_GET(self):
                        requests.append((self.command, self.path, bool(self.headers.get("Cookie")), 0))
                        super().do_GET()

                    def do_POST(self):
                        length = int(self.headers.get("Content-Length") or 0)
                        requests.append((self.command, self.path, bool(self.headers.get("Cookie")), length))
                        super().do_POST()

                server.RequestHandlerClass = AuditedHandler
                # Double-check the bundle matches disk before listening.
                assert (OUT / "index.html").is_file() and (OUT / "headers.txt").is_file()
            server.socket = tls.wrap_socket(server.socket, server_side=True)
            thread = Thread(target=server.serve_forever)
            thread.start()
            try:
                yield f"https://127.0.0.1:{server.server_port}/", requests
            finally:
                server.shutdown()
                thread.join()


class FirefoxSession:
    def __init__(self, port, session_id, version, pid, driver_pid):
        self.port = port
        self.prefix = f"/session/{session_id}"
        self.version = version
        self.pid = pid
        self.driver_pid = driver_pid

    def call(self, path, body=None, method="POST", timeout=135):
        client = HTTPConnection("127.0.0.1", self.port, timeout=timeout)
        try:
            client.request(
                method, self.prefix + path,
                json.dumps(body) if body is not None else None,
                {"Content-Type": "application/json"},
            )
            response = client.getresponse()
            if response.status != 200:
                # WebDriver errors can echo input. Report neither payload nor response.
                raise RuntimeError(f"geckodriver returned HTTP {response.status}")
            return json.load(response)["value"]
        finally:
            client.close()

    def goto(self, url):
        self.call("/url", {"url": url})

    def back(self):
        self.call("/back", {})

    def refresh(self):
        self.call("/refresh", {})

    def execute(self, script, *args):
        return self.call("/execute/sync", {"script": script, "args": list(args)})

    def execute_async(self, script, *args, timeout=135):
        return self.call("/execute/async", {"script": script, "args": list(args)}, timeout=timeout)

    def element(self, selector):
        result = self.call("/element", {"using": "css selector", "value": selector})
        return result["element-6066-11e4-a52e-4f735466cecf"]

    def upload(self, selector, path):
        self.call(f"/element/{self.element(selector)}/value", {"text": str(path)})

    def click(self, selector):
        self.call(f"/element/{self.element(selector)}/click", {})

    def wait_for(self, expr, timeout=30, poll=0.05):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.execute(f"return Boolean({expr});"):
                return
            time.sleep(poll)
        raise TimeoutError(f"Timed out waiting for condition: {expr}")


@contextmanager
def firefox_session(download_dir, geckodriver="geckodriver", binary=None):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]

    driver = subprocess.Popen(
        [geckodriver, "--host", "127.0.0.1", "--port", str(port)],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    session = None
    try:
        for _ in range(80):
            if driver.poll() is not None:
                raise RuntimeError("geckodriver did not start")
            try:
                client = HTTPConnection("127.0.0.1", port, timeout=5)
                try:
                    client.request("GET", "/status")
                    if client.getresponse().status == 200:
                        break
                finally:
                    client.close()
            except OSError:
                time.sleep(0.1)
        else:
            raise TimeoutError("geckodriver did not respond")

        caps = firefox_capabilities(download_dir, binary=binary)
        client = HTTPConnection("127.0.0.1", port, timeout=30)
        try:
            client.request(
                "POST", "/session",
                json.dumps({"capabilities": {"alwaysMatch": caps}}),
                {"Content-Type": "application/json"},
            )
            response = client.getresponse()
            if response.status != 200:
                raise RuntimeError(f"geckodriver session failed with HTTP {response.status}")
            value = json.load(response)["value"]
        finally:
            client.close()

        sid = value["sessionId"]
        version = value["capabilities"].get("browserVersion", "unknown")
        pid = int(value["capabilities"]["moz:processID"])
        session = FirefoxSession(port, sid, version, pid, driver.pid)
        session.call("/timeouts", {"script": 130000, "pageLoad": 30000, "implicit": 0})
        yield session
    finally:
        if session is not None:
            try:
                session.call("", method="DELETE", timeout=5)
            except OSError:
                pass
            except RuntimeError:
                pass
        if driver.poll() is None:
            driver.terminate()
            try:
                driver.wait(timeout=5)
            except subprocess.TimeoutExpired:
                driver.kill()
                driver.wait(timeout=5)


@contextmanager
def sample_firefox_rss(browser_pid):
    """Sample retail Firefox's process tree RSS in MiB using ps."""
    def resident():
        rows = subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss="])
        _, total_mib, count = verify.browser_rss(rows, browser_pid, set())
        return total_mib, count

    stop = Event()
    before = resident()

    def poll():
        samples = []
        while not stop.is_set():
            samples.append(resident())
            stop.wait(0.01)
        return samples

    with ThreadPoolExecutor(max_workers=1) as pool:
        future = pool.submit(poll)
        try:
            yield
        finally:
            stop.set()
        samples = future.result()
    assert samples, "no Firefox RSS samples"
    time.sleep(0.5)
    after = resident()
    print(
        "Process counts", sorted({row[1] for row in samples}), "samples", len(samples),
        "Browser tree RSS in MiB before, peak, after",
        round(before[0], 1), round(max(row[0] for row in samples), 1), round(after[0], 1),
        flush=True,
    )


def install_observer(session):
    session.execute((HERE / "observe_reader.js").read_text(encoding="utf-8"))


def inspect_state(session, *, expected_url, expected_downloads, reviewing=False, pending_url=False):
    state = session.execute_async("""
        const done = arguments[0];
        window.auditReader().then(done, () => done(null));
    """)
    assert state is not None, "auditReader failed"
    assert not any(state["storage"].values()), f"reader storage changed: {state['storage']}"
    assert session.execute("return location.href;") == expected_url
    assert not state["attempts"] and not state["violations"], state
    assert state["downloads"] == expected_downloads, (state["downloads"], expected_downloads)
    assert state["workers"] == int(reviewing), f"worker count {state['workers']} != {int(reviewing)}"
    assert state["urls"] == int(reviewing) + int(pending_url), (
        f"url count {state['urls']} != {int(reviewing) + int(pending_url)}"
    )
    assert state["heap"] <= 128 * 1024 * 1024
    return state


def assert_clean(session):
    ok = session.execute("""
        return document.getElementById('review').hidden
            && document.getElementById('download').disabled
            && document.getElementById('entry').hidden
            && !document.getElementById('key').value
            && !document.getElementById('file').value
            && ['name', 'size', 'signer'].every(id => !document.getElementById(id).textContent);
    """)
    assert ok, "reader UI is not clean"


def wait_for_download_complete(folder, expected_files, expected_size, timeout=30):
    """Wait until Firefox finishes writing (no .part left and exact size reached)."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        entries = list(folder.iterdir())
        if len(entries) >= expected_files and all(not p.name.endswith(".part") for p in entries):
            sizes = sorted(p.stat().st_size for p in entries)
            if expected_size in sizes:
                return
        time.sleep(0.05)
    raise TimeoutError("Timed out waiting for Firefox download completion")


def check_controls(geckodriver, binary):
    """Verify tampered assets, non-root URLs, and observer fault detection."""
    from test_reader import OUT

    headers = dict(line.split(": ", 1) for line in (OUT / "headers.txt").read_text().splitlines())
    original = (OUT / "index.html").read_bytes()
    with TemporaryDirectory() as dl, firefox_session(Path(dl), geckodriver, binary) as session:
        print("firefox", session.version, "controls", flush=True)
        mixed = original.replace(b"<script>", b"<script>/* different build */", 1)
        with serve_audited_https(body=mixed, headers=headers) as (url, _):
            session.goto(url)
            session.wait_for("document.getElementById('status').textContent.includes('reload the complete reader')")
            assert session.execute(
                "return document.getElementById('choose').disabled && document.getElementById('entry').hidden;"
            )

        for variant, suffix in (
            (original.replace(b"<style>", b"<style>/* stale */", 1), ""),
            (original.replace(b'data-reader="', b'data-reader="stale-', 1), ""),
            (original, "?test"),
            (original, "#test"),
        ):
            with serve_audited_https(body=variant, headers=headers) as (url, _):
                session.goto(url + suffix)
                session.wait_for("!document.getElementById('status').textContent.startsWith('Checking')")
                assert session.execute(
                    "return document.getElementById('choose').disabled && document.getElementById('entry').hidden;"
                ), "stale asset or parameterized URL accepted"

        with serve_audited_https() as (url, requests):
            session.goto(url)
            session.wait_for("!document.getElementById('choose').disabled")
            install_observer(session)
            assert requests == [("GET", "/", False, 0)]
            for fault, undo in (
                ("sessionStorage.setItem('test','1')", "sessionStorage.clear()"),
                ("window.leaked = URL.createObjectURL(new Blob())", "URL.revokeObjectURL(window.leaked)"),
                ("navigator.clipboard.readText().catch(() => {})", None),
            ):
                session.execute(fault)
                try:
                    inspect_state(session, expected_url=url, expected_downloads=0)
                except AssertionError:
                    if undo:
                        session.execute(undo)
                        inspect_state(session, expected_url=url, expected_downloads=0)
                else:
                    raise AssertionError("privacy control went undetected")
    print("Mixed script and privacy controls detected", flush=True)


def run_privacy(geckodriver, binary, pairs, disconnect, rss):
    import read_vectors

    empty, largest = pairs
    with TemporaryDirectory() as root_str:
        root = Path(root_str)
        dl = root / "downloads"
        dl.mkdir()
        oversized = root / "oversized.mguest"
        oversized.write_bytes(largest[0].read_bytes().ljust(read_vectors.MAX_WIRE + 1, b"\0"))

        with firefox_session(dl, geckodriver, binary) as session:
            print("firefox", session.version, "disconnected" if disconnect else "connected", flush=True)
            with serve_audited_https() as (url, requests):
                session.goto(url)
                session.wait_for("!document.getElementById('choose').disabled")
                startup_ms = round(session.execute("return performance.now();"))
                install_observer(session)
                assert requests == [("GET", "/", False, 0)]
                state = inspect_state(session, expected_url=url, expected_downloads=0)
                print("Startup ms", startup_ms, "inspected", *state["storage"], flush=True)

                if not disconnect:
                    # Cross-document navigation + Back + Reload with populated key.
                    session.upload("#file", empty[0])
                    session.wait_for("!document.getElementById('entry').hidden")
                    session.execute("""
                        const field = document.getElementById('key');
                        field.value = arguments[0];
                        field.dispatchEvent(new Event('input'));
                    """, empty[1])
                    session.click("#check")
                    session.wait_for("!document.getElementById('review').hidden", timeout=30)
                    inspect_state(session, expected_url=url, expected_downloads=0, reviewing=True)
                    session.goto("about:blank")
                    session.wait_for("location.href === 'about:blank'")
                    session.back()
                    deadline = time.monotonic() + 30
                    while time.monotonic() < deadline:
                        if session.execute(
                            "return location.href === arguments[0] && !document.getElementById('choose').disabled;",
                            url,
                        ):
                            break
                        time.sleep(0.05)
                    else:
                        raise TimeoutError("Timed out returning from about:blank")
                    assert_clean(session)
                    if not session.execute("return typeof window.auditReader === 'function';"):
                        install_observer(session)
                    inspect_state(session, expected_url=url, expected_downloads=0)

                    session.upload("#file", empty[0])
                    session.wait_for("!document.getElementById('entry').hidden")
                    session.execute("""
                        const field = document.getElementById('key');
                        field.value = arguments[0];
                        field.dispatchEvent(new Event('input'));
                    """, empty[1])
                    session.refresh()
                    session.wait_for("!document.getElementById('choose').disabled")
                    install_observer(session)
                    assert_clean(session)
                    assert all(r == ("GET", "/", False, 0) for r in requests)
                    before_exercise = len(requests)
                    _exercise_privacy(session, url, dl, oversized, empty, largest, rss)
                    assert len(requests) == before_exercise, "unexpected server request during connected exercise"

            if disconnect:
                # Server is now shut down; confirm zero requests and full offline operation.
                _exercise_privacy(session, url, dl, oversized, empty, largest, rss)
            print("Disconnected" if disconnect else "Connected", "passed, zero processing requests", flush=True)


def _enter_and_check(session, key):
    session.execute("""
        const field = document.getElementById('key');
        field.value = arguments[0];
        field.dispatchEvent(new Event('input'));
        document.getElementById('check').click();
    """, key)


def _exercise_privacy(session, url, dl, oversized, empty, largest, rss):
    # 1. Oversized (> 33 MiB) refused before key entry.
    session.upload("#file", oversized)
    session.wait_for("document.getElementById('status').textContent.includes('33 MiB')")
    assert_clean(session)
    inspect_state(session, expected_url=url, expected_downloads=0)

    # 2. Denied paste, wrong key, cancel during verification, back, clear.
    session.upload("#file", empty[0])
    session.wait_for("!document.getElementById('entry').hidden")
    session.execute("""
        const field = document.getElementById('key');
        field.dispatchEvent(new Event('paste', {cancelable: true}));
    """)
    session.wait_for("document.getElementById('status').textContent.includes('Check the guest key')")
    inspect_state(session, expected_url=url, expected_downloads=0)

    _enter_and_check(session, largest[1])
    session.wait_for("document.getElementById('status').textContent.includes('Check the guest key')")
    assert session.execute("return !document.getElementById('key').value;")
    inspect_state(session, expected_url=url, expected_downloads=0)

    session.execute("""
        const field = document.getElementById('key');
        field.value = arguments[0];
        field.dispatchEvent(new Event('input'));
        document.getElementById('check').click();
        document.getElementById('cancel').click();
    """, empty[1])
    session.wait_for("document.getElementById('progress').hidden")
    inspect_state(session, expected_url=url, expected_downloads=0)

    _enter_and_check(session, empty[1])
    session.wait_for("!document.getElementById('review').hidden")
    inspect_state(session, expected_url=url, expected_downloads=0, reviewing=True)
    session.click("#back")
    inspect_state(session, expected_url=url, expected_downloads=0)
    session.click("#clear")
    assert_clean(session)
    inspect_state(session, expected_url=url, expected_downloads=0)

    # 3. Same-document history traversal & simulated persisted page restore.
    session.execute("history.pushState(null, '');")
    session.upload("#file", empty[0])
    session.wait_for("!document.getElementById('entry').hidden")
    _enter_and_check(session, empty[1])
    session.wait_for("!document.getElementById('review').hidden")
    session.back()
    session.wait_for("document.getElementById('entry').hidden")
    session.execute("document.getElementById('download').click();")
    assert_clean(session)
    inspect_state(session, expected_url=url, expected_downloads=0)

    session.upload("#file", empty[0])
    session.wait_for("!document.getElementById('entry').hidden")
    _enter_and_check(session, empty[1])
    session.wait_for("!document.getElementById('review').hidden")
    session.execute("""
        const old = document.getElementById('download');
        dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
        dispatchEvent(new PageTransitionEvent('pageshow', {persisted: true}));
        old.click();
    """)
    session.wait_for("!document.getElementById('choose').disabled")
    assert_clean(session)
    inspect_state(session, expected_url=url, expected_downloads=0)

    # 4. Empty download + real 60-second URL cleanup timer.
    session.upload("#file", empty[0])
    session.wait_for("!document.getElementById('entry').hidden")
    _enter_and_check(session, empty[1])
    session.wait_for("!document.getElementById('review').hidden")
    session.click("#download")
    session.wait_for("document.getElementById('status').textContent.includes('Download requested')")
    wait_for_download_complete(dl, expected_files=1, expected_size=0)
    assert (dl / "sample.bin").read_bytes() == b""
    assert_clean(session)
    inspect_state(session, expected_url=url, expected_downloads=1, pending_url=True)
    session.wait_for("!window.liveReaderUrls()", timeout=75, poll=0.25)
    inspect_state(session, expected_url=url, expected_downloads=1)

    # 5. 32 MiB cancel during verification + retry + exact 32 MiB download + RSS.
    session.upload("#file", largest[0])
    session.wait_for("!document.getElementById('entry').hidden")
    cancel_ms = session.execute_async("""
        const [key, done] = arguments;
        const Original = window.Worker;
        let canceled = false;
        window.Worker = class extends Original {
            constructor(...args) {
                super(...args);
                this.addEventListener("message", ({data}) => {
                    if (data.status === "verifying") {
                        canceled = true;
                        const t0 = performance.now();
                        document.getElementById("cancel").click();
                        window.cancelDelta = performance.now() - t0;
                    }
                });
            }
        };
        const field = document.getElementById("key");
        field.value = key;
        field.dispatchEvent(new Event("input"));
        document.getElementById("check").click();
        window.Worker = Original;
        const wait = () => {
            if (document.getElementById("progress").hidden && canceled) {
                setTimeout(() => done(window.cancelDelta), 500);
            } else {
                setTimeout(wait, 10);
            }
        };
        wait();
    """, largest[1])
    inspect_state(session, expected_url=url, expected_downloads=1)
    session.click("#clear")
    assert_clean(session)
    print("32 MiB cancel click ms", round(cancel_ms, 1), flush=True)

    with sample_firefox_rss(session.pid) if rss else nullcontext():
        session.upload("#file", largest[0])
        session.wait_for("!document.getElementById('entry').hidden")
        t0 = time.monotonic()
        _enter_and_check(session, largest[1])
        session.wait_for("!document.getElementById('review').hidden", timeout=122)
        check_ms = round((time.monotonic() - t0) * 1000)
        inspect_state(session, expected_url=url, expected_downloads=1, reviewing=True)
        session.click("#download")
        session.wait_for("document.getElementById('status').textContent.includes('Download requested')")
        wait_for_download_complete(dl, expected_files=2, expected_size=LIMIT)
        assert_clean(session)
        state = inspect_state(session, expected_url=url, expected_downloads=2, pending_url=True)

    saved = [p for p in dl.iterdir() if p.stat().st_size == LIMIT]
    assert len(saved) == 1 and saved[0].read_bytes() == EXPECTED
    assert (dl / "sample.bin").read_bytes() == b""
    print("Maximum file check ms", check_ms, "Wasm bytes", state["heap"], flush=True)

    # 6. Teardown.
    session.execute("dispatchEvent(new PageTransitionEvent('pagehide'));")
    inspect_state(session, expected_url=url, expected_downloads=2)
    session.goto("about:blank")
    session.wait_for("location.href === 'about:blank'")
    time.sleep(0.25)


def watch_firefox_part(folder, size, stop, action):
    deadline = time.monotonic() + 15
    while not stop.is_set() and time.monotonic() < deadline:
        for path in folder.iterdir():
            if not path.name.endswith(".part"):
                continue
            try:
                length = path.stat().st_size
            except FileNotFoundError:
                continue
            if 0 < length < size:
                action(length)
                return
        time.sleep(0.0005)


def destination_trial(geckodriver, binary, mount, folder, case, pair, expected=EXPECTED):
    target = folder / "sample.bin"
    if case not in ("empty", "race"):
        target.write_bytes(MARKER)
        identity = target.stat().st_ino

    with firefox_session(folder, geckodriver, binary) as session:
        with serve_audited_https() as (url, requests):
            session.goto(url)
            session.wait_for("!document.getElementById('choose').disabled")
            assert requests == [("GET", "/", False, 0)]
            install_observer(session)

        # Loopback server is now stopped; external HTTP(S) is blocked by proxy.
        session.upload("#file", pair[0])
        session.wait_for("!document.getElementById('entry').hidden")
        _enter_and_check(session, pair[1])
        session.wait_for("!document.getElementById('review').hidden", timeout=122)
        inspect_state(session, expected_url=url, expected_downloads=0, reviewing=True)

        if case == "interrupt":
            check_process(subprocess.check_output(["ps", "-axo", "pid=,ppid="]), os.getpid(), session.pid)

        stop_watch = Event()
        events = []
        watch_error = []

        def on_part(partial_len):
            try:
                if case == "race":
                    with target.open("xb") as file:
                        file.write(MARKER)
                    events.append("created")
                else:
                    events.append("closing")
                    os.kill(session.pid, signal.SIGKILL)
                print(case, "observed .part bytes", partial_len, flush=True)
            except BaseException as exc:
                watch_error.append(exc)

        watcher = None
        if case in ("race", "interrupt"):
            watcher = Thread(
                target=watch_firefox_part,
                args=(folder, len(expected), stop_watch, on_part),
                daemon=True,
            )

        with low_space(mount) if case == "low" else nullcontext():
            try:
                if watcher is not None:
                    watcher.start()
                session.click("#download")
                if case != "interrupt":
                    session.wait_for("document.getElementById('status').textContent.includes('Download requested')")
            except (OSError, RuntimeError):
                if case != "interrupt" or "closing" not in events:
                    raise
            finally:
                if watcher is not None:
                    watcher.join(timeout=15)
                stop_watch.set()

            if watch_error:
                raise watch_error[0]

            if case == "race":
                assert "created" in events, "missed the Firefox .part write race"
                wait_for_download_complete(folder, expected_files=1, expected_size=len(expected))
                time.sleep(1)
            elif case == "interrupt":
                assert "closing" in events, "missed the Firefox .part write interruption"
                time.sleep(2)
            elif case == "low":
                # Give Firefox time to hit ENOSPC and settle on the small volume.
                time.sleep(3)
            else:
                expected_files = 1 if case == "empty" else 2
                expected_size = 0 if case == "empty" else len(expected)
                wait_for_download_complete(folder, expected_files=expected_files, expected_size=expected_size)
                time.sleep(1)

            if case != "interrupt":
                assert_clean(session)
                inspect_state(session, expected_url=url, expected_downloads=1, pending_url=True)

            marker, lengths = inspect_downloads(folder, expected)
            names = sorted(p.name for p in folder.iterdir())
            print(case, "firefox", session.version, "marker", marker, "bytes", lengths, "files", names, flush=True)

            if case not in ("empty", "race"):
                assert marker == "preserved" and target.stat().st_ino == identity
            if case == "empty":
                assert lengths == [0] and target.is_file()
            elif case == "occupied":
                assert lengths == [len(expected)]
                assert all(p.suffix == ".bin" for p in folder.iterdir())
            elif case == "race":
                assert lengths == [len(expected)]
                assert all(p.suffix == ".bin" for p in folder.iterdir())
            elif case == "low":
                assert len(expected) not in lengths


def run_download_probe(geckodriver, binary):
    """Exercise tests/guest/download.html offline readiness, invalidation, and downloads."""
    html = (HERE / "download.html").read_bytes()
    with TemporaryDirectory() as tmp, firefox_session(Path(tmp), geckodriver, binary) as session:
        dl = Path(tmp)
        print("firefox", session.version, "download probe", flush=True)
        with serve_audited_https(body=html) as (url, requests):
            session.goto(url)
            assert requests == [("GET", "/", False, 0)]
            for api in ("Worker", "Blob"):
                session.execute("const api = arguments[0]; window.saved = window[api]; window[api] = undefined;", api)
                session.click("#check")
                session.wait_for("document.querySelector('output').textContent.includes('Try a supported browser')")
                assert session.execute("return document.querySelector('#maximum').disabled;")
                session.execute("const api = arguments[0]; window[api] = window.saved;", api)
            session.click("#check")
            session.wait_for("document.querySelector('output').textContent === 'Ready for a synthetic file.'")
            assert session.execute("return !document.querySelector('#maximum').disabled && window.eval('handoffs') === 0;")

        # Loopback server is now stopped; external HTTP(S) is blocked by proxy.
        session.click("#empty")
        session.execute("""
            const previous = document.querySelector('#review button');
            window.stageDownload(32, 'declined');
            previous.click();
        """)
        assert session.execute("return window.eval('handoffs') === 0;")

        for reason in ("declined", "cancelled", "file-changed", "key-changed", "late-result"):
            session.execute("window.stageDownload(32, arguments[0]);", reason)
            session.click("#review button")
            assert session.execute("return window.eval('handoffs') === 0 && !document.querySelector('output').textContent;")

        session.execute("""
            window.stageDownload(32);
            window.originalURL = URL.createObjectURL;
            URL.createObjectURL = () => { throw new Error('test failure'); };
        """)
        session.click("#review button")
        session.execute("URL.createObjectURL = window.originalURL;")
        assert session.execute(
            "return document.querySelector('output').textContent.includes('Download request failed');"
        )
        session.click("#review button")
        time.sleep(0.5)
        assert session.execute("return window.eval('handoffs') === 0 && !document.querySelector('a');")
        assert not list(dl.iterdir())
        print("invalidated approvals and failed requests issued no downloads", flush=True)

        for number, (selector, size) in enumerate((("#empty", 0), ("#maximum", 4 * 1024 * 1024)), 1):
            session.click(selector)
            session.click("#review button")
            session.click("#review button")
            session.wait_for("!document.querySelector('a')", timeout=5)
            wait_for_download_complete(dl, expected_files=number, expected_size=size)
            assert session.execute("return window.eval('handoffs') === arguments[0];", number)
            assert session.execute(
                "return document.querySelector('output').textContent.includes('Download requested');"
            )
            matches = [p for p in dl.iterdir() if p.stat().st_size == size]
            assert len(matches) == 1 and matches[0].read_bytes() == EXPECTED[:size]
            print("offline download matched", size, flush=True)


if __name__ == "__main__":
    if not __debug__ or os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Enable assertions and disable browser diagnostics")
    from test_privacy import fixtures
    from test_reader import OUT, check_delivery

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=("all", "privacy", "destinations", "download"), default="all")
    parser.add_argument("--tmpfs", type=Path, help="empty 8 MiB tmpfs on a disposable Linux runner")
    parser.add_argument("--download-volume", type=Path,
                        help="optional separate empty mount (e.g. 48 MiB tmpfs) for 32 MiB cases")
    parser.add_argument("--size", choices=("4m", "32m"), default="32m",
                        help="non-empty payload size for destination checks (default: 32m)")
    parser.add_argument("--geckodriver", default=os.environ.get("GECKODRIVER", "geckodriver"))
    parser.add_argument("--firefox", default=os.environ.get("MOOSEOFT_TEST_FIREFOX"))
    parser.add_argument("--rss", action="store_true", help="sample Firefox process-tree RSS during 32 MiB")
    args = parser.parse_args()
    if not shutil.which(args.geckodriver):
        raise SystemExit(f"Missing geckodriver binary: {args.geckodriver}")

    print((OUT / "SHA256SUMS").read_text(), end="")
    if args.mode in ("all", "download"):
        run_download_probe(args.geckodriver, args.firefox)
    if args.mode in ("all", "privacy"):
        check_controls(args.geckodriver, args.firefox)
        with TemporaryDirectory() as temp:
            directory = Path(temp)
            check_delivery(directory)
            pairs = fixtures(directory)
            for offline in (False, True):
                run_privacy(args.geckodriver, args.firefox, pairs, offline, args.rss)
    if args.mode in ("all", "destinations"):
        size = (4 if args.size == "4m" else 32) * 1024 * 1024
        expected = EXPECTED[:size]
        with TemporaryDirectory() as root, volume(args.tmpfs) as mount, \
                download_volume(mount, size, args.download_volume) as downloads:
            empty, sample = fixtures(Path(root), ("guest-only", f"size-{size}"))
            for case in ("empty", "occupied", "race", "low", "interrupt"):
                parent = mount if case == "low" else downloads
                with TemporaryDirectory(dir=parent) as folder:
                    destination_trial(
                        args.geckodriver, args.firefox, mount, Path(folder),
                        case, empty if case == "empty" else sample, expected,
                    )
