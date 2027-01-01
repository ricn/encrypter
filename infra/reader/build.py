"""Build or verify the self-contained reader and optional offline staging directory."""
import argparse
from base64 import b64encode
from hashlib import sha256
from pathlib import Path
import subprocess
from decoder import compile_decoder
from deployment import inventory, read_exact, stage

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = ROOT / "target/guest-reader"
EXAMPLES = ROOT / "target/wasm32-unknown-emscripten/release/examples"


def csp_hash(text):
    return "'sha256-" + b64encode(sha256(text.encode()).digest()).decode() + "'"


def compile_worker():
    version = subprocess.check_output(["emcc", "-dumpversion"], text=True).strip()
    if version != "7.0.5":
        raise SystemExit("Use Emscripten 7.0.5")
    settings = ["STACK_SIZE=2097152", "INITIAL_MEMORY=8388608", "ALLOW_MEMORY_GROWTH=1",
                "MAXIMUM_MEMORY=134217728", "EXPORTED_FUNCTIONS=_main,_mooseoft_approve_sample",
                "EXPORTED_RUNTIME_METHODS=FS,callMain,HEAPU8", "ENVIRONMENT=worker"]
    subprocess.run(["cargo", "rustc", "--release", "--locked", "-p", "mooseoft-app",
                    "--features", "guest-candidate", "--example", "guest_candidate",
                    "--target", "wasm32-unknown-emscripten", "--target-dir", ROOT / "target",
                    "--", *["-Clink-arg=-s" + setting for setting in settings]], check=True, cwd=ROOT)


def assemble(decoder):
    wasm = (EXAMPLES / "guest_candidate.wasm").read_bytes()
    worker = 'const embeddedWasm = "' + b64encode(wasm).decode() + '";\n'
    worker += (HERE / "worker.js").read_text(encoding="utf-8") + "\n"
    worker += (EXAMPLES / "guest_candidate.js").read_text(encoding="utf-8")
    decoder += (HERE / "scan-worker.js").read_text(encoding="utf-8")
    camera = (HERE / "camera.js").read_text(encoding="utf-8").replace("@DECODER@", b64encode(decoder.encode()).decode())
    script = camera + (HERE / "reader.js").read_text(encoding="utf-8").replace("@WORKER@", b64encode(worker.encode()).decode())
    style = (HERE / "style.css").read_text(encoding="utf-8")
    mark = (ROOT / "apps/desktop/assets/moose-mark.svg").read_text(encoding="utf-8")
    template = (HERE / "index.html").read_text(encoding="utf-8").replace("@MARK@", mark)
    # Bind the markup, CSS and both embedded workers to the same revision.
    # The independent build inventory covers the final policy and response.
    revision = "guest-v1-" + sha256("\0".join((template, script, style)).encode()).hexdigest()
    script = script.replace("@REVISION@", revision)
    style = style.replace("@REVISION@", revision)
    policy = (f"default-src 'none'; script-src {csp_hash(script)} 'wasm-unsafe-eval'; "
              f"style-src {csp_hash(style)}; worker-src blob:; connect-src 'none'; img-src data:; "
              "base-uri 'none'; form-action 'none'")
    html = template.replace("@REVISION@", revision).replace("@POLICY@", policy)
    html = html.replace("@STYLE@", style).replace("@SCRIPT@", script)
    return assets(html, policy, revision, camera=True)


def assets(html, policy, revision, *, camera):
    headers = {
        "Content-Security-Policy": policy + "; frame-ancestors 'none'",
        "Permissions-Policy": ("camera=(self)" if camera else "camera=()") +
                              ", microphone=(), geolocation=(), payment=(), usb=(), display-capture=()",
        "X-Mooseoft-Reader": revision,
        "Referrer-Policy": "no-referrer", "Cross-Origin-Resource-Policy": "same-origin",
        "Cache-Control": "no-store, no-transform", "X-Content-Type-Options": "nosniff",
        "X-Frame-Options": "DENY", "X-Robots-Tag": "noindex, nofollow",
    }
    assets = {"index.html": html.encode(),
              "headers.txt": "".join(f"{key}: {value}\n" for key, value in headers.items()).encode()}
    assets["SHA256SUMS"] = inventory(assets)
    return assets


def hold():
    html = """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Guest reader unavailable · Mooseoft</title>
<h1>Guest reader unavailable</h1>
<p>Keep the attachment and key private. Contact the sender through your usual channel.</p></html>
"""
    return assets(html, "default-src 'none'; base-uri 'none'; form-action 'none'", "hold-v1", camera=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--stage", type=Path, help="Prepare a fresh, unrouted static site outside the preview")
    parser.add_argument("--hold", action="store_true", help="Stage an inert fallback with no inputs")
    args = parser.parse_args()
    if args.hold and not args.stage:
        parser.error("--hold requires --stage")
    if args.hold:
        output = hold()
    else:
        compile_worker()
        output = assemble(compile_decoder())
    if args.stage:
        print(stage(args.stage, output, args.hold, args.check))
    else:
        if args.check:
            if read_exact(OUT, output.keys()) != output:
                raise SystemExit("Preview differs from the current build")
        else:
            OUT.mkdir(exist_ok=True)
            if OUT.is_symlink() or any(p.name not in output or p.is_symlink() or not p.is_file()
                                      for p in OUT.iterdir()):
                raise SystemExit("Unexpected preview contents. Use a fresh directory.")
            for name, data in output.items():
                (OUT / name).write_bytes(data)
        print(OUT)
