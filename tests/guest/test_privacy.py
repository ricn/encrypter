"""Audit the assembled guest page in disposable browsers. Synthetic vectors only."""
import argparse
from contextlib import contextmanager, nullcontext
from hashlib import sha256
import json
import os
from pathlib import Path
import ssl
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread

from browser import ORIGIN, browser
from test_candidate import credential
from test_reader import OUT, check_delivery, enter_key, reader
from verify import sample_memory
import read_vectors
import write_vectors

HERE = Path(__file__).resolve().parent
LIMIT = 32 * 1024 * 1024


def check_controls(engine):
    """Deliberate faults in a separate profile with no attachment or key."""
    with browser(name=engine) as page:
        # A stale script must stay blocked even if the server inventory check
        # is bypassed. The static fallback explains how to recover.
        headers = dict(line.split(": ", 1) for line in (OUT / "headers.txt").read_text().splitlines())
        original = (OUT / "index.html").read_bytes()
        mixed = original.replace(b"<script>", b"<script>/* different build */", 1)
        assert mixed != original
        page.route(ORIGIN + "/", lambda r: r.fulfill(
            headers=headers, content_type="text/html", body=mixed))
        page.reload()
        assert "reload the complete reader" in page.locator("#status").inner_text()
        assert page.locator("#choose").is_disabled() and page.locator("#key").is_hidden()
        assert not page.workers

        page.unroute(ORIGIN + "/")
        # A stale stylesheet, stale document revision or non-root URL must
        # never enable the file picker, even when the script is intact.
        for variant, suffix in (
            (original.replace(b"<style>", b"<style>/* stale */", 1), ""),
            (original.replace(b'data-reader="', b'data-reader="stale-', 1), ""),
            (original, "?test"),
            (original, "#test"),
        ):
            assert variant != original or suffix
            page.route(ORIGIN + "/**", lambda r: r.fulfill(
                headers=headers, content_type="text/html", body=variant))
            page.goto(ORIGIN + "/" + suffix)
            page.wait_for_function("() => !document.getElementById('status').textContent.startsWith('Checking')")
            assert page.locator("#choose").is_disabled(), "incomplete reader or parameterized address accepted"
            assert not page.workers and page.locator("#key").is_hidden()
            page.unroute(ORIGIN + "/**")

        page.goto(ORIGIN)
        audit = Audit(page, ORIGIN + "/")
        page.route(ORIGIN + "/", lambda r: r.fulfill(
            headers=headers, content_type="text/html", body=original))
        audit.ready(page.reload())
        for fault, undo in (
            ("sessionStorage.setItem('test','1')", "sessionStorage.clear()"),
            ("window.leaked = URL.createObjectURL(new Blob())", "URL.revokeObjectURL(leaked)"),
            ("navigator.clipboard.readText().catch(() => {})", None),
        ):
            page.evaluate(fault)
            try:
                audit.inspect()
            except AssertionError:
                if undo:
                    page.evaluate(undo)
                    audit.inspect()
            else:
                raise AssertionError("privacy control went undetected")
        # Force a document request without allowing it to leave the test context.
        page.reload()
        assert audit.requests == [False]
        print("Mixed script and privacy controls detected")


def fixtures(root, names=("guest-only", f"size-{LIMIT}")):
    directory = root / "vectors"
    write_vectors.write(directory, replay=False, boundaries=True)
    index = json.loads((directory / "vectors.json").read_bytes())
    salt = bytes.fromhex(index["salt"])

    def pair(name):
        wire = directory / (name + ".mguest")
        case = next(c for c in index["cases"] if c["id"] == name)
        assert sha256(wire.read_bytes()).hexdigest() == case["sha256"]
        key = credential(read_vectors.seed(salt, "guest/" + name), False)
        return wire, key.decode("ascii")

    return tuple(pair(name) for name in names)


@contextmanager
def serve_https():
    # Only the test context accepts this throwaway loopback certificate.
    with TemporaryDirectory() as tmp, reader() as server:
        cert, key = Path(tmp) / "cert.pem", Path(tmp) / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                        "-subj", "/CN=127.0.0.1", "-keyout", key, "-out", cert],
                       check=True, stderr=subprocess.DEVNULL, timeout=15)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert, key)
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            yield f"https://127.0.0.1:{server.server_port}/"
        finally:
            server.shutdown()
            thread.join()


class Audit:
    def __init__(self, page, url):
        self.page, self.url = page, url
        self.downloads, self.errors, self.requests = [], [], []
        self.expected = 0
        self.phase = "startup"
        page.set_default_timeout(10000)
        page.add_init_script(path=HERE / "observe_reader.js")
        page.on("pageerror", lambda _: self.errors.append("page error"))
        page.on("console", self.console)
        page.on("websocket", lambda _: self.errors.append("socket"))
        page.on("download", lambda item: self.downloads.append(item))
        page.context.on("request", self.request)
        page.route(url, lambda route: route.continue_() if self.phase == "startup" else route.abort())
        page.route("blob:" + url + "**", lambda route: route.continue_())

    def console(self, message):
        # Ignore engine diagnostics. The page observer checks calls to the
        # console independently, including warnings during navigation.
        if message.type == "verbose" or (message.type == "warning" and message.text.startswith("[JavaScript Warning:")):
            return
        # WebKit reports an aborted local Blob load when cancel beats worker startup.
        if (self.phase == "cancel" and message.type == "error"
                and message.text.startswith("Failed to load resource:")
                and "WebKitBlobResource" in message.text):
            return
        self.errors.append("console output")

    def request(self, req):
        if req.url.startswith("blob:" + self.url):
            return
        # Never retain headers, URLs, request data, or error text.
        self.requests.append(self.phase == "startup" and req.method == "GET" and
                             req.url == self.url and req.resource_type == "document" and
                             not req.post_data_buffer and not req.headers.get("cookie"))

    def ready(self, response):
        page = self.page
        if response is not None:
            assert response.status == 200 and self.requests == [True]
            assert response.body() == (OUT / "index.html").read_bytes()
            for line in (OUT / "headers.txt").read_text().splitlines():
                name, value = line.split(": ", 1)
                assert response.header_value(name) == value
            assert not response.header_value("set-cookie")
            assert "connect-src 'none'" in response.headers["content-security-policy"]
            assert "camera=(self)" in response.headers["permissions-policy"]
            assert "microphone=()" in response.headers["permissions-policy"]
            assert "no-store" in response.headers["cache-control"]
            self.requests.clear()
        page.locator("#choose:enabled").wait_for()
        self.phase = "ready"
        self.clean()
        return self.inspect()

    def clean(self):
        page = self.page
        assert page.locator("#review").is_hidden() and page.locator("#download").is_disabled()
        assert page.locator("#key").is_hidden() and not page.locator("#key").input_value()
        assert not page.locator("#file").input_value()
        assert page.evaluate("['name','size','signer'].every(id => !document.getElementById(id).textContent)")

    def inspect(self, *, reviewing=False, pending_url=False):
        page = self.page
        state = page.evaluate("auditReader()")
        assert not any(state["storage"].values()), "reader storage changed"
        assert not page.context.cookies() and page.url == self.url
        assert not (self.errors or self.requests or state["attempts"] or state["violations"]), self.phase
        assert state["downloads"] == self.expected == len(self.downloads), self.phase
        assert state["workers"] == int(reviewing), "worker left running"
        assert state["urls"] == int(reviewing) + int(pending_url), "unexpected live object URL"
        assert state["heap"] <= 128 * 1024 * 1024
        return state

    def choose(self, pair):
        self.phase = "selection"
        self.page.locator("#file").set_input_files(pair[0])
        self.page.locator("#key").wait_for()
        self.inspect()

    def verify(self, key):
        self.phase = "key entry"
        enter_key(self.page.locator("#key"), key)
        self.inspect()
        self.phase = "verification"
        self.page.locator("#check").click()

    def review(self, pair):
        self.verify(pair[1])
        # Allow the reader's two-minute worker deadline to fire first.
        self.page.locator("#review").wait_for(timeout=122000)
        self.inspect(reviewing=True)

    def download(self, size):
        self.phase = "download"
        page = self.page
        with page.expect_download() as result:
            page.locator("#download").click()
        self.expected += 1
        assert result.value.suggested_filename == "sample.bin"
        assert result.value.path().read_bytes() == (bytes(range(256)) * ((size + 255) // 256))[:size]
        page.get_by_text("Download requested", exact=False).wait_for()
        self.clean()
        state = self.inspect(pending_url=True)
        result.value.delete()
        return state["heap"]

    def cancel_and_retry(self, pair, wrong_key):
        page = self.page
        self.choose(pair)
        page.evaluate("""() => {
            const field = document.getElementById("key");
            field.dispatchEvent(new Event("paste", {cancelable:true}));
        }""")
        page.get_by_text("Check the guest key", exact=False).wait_for()
        self.inspect()
        assert page.evaluate("""() => {
            const field = document.getElementById("key");
            const event = new Event("paste", {cancelable:true});
            Object.defineProperty(event, "clipboardData", {
                value: { getData: type => type === "text/plain"
                    ? "Mooseoft · ABCD\\nKeep this key private.\\nMG1-AAAA" : "" }
            });
            field.dispatchEvent(event);
            return event.defaultPrevented;
        }""")
        page.get_by_text("Paste only the single line starting with MG1-", exact=False).wait_for()
        assert page.locator("#key").get_attribute("aria-invalid") == "true"
        assert not page.locator("#key").input_value()
        self.inspect()
        self.verify(wrong_key)
        page.get_by_text("Check the guest key", exact=False).wait_for()
        assert not page.locator("#key").input_value()
        self.inspect()
        self.phase = "cancel"
        enter_key(page.locator("#key"), pair[1])
        page.evaluate("""() => {
            document.getElementById("check").click();
            document.getElementById("cancel").click();
        }""")
        self.inspect()
        self.review(pair)
        page.locator("#back").click()
        self.inspect()
        page.locator("#clear").click()
        self.clean()
        self.inspect()

    def history(self, pair):
        page = self.page
        page.evaluate("history.pushState(null, '')")
        self.choose(pair)
        self.review(pair)
        self.phase = "history"
        page.go_back()
        page.locator("#key").wait_for(state="hidden")
        page.locator("#download").evaluate("button => button.click()")
        self.clean()
        self.inspect()
        # Also cover a cached document even on engines which reload on Back.
        self.choose(pair)
        self.review(pair)
        page.evaluate("""() => {
            const old = document.getElementById("download");
            dispatchEvent(new PageTransitionEvent("pagehide", {persisted:true}));
            dispatchEvent(new PageTransitionEvent("pageshow", {persisted:true}));
            old.click();
        }""")
        self.ready(None)

    def navigate(self, pair):
        page = self.page
        self.choose(pair)
        self.review(pair)
        self.phase = "navigation"
        page.goto("about:blank")
        assert not self.requests and not self.errors
        self.phase = "startup"
        self.ready(page.go_back())
        self.choose(pair)
        enter_key(page.locator("#key"), pair[1])
        self.inspect()
        self.phase = "startup"
        self.ready(page.reload())


def trial(engine, root, pairs, disconnect, rss):
    empty, largest = pairs
    with browser(name=engine, local_https=True) as page:
        with serve_https() as url:
            audit = Audit(page, url)
            startup = audit.ready(page.goto(url))
            print("Startup ms", round(startup["startup"]), "inspected", *startup["storage"])
            if not disconnect:
                audit.navigate(empty)
                exercise(audit, root, empty, largest, rss)
        if disconnect:
            if engine != "webkit":
                page.context.set_offline(True)
            exercise(audit, root, empty, largest, rss)
        print("Disconnected" if disconnect else "Connected", "passed, zero processing requests")


def exercise(audit, root, empty, largest, rss):
    page = audit.page
    oversized = root / "oversized.mguest"
    oversized.write_bytes(largest[0].read_bytes().ljust(read_vectors.MAX_WIRE + 1, b"\0"))
    page.locator("#file").set_input_files(oversized)
    page.get_by_text("33 MiB", exact=False).wait_for()
    audit.clean()
    audit.inspect()
    audit.cancel_and_retry(empty, largest[1])
    audit.history(empty)
    audit.choose(empty)
    audit.review(empty)
    audit.download(0)
    # Observe the real grace period on each engine, with no synthetic clock.
    page.wait_for_function("() => !window.liveReaderUrls()", polling=250, timeout=75000)
    audit.inspect()
    session = page.context.browser.new_browser_cdp_session() if rss else None
    try:
        with sample_memory(page, session) if rss else nullcontext():
            audit.choose(largest)
            audit.review(largest)
            heap = audit.download(LIMIT)
            assert heap > 0
            print("Maximum file Wasm bytes", heap)
    finally:
        if session:
            session.detach()
    audit.phase = "teardown"
    page.evaluate("dispatchEvent(new PageTransitionEvent('pagehide'))")
    audit.inspect()
    page.goto("about:blank")
    page.wait_for_timeout(250)
    assert not audit.requests and not audit.errors and len(audit.downloads) == 2


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable assertions")
    if os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Disable Playwright diagnostics before entering test credentials")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", choices=("chrome", "msedge", "chromium", "firefox", "webkit"))
    parser.add_argument("--rss", action="store_true", help="sample Chromium process memory with macOS ps")
    args = parser.parse_args()
    if args.rss and args.browser not in ("chrome", "msedge", "chromium"):
        parser.error("--rss requires Chromium")
    print((OUT / "SHA256SUMS").read_text(), end="")
    check_controls(args.browser)
    with TemporaryDirectory() as temp:
        directory = Path(temp)
        check_delivery(directory)
        pairs = fixtures(directory)
        for offline in (False, True):
            trial(args.browser, directory, pairs, offline, args.rss)
