"""Build only the synthetic download test. No network or guest reader required."""

import argparse
import base64
import hashlib
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
MARK = HERE.parents[1] / "apps/desktop/assets/moose-mark.svg"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def csp_hash(text):
    return "'sha256-" + base64.b64encode(hashlib.sha256(text.encode()).digest()).decode() + "'"


def source(path):
    # Normalize checkout line endings before computing any content hashes.
    return path.read_text(encoding="utf-8")


def build(output, check=False):
    if not check and output.exists():
        sys.exit(f"{output} already exists. Use a fresh directory.")
    if subprocess.check_output(["wat2wasm", "--version"], text=True).strip() != "1.0.39":
        sys.exit("Use wat2wasm 1.0.39")
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "sample.wasm"
        subprocess.run(["wat2wasm", HERE / "sample.wat", "-o", path], check=True)
        wasm = path.read_bytes()
    if digest(wasm) != "c646535b9ec463260a4a24d85561c0638bbff82310b3a8bea58a9a396531ea6a":
        sys.exit("Unexpected sample module")
    worker = source(HERE / "worker.js").encode()
    wasm_name = f"sample-{digest(wasm)}.wasm"
    worker_name = f"worker-{digest(worker)}.js"
    script = source(HERE / "app.js").replace("@WASM@", wasm_name).replace("@WORKER@", worker_name)
    style = source(HERE / "style.css")
    page = source(HERE / "index.html")
    page = page.replace("@MARK@", source(MARK)).replace("@SCRIPT@", script).replace("@STYLE@", style)
    headers = f"""/*
  Content-Security-Policy: default-src 'none'; script-src {csp_hash(script)} 'wasm-unsafe-eval'; style-src {csp_hash(style)}; worker-src blob:; connect-src 'self'; img-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'
  Referrer-Policy: no-referrer
  Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=()
  Cross-Origin-Resource-Policy: same-origin
  X-Frame-Options: DENY
  X-Content-Type-Options: nosniff
  X-Robots-Tag: noindex, nofollow
  Cache-Control: no-store, no-transform
"""
    site = output / "site"
    assets = {"index.html": page.encode(), "_headers": headers.encode(),
              worker_name: worker, wasm_name: wasm}
    inventory = "".join(f"{digest(assets[name])}  {name}\n" for name in sorted(assets)).encode()
    manifest = output / "SHA256SUMS"
    if check:
        if (output.is_symlink() or site.is_symlink() or not site.is_dir()
                or {f.name for f in site.iterdir()} != assets.keys()
                or any(f.is_symlink() or not f.is_file() or f.read_bytes() != assets[f.name]
                       for f in site.iterdir())
                or manifest.is_symlink() or not manifest.is_file()
                or manifest.read_bytes() != inventory):
            sys.exit(f"Unexpected contents in {output}. Build again in a fresh directory.")
        return
    site.mkdir(parents=True)
    for name, data in assets.items():
        (site / name).write_bytes(data)
    manifest.write_bytes(inventory)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", nargs="?", type=Path, default=HERE.parents[1] / "target/open-synthetic")
    parser.add_argument("--check", action="store_true", help="Compare the staged files to a fresh build")
    args = parser.parse_args()
    build(args.output, args.check)
