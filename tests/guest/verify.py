"""Run the v1 verifier in a new worker per file, with zero plaintext output."""

import argparse
from ipaddress import IPv4Address, IPv4Network
import json
import secrets
import shutil
import subprocess
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
WASM = Path("target/wasm32-unknown-emscripten/release/examples")
LIMIT = 16 * 1024 * 1024
CASES = [
    ("signed-v1.moose", "verified"),
    ("collection-v1.moose", "rejected"),
    ("truncated", "rejected"),
    ("digest", "rejected"),
    ("signature", "rejected"),
    ("membership", "rejected"),
    (str(LIMIT + 1), "rejected"),
    ("oversized", "oversized"),
    *((str(size), "verified") for size in (0, 4096, 65537, 1 << 20, 4 << 20, LIMIT)),
    (str(LIMIT), "cancelled"),
    ("signed-v1.moose", "verified"),
]


def check(page, root, name, expected):
    page.locator("input").set_input_files(root / name)
    result = page.evaluate(
        'cancel => measure(document.querySelector("input").files[0], cancel)',
        expected == "cancelled",
    )
    page.locator("input").set_input_files([])
    print(name, result)
    assert result["status"] == expected


def sample_memory(page, root):
    # Separate run so process sampling does not affect the timing results.
    session = page.context.browser.new_browser_cdp_session()

    def renderers():
        processes = session.send("SystemInfo.getProcessInfo")["processInfo"]
        return sorted(str(p["id"]) for p in processes if p["type"] == "renderer")

    pids = renderers()

    def resident_mib():
        output = subprocess.check_output(["ps", "-o", "rss=", "-p", ",".join(pids)])
        return sum(map(int, output.split())) / 1024

    for size, cancel in [(0, False), (1 << 20, False), (4 << 20, False),
                         (LIMIT, False), (LIMIT, True), (LIMIT, False)]:
        samples = [resident_mib()]
        stop = threading.Event()

        def sample():
            while not stop.wait(0.01):
                samples.append(resident_mib())

        sampler = threading.Thread(target=sample)
        sampler.start()
        try:
            check(page, root, str(size), "cancelled" if cancel else "verified")
        finally:
            stop.set()
            sampler.join()
        page.wait_for_timeout(500)
        assert pids == renderers() and len(samples) > 1
        print("Renderer RSS in MiB before, peak, after", samples[0], max(samples), resident_mib())


def automate(root, rss):
    from browser import browser

    assets = {
        "/worker.js": ("text/javascript", (root / "worker.js").read_bytes()),
        "/guest_probe.wasm": ("application/wasm", (root / "guest_probe.wasm").read_bytes()),
    }
    with browser(assets) as page:
        page.add_script_tag(path=root / "measure.js")
        if rss:
            return sample_memory(page, root)
        for name, expected in CASES:
            check(page, root, name, expected)


def device_server(root, bind):
    """Serve a fixed list of synthetic assets under a per-run path, without uploads."""
    address = IPv4Address(bind)
    if not address.is_loopback and not any(address in IPv4Network(net) for net in
                                           ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")):
        raise ValueError("use loopback or a specific private IPv4 interface")
    prefix = f"/{secrets.token_urlsafe(16)}/"
    assets = {"measure.js", "worker.js", "guest_probe.wasm", "samples.html", "index.html",
              *(name for name, _ in CASES)}
    page = (HERE / "simulator.html").read_text(encoding="utf-8").replace("CASES", json.dumps(CASES))
    (root / "index.html").write_text(page, encoding="utf-8")
    shutil.copyfile(HERE / "samples.html", root / "samples.html")

    class FixtureHandler(SimpleHTTPRequestHandler):
        timeout = 15

        def handle(self):
            try:
                super().handle()
            except (BrokenPipeError, ConnectionResetError):
                pass  # The device navigated away or went offline mid-transfer.

        def __init__(self, *args):
            super().__init__(*args, directory=root)

        def log_message(self, *args):
            pass  # Keep client addresses and the temporary path out of logs.

        def send_head(self):
            if self.path == prefix:
                self.path = "/index.html"
            elif self.path.startswith(prefix) and self.path[len(prefix):] in assets:
                self.path = "/" + self.path[len(prefix):]
            else:
                self.send_error(404)
                return None
            return super().send_head()

        def end_headers(self):
            self.send_header("Cache-Control", "no-store")
            self.send_header("Referrer-Policy", "no-referrer")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("X-Frame-Options", "DENY")
            super().end_headers()

    server = ThreadingHTTPServer((str(address), 0), FixtureHandler)
    server.prefix = prefix
    return server


def serve(root, bind):
    with device_server(root, bind) as server:
        print(f"http://{bind}:{server.server_port}{server.prefix}", flush=True)
        timer = threading.Timer(3600, server.shutdown)
        timer.start()
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            timer.cancel()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", help="Playwright browser name or serve")
    parser.add_argument("--bind", default="127.0.0.1", help="private test interface for serve")
    parser.add_argument("--rss", action="store_true", help="sample Chrome renderer memory")
    args = parser.parse_args()
    with TemporaryDirectory() as tmp:
        root = Path(tmp) / "fixtures"
        subprocess.run(["target/release/examples/guest_probe", root], check=True)
        with (root / "oversized").open("xb") as file:
            file.truncate(17 * 1024 * 1024 + 1)
        for name in ("signed-v1.moose", "collection-v1.moose"):
            shutil.copyfile(Path("testdata/packages") / name, root / name)
        # Put Module configuration before Emscripten in a single worker script.
        # This also avoids importScripts() bypassing the local route in Firefox 146.
        worker = (HERE / "worker.js").read_bytes() + b"\n" + (WASM / "guest_probe.js").read_bytes()
        (root / "worker.js").write_bytes(worker)
        for path in (HERE / "measure.js", WASM / "guest_probe.wasm"):
            shutil.copyfile(path, root / path.name)
        if args.target == "serve":
            serve(root, args.bind)
        else:
            automate(root, args.rss)
