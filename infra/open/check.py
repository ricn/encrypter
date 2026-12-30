"""Run against the Wrangler loopback server or the synthetic HTTPS deployment."""

import hashlib
import re
import sys
from pathlib import Path
from urllib.parse import urlparse
from urllib.request import HTTPRedirectHandler, Request, build_opener

if not __debug__:
    sys.exit("The deployment check requires Python assertions. Remove -O and PYTHONOPTIMIZE.")

from playwright.sync_api import expect

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests/guest"))
from browser import browser  # noqa: E402


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


ROOT = Path(__file__).resolve().parents[2] / "target/open-synthetic/site"
ORIGIN = sys.argv[2].rstrip("/")
assert ORIGIN == "https://open.mooseoft.com" or re.fullmatch(r"http://127\.0\.0\.1:\d+", ORIGIN)
assets = {"/" if path.name == "index.html" else "/" + path.name: path.read_bytes()
          for path in ROOT.iterdir() if path.name != "_headers"}
assert len(assets) == 3

reporting = set()
opener = build_opener(NoRedirect)
for path, data in assets.items():
    request = Request(ORIGIN + path, headers={"User-Agent": "Mooseoft-Deployment-Check/1.0"})
    with opener.open(request, timeout=15) as response:
        assert response.status == 200 and response.url == ORIGIN + path
        assert response.read(len(data) + 1) == data, path
        headers = response.headers
        if path.endswith(".wasm"):
            assert headers.get_content_type() == "application/wasm"
        for line in (ROOT / "_headers").read_text(encoding="utf-8").splitlines()[1:]:
            name, value = line.strip().split(": ", 1)
            assert headers[name] == value, (name, headers[name])
        assert "Set-Cookie" not in headers
        reporting.update(name for name in ("Report-To", "Reporting-Endpoints", "NEL") if name in headers)

with browser() as page:
    context = page.context
    context.unroute("**/*")
    requests = []
    downloads = []
    context.on("request", lambda r: requests.append((r.method, r.url))
               if urlparse(r.url).scheme != "blob" else None)
    page.on("download", lambda d: downloads.append(d))
    status = page.locator("#status")
    buttons = page.get_by_role("button")
    for pattern, action in (
        ("**/sample-*.wasm", lambda r: r.abort()),
        ("**/sample-*.wasm", lambda r: r.fulfill(body=b"mixed", content_type="application/wasm")),
        ("**/sample-*.wasm", lambda r: r.fulfill(
            body=assets[urlparse(r.request.url).path], content_type="text/html")),
        ("**/worker-*.js", lambda r: r.fulfill(body=b"postMessage(1)", content_type="text/javascript")),
    ):
        page.route(pattern, action)
        page.goto(ORIGIN)
        expect(status).to_have_text("Test unavailable", timeout=15000)
        expect(buttons).to_have_count(2)
        for button in buttons.all():
            expect(button).to_be_disabled()
        page.unroute(pattern)
    assert not downloads
    requests.clear()
    page.goto(ORIGIN)
    expect(status).to_have_text("Ready for offline use", timeout=15000)
    assert sorted(requests) == sorted(("GET", ORIGIN + path) for path in assets), requests
    assert not page.locator("form,input,textarea,iframe,[contenteditable]").count()
    assert not downloads
    # Probe the tightened policy while online, before the offline download test.
    assert page.evaluate("""() => new Promise(resolve => {
        addEventListener("securitypolicyviolation", e => resolve(e.effectiveDirective), {once:true});
        fetch(location.href).then(() => resolve("allowed")).catch(() => {});
        setTimeout(() => resolve("no violation"), 2000);
    })""") == "connect-src"
    requests.clear()
    context.set_offline(True)
    for i, size in enumerate((0, 4 * 1024 * 1024)):
        button = buttons.nth(i)
        with page.expect_download(timeout=8000) as pending:
            button.click()
        download = pending.value
        expect(button).to_be_disabled()
        expect(page.locator("output")).to_have_text("Download requested. Check your browser’s downloads.")
        assert re.fullmatch(r"mooseoft-test-[a-f0-9]{12}\.bin", download.suggested_filename)
        assert download.path().read_bytes() == bytes(range(256)) * (size // 256)
    assert downloads[0].suggested_filename == downloads[1].suggested_filename
    assert len(downloads) == 2 and not requests, requests
    assert not context.cookies()
    assert not page.evaluate("localStorage.length + sessionStorage.length")
    assert not page.evaluate("navigator.serviceWorker.getRegistrations().then(rs => rs.length)")

assert not reporting, f"Provider reporting headers present: {sorted(reporting)}"
print("Verified", hashlib.sha256(assets["/"]).hexdigest(), "and both offline downloads")
