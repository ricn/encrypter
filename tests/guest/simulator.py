"""Measure the assembled guest reader in a disposable, booted iOS simulator."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from http.client import HTTPConnection
import json
from pathlib import Path
import socket
import subprocess
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

HERE = Path(__file__).resolve().parent
SIZES = {"guest-only": 0, "size-65536": 65536, "required-company": 65537, "size-33554432": 33554432}


def safari_rss(rows, safari_pid):
    """Sum simulator Safari and WebKit siblings. Shared pages can be counted twice."""
    processes = {}
    for row in rows.splitlines():
        pid, parent, rss, path = row.split(None, 3)
        processes[int(pid)] = (parent, int(rss), path.rsplit(b"/", 1)[-1])
    if safari_pid not in processes or processes[safari_pid][2] != b"MobileSafari":
        raise ValueError("Simulator Safari exited")
    launchd, total, _ = processes[safari_pid]
    content = 0
    for parent, rss, name in processes.values():
        if parent == launchd:
            if name == b"com.apple.WebKit.WebContent":
                content += rss
            elif name in (b"com.apple.WebKit.Networking", b"com.apple.WebKit.GPU"):
                total += rss
    if not content:
        raise ValueError("Missing simulator WebContent")
    return content / 1024, (content + total) / 1024


@contextmanager
def sample(safari_pid):
    def resident():
        rows = subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss=,comm="])
        return safari_rss(rows, safari_pid)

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
    assert samples, "No RSS samples"
    time.sleep(0.5)
    after = resident()
    print(len(samples), "samples, before/peak/after MiB", *(
        f"{label} {before[i]:.1f}/{max(row[i] for row in samples):.1f}/{after[i]:.1f}"
        for i, label in enumerate(("WebContent", "combined"))), flush=True)


@contextmanager
def safari(udid):
    # Require an exact, booted simulator. Never fall back to a paired phone.
    devices = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "devices", "booted", "-j"]))
    if not any(d["udid"] == udid for runtime, entries in devices["devices"].items()
               if ".iOS-" in runtime for d in entries):
        raise ValueError("Supply the UDID of a booted disposable iOS simulator")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    prefix = ""

    def call(path, body=None, method="POST"):
        client = HTTPConnection("127.0.0.1", port, timeout=60)
        try:
            client.request(method, prefix + path, json.dumps(body) if body is not None else None,
                           {"Content-Type": "application/json"})
            response = client.getresponse()
            # WebDriver errors can echo input. Report neither payload nor response.
            if response.status != 200:
                raise RuntimeError(f"Safari WebDriver returned HTTP {response.status}")
            return json.load(response)["value"]
        finally:
            client.close()

    with subprocess.Popen(["/usr/bin/safaridriver", "-p", str(port)],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as driver:
        try:
            for _ in range(50):
                if driver.poll() is not None:
                    raise RuntimeError("Safari WebDriver did not start")
                try:
                    call("/status", method="GET")
                    break
                except ConnectionRefusedError:
                    time.sleep(0.1)
            else:
                raise TimeoutError("Safari WebDriver did not respond")
            caps = {"browserName": "Safari", "platformName": "iOS",
                    "safari:useSimulator": True, "safari:deviceUDID": udid}
            session = call("/session", {"capabilities": {"alwaysMatch": caps}})
            prefix = "/session/" + session["sessionId"]
            try:
                print("Simulator Safari", session["capabilities"]["browserVersion"], flush=True)
                yield call
            finally:
                call("", method="DELETE")
        finally:
            driver.terminate()


def run(call, udid, pairs):
    from test_reader import reader

    def execute(script, *args):
        return call("/execute/async", {"script": script, "args": list(args)})

    with reader() as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            call("/url", {"url": f"http://127.0.0.1:{server.server_port}/"})
            ready = execute("""
                const done = arguments[0];
                function check() {
                    if (document.getElementById("choose")?.disabled === false) done(performance.now());
                    else setTimeout(check, 5);
                }
                check();
            """)
            print("Ready by", ready, "ms", flush=True)
        finally:
            server.shutdown()
            thread.join()

    services = subprocess.check_output(["xcrun", "simctl", "spawn", udid, "launchctl", "list"])
    pid, = [int(line.split()[0]) for line in services.splitlines()
            if b"UIKitApplication:com.apple.mobilesafari[" in line]
    call("/execute/sync", {"script": (HERE / "observe_reader.js").read_text(), "args": []})
    field = call("/element", {"using": "css selector", "value": "#file"})
    upload = "/element/" + field["element-6066-11e4-a52e-4f735466cecf"] + "/value"
    script = (HERE / "simulator.js").read_text()

    def trial(name, action):
        path, key = pairs[name]
        if action == "wrong":
            key = pairs["guest-only"][1]
        call(upload, {"text": str(path)})
        result = execute(script, action, path.name, key, SIZES[name])
        assert result["ok"], "Simulator check failed at " + result["step"]
        return result

    for name, action in (("guest-only", "review"), ("size-65536", "review"),
                         ("required-company", "review"), ("size-33554432", "wrong"),
                         ("size-33554432", "cancel"), ("size-33554432", "review")):
        print(name, action, flush=True)
        with sample(pid):
            result = trial(name, action)
            print("Elapsed ms", result["ms"], "peak reported heap bytes so far", result["heap"], flush=True)

    # Keep a live review across a real navigation. A reload cannot satisfy this check.
    trial("size-33554432", "leave")
    call("/url", {"url": "about:blank"})
    assert call("/execute/sync", {"script": "return location.href === 'about:blank'", "args": []})
    call("/back", {})
    restored = execute(script, "back", None, None, None)
    assert restored["ok"], "Simulator check failed at " + restored["step"]
    print("Restored from history with no active review or download")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable assertions")
    from test_privacy import fixtures
    from test_reader import OUT

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("udid", help="booted disposable iOS simulator UDID")
    args = parser.parse_args()
    print((OUT / "SHA256SUMS").read_text(), end="")
    with TemporaryDirectory() as tmp, safari(args.udid) as call:
        run(call, args.udid, dict(zip(SIZES, fixtures(Path(tmp), SIZES))))
