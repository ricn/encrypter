"""Run only public synthetic vectors against the candidate Wasm worker."""
import argparse
from base64 import b32encode
from contextlib import nullcontext
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from browser import ORIGIN, browser
from verify import sample_memory
import read_vectors as reader
import write_vectors as writer

HERE = Path(__file__).resolve().parent
WASM = Path("target/wasm32-unknown-emscripten/release/examples")


def credential(seed, compact):
    chars = b32encode(seed + sha256(b"Mooseoft guest v1 text" + seed).digest()[:3])
    return b"MG1-" + (chars if compact else b"-".join(chars[i:i+4] for i in range(0, 56, 4)))


def run(page, directory, case, salt, action, expected):
    name = case["id"]
    source = directory / (name + ".mguest")
    assert source.stat().st_size <= reader.MAX_WIRE
    assert sha256(source.read_bytes()).hexdigest() == case["sha256"]
    key = reader.seed(salt, ("wrong/" if action == "wrong" else "guest/") + name)
    payload = credential(key, action in ("compact", "compact-qr"))
    if action == "qr-checksum":
        payload = payload[:-1] + (b"A" if payload[-1:] != b"A" else b"B")
    elif action == "qr-url":
        payload = b"https://example.invalid/"
    elif action == "qr-extra":
        payload += b"\n"
    elif action == "qr-nul":
        payload = payload[:-1] + b"\0"
    page.locator("input").set_input_files(source)
    page.evaluate("""async () => {
        const start = performance.now();
        const worker = window.trial = new Worker("candidate.js");
        window.next = () => new Promise((resolve, reject) => {
            const timer = setTimeout(() => reject(Error("worker timed out")), 15000);
            worker.onmessage = ({data}) => { clearTimeout(timer); resolve(data); };
            worker.onerror = () => reject(Error("worker failed"));
        });
        if ((await next()).status !== "ready") throw Error("not ready");
        window.cold = performance.now() - start;
    }""")
    # Transfer the test input only after the worker and its Wasm have loaded.
    page.evaluate("""async () => {
        const source = document.querySelector("input").files[0];
        if (source.size > 34603008) throw Error("invalid fixture size");
        window.input = await source.arrayBuffer();
    }""")
    page.locator("input").set_input_files([])
    page.context.set_offline(True)
    try:
        result = page.evaluate("""async ({payload, action}) => {
            const file = action === "oversize" ? new ArrayBuffer(34603009) : window.input;
            delete window.input;
            const key = new Uint8Array(payload);
            const start = performance.now();
            const pending = next();
            trial.postMessage({file, key, qr:action !== "compact"}, [file,key.buffer]);
            let data = await pending;
            if (data.status === "verifying") {
                if (Object.keys(data).length !== 1) throw Error("early output");
                if (action === "cancel") {
                    const before = performance.now();
                    trial.terminate();
                    const terminate = performance.now() - before;
                    await new Promise((resolve, reject) => {
                        trial.onmessage = () => reject(Error("late worker result"));
                        setTimeout(resolve, 500);
                    });
                    return {status:"cancelled", terminate};
                }
                data = await next();
            }
            if (data.status === "review") {
                if (Object.keys(data.details).sort().join() !== "length,name,signer") throw Error("review");
                delete data.details;
            }
            if (Object.keys(data).some(k => !["status","heap"].includes(k))) {
                throw Error("unexpected data before approval");
            }
            return {...data, cold, ms:performance.now()-start};
        }""", {"payload": list(payload), "action": action})
        print(name, action, result)
        assert result["status"] == expected
        if action in ("decline", "cancel"):
            return
        response = page.evaluate("""async () => {
            const pending = next();
            trial.postMessage({approve:true});
            const data = await pending;
            if (data.status !== "approved") return Object.keys(data).length === 1 && data.status;
            const link = document.createElement("a");
            link.href = URL.createObjectURL(new Blob([data.content], {type:"application/octet-stream"}));
            link.download = "sample.bin";
            link.textContent = "Download sample";
            document.body.append(link);
            return data.status;
        }""")
        if expected == "review":
            assert response == "approved"
            with page.expect_download() as download:
                page.locator("a").click()
            assert download.value.suggested_filename == "sample.bin"
            actual = download.value.path().read_bytes()
            assert len(actual) == case["content_length"] and sha256(actual).hexdigest() == case["content_sha256"]
            page.evaluate("""() => {
                const link = document.querySelector("a");
                URL.revokeObjectURL(link.href);
                link.remove();
            }""")
        else:
            assert response == "refused"
        assert page.evaluate("""async () => {
            const pending = next();
            trial.postMessage({approve:true});
            const data = await pending;
            return Object.keys(data).length === 1 && data.status === "refused";
        }""")
    finally:
        page.evaluate("trial.terminate()")
        page.context.set_offline(False)


def exercise(directory, rss):
    index = json.loads((directory / "vectors.json").read_bytes())
    salt = bytes.fromhex(index["salt"])
    cases = index["cases"]
    worker = (HERE.parents[1] / "infra/reader/worker.js").read_bytes() + b"\n" + (WASM / "guest_candidate.js").read_bytes()
    assets = {
        "/candidate.js": ("application/javascript", worker),
        "/guest_candidate.wasm": ("application/wasm", (WASM / "guest_candidate.wasm").read_bytes()),
    }
    with browser(assets) as page:
        requests, downloads = [], []
        page.context.on("request", lambda r: requests.append(r.url) if r.url.startswith("http") else None)
        page.on("download", lambda d: downloads.append(d))
        trials = [(c, "qr", c["expect"]["guest"]) for c in cases]
        trials.extend((cases[1], action, status) for action, status in (
            ("compact", "review"), ("compact-qr", "text"), ("wrong", "unwrap"),
            ("qr-checksum", "text"), ("qr-url", "text"), ("qr-extra", "size"), ("qr-nul", "text"),
            ("oversize", "size"), ("decline", "review"), ("qr", "review")))
        largest = max(cases, key=lambda case: case["content_length"])
        trials.extend([(largest, "cancel", "cancelled"), (largest, "retry", "review")])
        session = page.context.browser.new_browser_cdp_session() if rss else None
        for case, action, status in trials:
            requests.clear()
            before = len(downloads)
            with sample_memory(page, session) if rss and case == largest else nullcontext():
                run(page, directory, case, salt, action, status)
            assert len(downloads) - before == int(status == "review" and action != "decline")
            assert requests == [f"{ORIGIN}/candidate.js", f"{ORIGIN}/guest_candidate.wasm"]


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", choices=("chrome", "chromium", "msedge", "firefox", "webkit"))
    parser.add_argument("--fresh", action="store_true")
    parser.add_argument("--rss", action="store_true", help="sample the largest file on Chromium with macOS ps")
    args = parser.parse_args()
    if args.rss and args.browser not in ("chrome", "msedge"):
        parser.error("--rss requires a Chromium browser")
    with TemporaryDirectory() as tmp:
        if args.fresh:
            directory = Path(tmp) / "fresh"
            writer.write(directory, replay=False, boundaries=True)
        else:
            directory = reader.ROOT / "testdata/packages/guest-v1"
        exercise(directory, args.rss)
