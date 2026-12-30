"""Offline phone-to-reader tests. Only synthetic keys and video, no hardware."""
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import tempfile

from browser import browser
import read_vectors as reader
from test_candidate import credential
from test_reader import start_offline, enter_key
from test_vectors import CORPUS


def matrix(payload):
    import segno
    code = segno.make_qr(payload, mode="byte", error="M", boost_error=False)
    return [list(row) for row in code.matrix_iter(border=4)]


def choose(page, path):
    page.locator("#file").set_input_files(path)
    page.locator("#key").wait_for()


def chromium_device(engine, source, code):
    # A virtual camera exercises real getUserMedia, permission policy, video
    # playback and frame callbacks without access to any physical device.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "synthetic.y4m"
        y = bytearray([235]) * (640 * 480)
        for i, row in enumerate(code):
            for j, dark in enumerate(row):
                if dark:
                    for line in range(8):
                        offset = (60 + i * 8 + line) * 640 + 140 + j * 8
                        y[offset:offset+8] = bytes([16]) * 8
        path.write_bytes(b"YUV4MPEG2 W640 H480 F15:1 Ip A1:1 C420\nFRAME\n" +
                         y + bytes([128]) * (640 * 480 // 2))
        with browser(name=engine, fake_video=path) as page:
            requests, downloads, errors = start_offline(page)
            page.context.grant_permissions(["camera"], origin=page.url.rstrip("/"))
            choose(page, source)
            page.evaluate("""() => {
                window.timing = {};
                document.getElementById("scan").addEventListener("click", () => {
                    timing.start = performance.now();
                }, true);
                document.querySelector("video").onplaying = event => {
                    window.cameraTrack = event.target.srcObject.getVideoTracks()[0];
                    timing.play = performance.now();
                };
                window.Worker = class extends Worker {
                    constructor(url, options) {
                        super(url, options);
                        this.addEventListener("message", e => {
                            if (e.data.key) timing.result = performance.now();
                        });
                    }
                    postMessage(data, transfer) {
                        if (data.pixels) timing.frame = performance.now();
                        super.postMessage(data, transfer);
                    }
                };
            }""")
            page.locator("#scan").click()
            page.wait_for_function("""() => !document.getElementById("review").hidden ||
                                   document.getElementById("status").dataset.error === "true" """,
                                   timeout=35000)
            print("Startup, first frame after play, decode in ms", page.evaluate("""() =>
                [timing.play - timing.start, timing.frame - timing.play,
                 timing.result - timing.frame].map(Math.round)"""))
            assert page.locator("#review").is_visible(), page.locator("#status").text_content()
            assert page.evaluate("cameraTrack.readyState === 'ended' && !document.querySelector('video').srcObject")
            page.locator("#back").click()
            assert not requests and not errors and not downloads
            print("Virtual camera reached review and stopped before approval")


def scan_desktop(engine, folder, png):
    with browser(name=engine) as page, tempfile.TemporaryDirectory() as tmp:
        page.add_init_script(path=Path(__file__).with_name("camera_feed.js"))
        requests, downloads, errors = start_offline(page)
        choose(page, folder / "desktop.mguest")
        page.evaluate("""async bytes => {
            const image = await createImageBitmap(new Blob([new Uint8Array(bytes)], {type:"image/png"}));
            feed.mode = "video";
            feed.show([]);
            // Model a phone held at a slight angle against a darker background.
            const ctx = feed.canvas.getContext("2d");
            ctx.save();
            ctx.fillStyle = "#333";
            ctx.fillRect(0, 0, 640, 480);
            ctx.translate(320, 240);
            ctx.rotate(0.14);
            ctx.globalAlpha = 0.8;
            ctx.drawImage(image, -150, -165, 300, 330);
            ctx.restore();
            image.close();
        }""", list(png))
        page.locator("#scan").click()
        page.locator("#review").wait_for()
        assert page.evaluate("feed.stopped() && !feed.violations")
        assert not downloads
        with page.expect_download() as downloading:
            page.locator("#download").click()
        path = Path(tmp) / "output"
        downloading.value.save_as(path)
        assert path.read_bytes() == (folder / "sample.bin").read_bytes()
        assert not requests and not errors
        print("Desktop clipboard QR opened the maximum company attachment offline", flush=True)


def exercise(engine):
    import segno
    source = CORPUS / "retained-sender.mguest"
    index = json.loads((CORPUS / "vectors.json").read_bytes())
    salt = bytes.fromhex(index["salt"])
    secret = reader.seed(salt, "guest/retained-sender")
    key = credential(secret, False)
    code = matrix(key)
    assert len(code) == 45
    if engine in ("chrome", "chromium", "msedge"):
        chromium_device(engine, source, code)
    with browser(name=engine) as page, tempfile.TemporaryDirectory() as tmp:
        page.add_init_script(path=Path(__file__).with_name("camera_feed.js"))
        requests, downloads, errors = start_offline(page)
        scan = page.locator("#scan")
        field = page.locator("#key")
        status = page.locator("#status")
        review = page.locator("#review")

        def start(mode, symbols=(), width=640, height=480):
            page.evaluate("""([mode, symbols, w, h]) => {
                feed.mode = mode;
                feed.frames = 0;
                feed.show(symbols, w, h);
            }""", [mode, symbols, width, height])
            scan.click()

        def stopped():
            page.wait_for_function("""() => feed.stopped() && !feed.workers &&
                                    !document.querySelector("video").srcObject""")
            assert not page.evaluate("feed.violations")
            assert not requests and not errors and not downloads
            assert review.is_hidden()

        def refused(message):
            status.filter(has_text=message).wait_for(timeout=4000)
            stopped()
            assert field.is_visible() and not field.input_value()
            assert page.evaluate("document.activeElement.id === 'key'")
            assert scan.is_enabled()

        def manual_retry():
            page.evaluate("feed.manual = true")
            enter_key(field, key.decode("ascii"))
            page.locator("#check").click()
            review.wait_for()
            page.locator("#back").click()
            page.evaluate("feed.manual = false")
            stopped()

        assert not scan.is_visible()
        choose(page, source)
        assert page.evaluate("feed.calls === 0")
        assert scan.is_visible(), "No scan action for a selected guest attachment"
        start("deny")
        refused("Couldn’t use the camera")
        assert page.evaluate("feed.calls === 1")
        manual_retry()
        start("pending")
        scan.click()
        assert scan.is_disabled()
        enter_key(field, "MG1-")
        assert page.evaluate("feed.calls === 2")
        page.evaluate("feed.grant()")
        page.locator("#scan:enabled").wait_for()
        stopped()
        assert page.evaluate("feed.frames === 0 && feed.tracks.length === 1")
        assert field.input_value() == "MG1-"
        start("multiple")
        refused("Couldn’t use the camera")
        assert page.evaluate("feed.tracks.length === 3")
        start("video", [code], 1281, 720)
        refused("Couldn’t use the camera")
        assert page.evaluate("feed.frames === 0")
        for mode in ("padding", "oversize"):
            start(mode, [code])
            refused("single guest QR")
        start("slow-capture", [code])
        refused("timed out")
        assert page.evaluate("feed.slowCapture && feed.frames === 0")
        manual_retry()
        for mode in ("late", "stall"):
            start(mode, [code])
            refused("timed out")
            assert page.evaluate("feed.frames === 1")
        start("stale", [code])
        refused("Camera stopped")

        # A structured-append fragment containing even a full valid credential is ineligible.
        split = segno.make_sequence(key * 2, mode="byte", error="M", version=5,
                                    boost_error=False, symbol_count=2)[0]
        fragment = [list(row) for row in split.matrix_iter(border=4)]
        for symbols in ([code, code], [fragment], [matrix(b"https://example.invalid/")],
                        [matrix(credential(secret, True))], [matrix(key + b"\0")]):
            start("video", symbols)
            refused("single guest QR")
        for payload in (key[:-1] + (b"A" if key[-1:] != b"A" else b"B"),
                        credential(reader.seed(salt, "guest/guest-only"), False)):
            start("video", [matrix(payload)])
            refused("Check the guest key")

        start("video")
        page.wait_for_function("() => feed.frames >= 2")
        page.keyboard.press("Escape")
        refused("Camera stopped")
        start("video")
        page.wait_for_function("() => feed.frames >= 1")
        field.press("Enter")
        refused("Camera stopped")
        start("video")
        page.wait_for_function("() => feed.frames >= 1")
        enter_key(field, "MG1-")
        stopped()
        start("video")
        page.wait_for_function("() => feed.frames >= 1")
        choose(page, CORPUS / "mismatched-binding.mguest")
        stopped()
        mismatch = credential(reader.seed(salt, "guest/mismatched-binding"), False)
        start("video", [matrix(mismatch)])
        refused("verify the attachment")
        choose(page, source)
        start("video")
        page.wait_for_function("() => feed.frames >= 1")
        page.evaluate("""() => {
            Object.defineProperty(document, "hidden", {configurable:true, value:true});
            document.dispatchEvent(new Event("visibilitychange"));
            delete document.hidden;
        }""")
        refused("Camera stopped")
        start("pending")
        page.evaluate("() => { feed.jump += 30000; feed.grant(); }")
        refused("timed out")
        start("video")
        page.wait_for_function("() => feed.frames >= 1")
        page.evaluate("window.dispatchEvent(new Event('pagehide'))")
        stopped()
        page.evaluate("window.dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true}))")
        page.locator("#choose:enabled").wait_for()
        assert not scan.is_visible()
        choose(page, source)

        start("video", [code], 1280, 720)
        review.wait_for()
        assert page.evaluate("feed.stopped() && !document.querySelector('video').srcObject && !feed.violations")
        assert not downloads
        with page.expect_download() as downloading:
            page.locator("#download").click()
        status.filter(has_text="Download requested").wait_for()
        assert len(downloads) == 1
        path = Path(tmp) / "output"
        downloading.value.save_as(path)
        case = next(c for c in index["cases"] if c["id"] == "retained-sender")
        assert sha256(path.read_bytes()).hexdigest() == case["content_sha256"]
        assert not requests and not errors
        assert page.evaluate("""async () => !feed.workers && !feed.violations &&
            !localStorage.length && !sessionStorage.length && !document.cookie &&
            !history.state && !(await caches.keys()).length &&
            (!indexedDB.databases || !(await indexedDB.databases()).length)""")
        print("Offline QR review, refusal, cleanup, deadlines and approved bytes passed")


if __name__ == "__main__":
    if not __debug__ or os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Enable assertions and disable Playwright logging")
    exercise(sys.argv[1])
