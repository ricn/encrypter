"""Run the v1 verifier in a new worker per file, with zero plaintext output."""

import json
import shutil
import subprocess
import sys
import threading
from functools import partial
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


def automate(root):
    from browser import browser

    assets = {
        "/worker.js": ("text/javascript", (root / "worker.js").read_bytes()),
        "/guest_probe.wasm": ("application/wasm", (root / "guest_probe.wasm").read_bytes()),
    }
    with browser(assets) as page:
        page.add_script_tag(path=root / "measure.js")
        if "--rss" in sys.argv:
            return sample_memory(page, root)
        for name, expected in CASES:
            check(page, root, name, expected)


def serve(root):
    # For simulators. Only generated files and public fixtures are served.
    page = (HERE / "simulator.html").read_text().replace("CASES", json.dumps(CASES))
    (root / "index.html").write_text(page)
    handler = partial(SimpleHTTPRequestHandler, directory=root)
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        print(f"http://127.0.0.1:{server.server_port}/", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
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
        if sys.argv[1] == "serve":
            serve(root)
        else:
            automate(root)
