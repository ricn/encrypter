"""Opt-in, offline QR decode experiment on synthetic frames. No camera or real keys."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import sys
import tarfile

import segno
from browser import browser

# npm pack zxing-wasm@3.1.9 --ignore-scripts
SHA256 = "4f273385f024311f47ea4a183a13fc1fef21fac6fdca975c783353e6514fcb3c"
HERE = Path(__file__).resolve().parent


def probe(archive):
    with archive.open("rb") as source:
        package = source.read(2 * 1024 * 1024)
    if sha256(package).hexdigest() != SHA256:
        sys.exit("Unexpected ZXing package")
    with tarfile.open(fileobj=BytesIO(package)) as tar:
        # Firefox 146 skips Playwright's local route for worker importScripts().
        reader = tar.extractfile("package/dist/iife/reader/index.js").read()
        assets = {
            "/reader.wasm": ("application/wasm", tar.extractfile("package/dist/reader/zxing_reader.wasm").read()),
            "/scan.js": ("text/javascript", reader + b"\n" + (HERE / "qr_probe.js").read_bytes()),
        }

    # Public dummy payloads, deliberately no usable credential.
    def symbol(byte):
        qr = segno.make(b"MG1-" + b"-".join([byte * 4] * 14), mode="byte",
                        error="M", version=5, boost_error=False)
        assert qr.designator == "5-M" and qr.symbol_size() == (45, 45)
        return [list(row) for row in qr.matrix_iter()]

    with browser(assets) as page:
        page.evaluate("""() => {
            window.scan = new Worker("/scan.js");
            window.next = data => new Promise((ok, fail) => {
                const timer = setTimeout(() => { scan.terminate(); fail(Error("timeout")); }, 10000);
                scan.onmessage = ({ data }) => { clearTimeout(timer); ok(data); };
                scan.onerror = () => fail(Error("worker failed"));
                if (data) scan.postMessage(data);
            });
            return next();
        }""")
        page.context.set_offline(True)
        symbols = [symbol(b"A"), symbol(b"B")]
        for width, height, count in [(640, 480, 1), (1280, 720, 1), (720, 1280, 1),
                                     (1280, 720, 2), (1280, 720, 0), (1280, 720, -1)]:
            run = {"width": width, "height": height, "count": count, "symbols": symbols}
            stats = [page.evaluate("run => next(run)", run) for _ in range(10)]
            assert all(s["found"] == max(0, count) and s["exact"] for s in stats)
            print(width, height, count, "max ms", round(max(s["ms"] for s in stats), 2),
                  "max heap bytes", max(s["heap"] for s in stats))
        page.evaluate("scan.terminate()")


if __name__ == "__main__":
    probe(Path(sys.argv[2]))
