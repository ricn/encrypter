"""Run the v1 verifier in a new worker per file, with zero plaintext output."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from ipaddress import IPv4Address, IPv4Network
import json
import re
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
HANDOFF = [
    ("digest", "rejected"),
    (str(4 << 20), "verified"),
    (str(4 << 20), "cancelled"),
    (str(4 << 20), "verified"),
]
RSS_CASES = [(str(n), "verified") for n in (0, 1 << 20, 4 << 20, LIMIT)]
RSS_CASES.extend([(str(LIMIT), "cancelled"), (str(LIMIT), "verified")])


def check(page, root, name, expected):
    page.locator("input").set_input_files(root / name)
    result = page.evaluate(
        'cancel => measure(document.querySelector("input").files[0], cancel)',
        expected == "cancelled",
    )
    page.locator("input").set_input_files([])
    print(name, result)
    assert result["status"] == expected


def check_handoff(page, root, name, expected):
    """Measure an independent 4 MiB marker. Never export fixture contents."""
    picker = page.locator("input")
    picker.set_input_files(root / name)
    page.evaluate("""cancel => new Promise((ready, reject) => {
        const input = document.querySelector("input").files[0];
        window.pending = measure(input, cancel, {
            marker: true,
            beforeInput: () => new Promise(resolve => {
                window.sendInput = resolve;
                ready();
            }),
        });
        window.pending.catch(reject);
    })""", expected == "cancelled")
    # Playwright WebKit emulates offline by blocking even File.arrayBuffer().
    # Deny HTTP(S) from readiness on, and enable its offline mode at download.
    network = re.compile(r"^https?://")
    attempted = False

    def observe(request):
        nonlocal attempted
        if network.match(request.url):
            attempted = True

    def deny_request(route):
        route.abort()

    context = page.context
    # Offline requests can fail before Playwright dispatches a route handler.
    context.on("request", observe)
    context.route(network, deny_request)
    try:
        if context.browser.browser_type.name != "webkit":
            context.set_offline(True)
            assert not page.evaluate("navigator.onLine")
        finish_handoff(page, picker, name, expected)
    finally:
        context.unroute(network, deny_request)
        context.remove_listener("request", observe)
    assert not attempted, "unexpected network request during verification or download"


def finish_handoff(page, picker, name, expected):
    result = page.evaluate("""async () => {
        window.sendInput();
        const result = await window.pending;
        delete window.pending;
        delete window.sendInput;
        if (result.sample !== undefined) {
            const blob = new Blob([result.sample], {type: "application/octet-stream"});
            delete result.sample;
            const link = document.createElement("a");
            link.href = URL.createObjectURL(blob);
            link.download = "marker.bin";
            link.textContent = "Download marker";
            link.onclick = () => setTimeout(() => {
                URL.revokeObjectURL(link.href);
                link.remove();
            }, 1000);
            document.body.append(link);
        }
        return result;
    }""")
    page.context.set_offline(True)
    picker.set_input_files([])
    print(name, result)
    assert result["status"] == expected
    link = page.locator("a[download]")
    assert link.count() == int(expected == "verified"), "unexpected marker availability"
    if expected != "verified":
        return
    with page.expect_download(timeout=10000) as event:
        link.click()
    link.wait_for(state="detached", timeout=5000)
    assert event.value.suggested_filename == "marker.bin"
    assert event.value.path().read_bytes() == bytes(range(256)) * 16384
    print("Offline 4 MiB marker matched after URL cleanup")


def browser_rss(rows, browser_pid, renderers):
    """Include new helpers in the browser total even if they start mid-download."""
    sizes = {}
    children = {}
    for row in rows.splitlines():
        pid, parent, rss = map(int, row.split())
        sizes[pid] = rss
        children.setdefault(parent, []).append(pid)
    if browser_pid not in sizes:
        raise ValueError("browser exited during sampling")
    group = {browser_pid}
    pending = [browser_pid]
    while pending:
        for child in children.get(pending.pop(), ()):
            if child not in group:
                pending.append(child)
                group.add(child)
    if any(pid in sizes and pid not in group for pid in renderers):
        raise ValueError("renderer outside the test browser")
    renderer_mib = None
    if renderers and renderers <= group:
        renderer_mib = sum(sizes[p] for p in renderers) / 1024
    return renderer_mib, sum(sizes[p] for p in group) / 1024, len(group)


@contextmanager
def sample_memory(page, session):
    """Sample a stable renderer set and the disposable browser's process tree."""
    def processes(kind):
        info = session.send("SystemInfo.getProcessInfo")["processInfo"]
        return {p["id"] for p in info if p["type"] == kind}

    browser_pid, = processes("browser")
    renderers = processes("renderer")

    def resident_mib():
        output = subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss="])
        return browser_rss(output, browser_pid, renderers)

    samples = [resident_mib()]
    stop = threading.Event()

    def sample():
        while not stop.wait(0.01):
            samples.append(resident_mib())

    with ThreadPoolExecutor(max_workers=1) as pool:
        future = pool.submit(sample)
        try:
            yield
        finally:
            stop.set()
            future.result()
    page.wait_for_timeout(500)
    assert len(samples) > 1, "no in-operation memory samples"
    after = resident_mib()
    stable = (renderers == processes("renderer") and after[0] is not None
              and all(row[0] is not None for row in samples))
    before, during = samples[0], samples[1:]
    print("Process counts", sorted({row[2] for row in during}), "samples", len(during))
    for i, label in enumerate(("Renderer", "Browser tree")):
        if i == 0 and not stable:
            print("Renderer comparison unavailable because the renderer set changed")
            continue
        print(label, "RSS in MiB before, peak, after",
              before[i], max(row[i] for row in during), after[i])


def automate(root, rss, handoff):
    from browser import browser

    assets = {
        "/worker.js": ("text/javascript", (root / "worker.js").read_bytes()),
        "/guest_probe.wasm": ("application/wasm", (root / "guest_probe.wasm").read_bytes()),
    }
    with browser(assets) as page:
        page.add_script_tag(path=root / "measure.js")
        session = page.context.browser.new_browser_cdp_session() if rss else None
        downloads = []
        page.on("download", lambda event: downloads.append(event))
        cases = RSS_CASES if rss else CASES
        run = check
        if handoff:
            cases, run = HANDOFF, check_handoff
        for name, expected in cases:
            if handoff:
                page.context.set_offline(False)
            before = len(downloads)
            with sample_memory(page, session) if rss else nullcontext():
                run(page, root, name, expected)
            assert len(downloads) == before + int(handoff and expected == "verified")


def device_server(root, bind):
    """Serve a fixed list of synthetic assets under a per-run path, without uploads."""
    address = IPv4Address(bind)
    if not address.is_loopback and not any(address in IPv4Network(net) for net in
                                           ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")):
        raise ValueError("use loopback or a specific private IPv4 interface")
    prefix = f"/{secrets.token_urlsafe(16)}/"
    assets = {"measure.js", "worker.js", "guest_probe.wasm", "samples.html", "offline.html", "index.html",
              *(name for name, _ in CASES)}
    page = (HERE / "simulator.html").read_text(encoding="utf-8").replace("CASES", json.dumps(CASES))
    (root / "index.html").write_text(page, encoding="utf-8")
    for name in ("samples.html", "offline.html"):
        shutil.copyfile(HERE / name, root / name)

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


def prepare_fixtures(root):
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


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable Python assertions for browser verification checks")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", help="Playwright browser name or serve")
    parser.add_argument("--bind", default="127.0.0.1", help="private test interface for serve")
    parser.add_argument("--handoff", action="store_true", help="transfer a synthetic download marker")
    parser.add_argument("--rss", action="store_true", help="sample Chromium renderer and process group memory")
    args = parser.parse_args()
    if args.target == "serve" and (args.rss or args.handoff):
        parser.error("--rss and --handoff require a desktop browser")
    if args.rss and args.target not in ("chrome", "msedge", "chromium"):
        parser.error("--rss requires a Chromium browser")
    with TemporaryDirectory() as tmp:
        root = Path(tmp) / "fixtures"
        prepare_fixtures(root)
        if args.target == "serve":
            serve(root, args.bind)
        else:
            automate(root, args.rss, args.handoff)
