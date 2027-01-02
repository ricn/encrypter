"""Offline local reader and real CLI exchange, disposable profiles only."""
from pathlib import Path
import sys
import shutil
import tempfile
from threading import Thread

from browser import browser
from test_share import ROOT, create, enroll, enroll_company
sys.path.insert(0, str(ROOT / "infra/reader"))
from serve import OUT, reader


def check_delivery(folder):
    # Corrupted or mixed artifacts must fail before binding. Restoring the
    # matching bundle must make a new loopback reader available.
    root = folder / "bundle"
    shutil.copytree(OUT, root)
    for name in ("headers.txt", "index.html", "SHA256SUMS"):
        original = (root / name).read_bytes()
        for missing in (False, True):
            if missing:
                (root / name).unlink()
            else:
                (root / name).write_bytes(original[:-1])
            try:
                with reader(root=root):
                    raise AssertionError("incomplete bundle accepted")
            except ValueError as error:
                assert "Rebuild" in str(error)
        (root / name).write_bytes(original)
    with reader(root=root):
        pass


def start_offline(page):
    requests, downloads, errors = [], [], []
    page.set_viewport_size({"width": 375, "height": 720})

    page.on("download", lambda d: downloads.append(d))
    page.on("pageerror", lambda _: errors.append(True))
    # Playwright Firefox 146 needs most of ten seconds to check the largest file.
    page.set_default_timeout(30000)
    with reader() as server:
        origin = f"http://127.0.0.1:{server.server_port}"
        page.route(origin + "/", lambda r: r.continue_())
        page.route("blob:" + origin + "/**", lambda r: r.continue_())
        page.context.on("request", lambda req: requests.append(req.method) if req.url.startswith("http") else None)
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            response = page.goto(origin)
            assert response.headers["x-frame-options"] == "DENY"
            assert "connect-src 'none'" in response.headers["content-security-policy"]
            assert response.headers["cache-control"].startswith("no-store")
            page.locator("#choose:enabled").wait_for()
            page.unroute(origin + "/")
        finally:
            server.shutdown()
            thread.join()
    assert requests == ["GET"]
    requests.clear()
    # WebKit's offline emulation also disables local File and Blob reads.
    if page.context.browser.browser_type.name != "webkit":
        page.context.set_offline(True)
    return requests, downloads, errors


def enter_key(field, text):
    try:
        field.fill(text)
    except Exception:
        # Playwright call logs can include the value passed to fill().
        raise AssertionError("guest key entry failed") from None


def check(page, folder, key, source, attachment):
    requests, downloads, errors = start_offline(page)
    assert page.locator(".badge").inner_text() == "Beta"
    assert "Local test" not in page.content()
    intro = page.locator(".intro").inner_text()
    assert "https://open.mooseoft.com/" in intro
    assert "pre-freeze" in intro.lower()
    status = page.locator("#status")
    picker = page.locator("#file")
    field = page.locator("#key")
    review = page.locator("#review")
    bad = folder / "ordinary.moose"
    bad.write_bytes(b"MOOSECT" + bytes(200))
    picker.set_input_files(bad)
    page.get_by_text("Ask the sender for a guest copy", exact=False).wait_for()
    assert field.is_hidden()
    bad.write_bytes(bytes(34603009))
    picker.set_input_files(bad)
    page.get_by_text("33 MiB", exact=False).first.wait_for()
    assert field.is_hidden()

    def verify(text):
        enter_key(field, text)
        page.locator("#check").click()

    def accepted():
        review.wait_for()
        assert page.locator("#back").evaluate("el => el === document.activeElement")
        assert "Signature valid · Sender identity unconfirmed" in review.inner_text()
        assert "replace an existing file" in review.inner_text() and "partial file" in review.inner_text()
        assert "Local sender" in review.inner_text() and source.name in review.inner_text()
        assert field.input_value() == "" and not downloads
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")

    damaged = bytearray(attachment.read_bytes())
    damaged[-1] ^= 1
    bad.write_bytes(damaged)
    picker.set_input_files(bad)
    verify(key)
    page.get_by_text("couldn’t verify", exact=False).wait_for()
    assert review.is_hidden()
    page.evaluate("""async bytes => {
        const data = new DataTransfer();
        data.items.add(new File([new Uint8Array(bytes)], "dropped.mguest"));
        document.dispatchEvent(new DragEvent("drop", {dataTransfer: data, bubbles: true}));
    }""", list(attachment.read_bytes()))
    verify("MG1-wrong")
    page.get_by_text("Check the guest key", exact=False).wait_for()
    assert review.is_hidden() and field.is_visible()
    enter_key(field, key)
    page.evaluate("""() => {
        document.querySelector('#check').click();
        document.querySelector('#cancel').click();
    }""")
    assert field.is_visible() and not field.input_value() and not downloads
    verify(key)
    accepted()
    page.evaluate("""() => {
        document.querySelector('#key').dispatchEvent(new Event('input'));
        document.querySelector('#download').click();
    }""")
    assert review.is_hidden() and not downloads
    verify(key)
    accepted()
    page.locator("#back").click()
    assert review.is_hidden()
    verify(key)
    accepted()
    page.evaluate("window.dispatchEvent(new Event('pagehide'))")
    page.evaluate("window.dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true}))")
    page.locator("#choose:enabled").wait_for()
    assert review.is_hidden() and not field.input_value()
    picker.set_input_files(attachment)
    verify(key)
    accepted()
    picker.set_input_files(bad)
    field.wait_for()
    assert review.is_hidden()
    picker.set_input_files(attachment)
    verify(key)
    accepted()
    page.evaluate("""() => {
        window.originalUrl = URL.createObjectURL;
        URL.createObjectURL = () => { throw Error("unavailable"); };
    }""")
    page.locator("#download").click()
    page.get_by_text("Download unavailable", exact=False).wait_for()
    page.evaluate("() => { URL.createObjectURL = window.originalUrl; }")
    assert not downloads and review.is_hidden()
    verify("MG1-" + key[4:].replace("-", ""))
    accepted()
    # A replacement at the original path must never be fetched after review.
    attachment.write_bytes(b"replacement")
    with page.expect_download() as downloaded:
        page.locator("#download").click()
    assert downloaded.value.suggested_filename == source.name
    assert downloaded.value.path().read_bytes() == source.read_bytes()
    assert "Download requested" in status.inner_text()
    assert not errors and not requests and len(downloads) == 1
    assert page.evaluate("!localStorage.length && !sessionStorage.length && !document.cookie")
    assert key not in page.content()
    for capability in ("URL.revokeObjectURL", "HTMLAnchorElement.prototype.click", "Worker"):
        page.evaluate("""path => {
            window.dispatchEvent(new Event('pagehide'));
            const parts = path.split(".");
            const name = parts.pop();
            const object = parts.reduce((value, part) => value[part], window);
            const original = Object.getOwnPropertyDescriptor(object, name);
            Object.defineProperty(object, name, {value:undefined, configurable:true});
            window.dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true}));
            if (original) Object.defineProperty(object, name, original);
            else delete object[name];
        }""", capability)
        page.get_by_text("Try a supported browser", exact=False).wait_for(timeout=2000)
        assert page.locator("#choose").is_disabled() and field.is_hidden()
        assert len(downloads) == 1 and not requests and not errors


def exchange_in_browser(engine, cases):
    """Check the delivered page, including a real empty download and late callbacks."""
    with browser(name=engine) as page:
        requests, downloads, errors = start_offline(page)
        picker = page.locator("#file")
        field = page.locator("#key")
        review = page.locator("#review")
        download = page.locator("#download")
        released = 0

        def verify(path, text):
            picker.set_input_files(path)
            field.wait_for()
            enter_key(field, text.decode("ascii"))
            page.locator("#check").click()

        # Delay an actual worker review until the user has switched inputs.
        # Deliver its queued callback even if the worker has been terminated.
        page.evaluate("""() => {
            const Native = window.Worker;
            window.Worker = class extends Native {
                set onmessage(handler) {
                    super.onmessage = event => {
                        if (event.data.status !== "review") return handler(event);
                        window.Worker = Native;
                        window.deliverLate = () => handler(event);
                    };
                }
            };
        }""")
        first, second = cases[:2]
        verify(first[0], first[1])
        page.wait_for_function("() => typeof deliverLate === 'function'")
        picker.set_input_files(second[0])
        field.wait_for()
        page.evaluate("() => { deliverLate(); delete window.deliverLate; }")
        assert review.is_hidden() and download.is_disabled() and not downloads

        for path, key, expected in cases:
            try:
                if key is None:
                    picker.set_input_files(path)
                else:
                    verify(path, key)
                if isinstance(expected, str):
                    page.locator("#status").filter(has_text=expected).wait_for()
                    if key is None:
                        assert field.is_hidden()
                    assert review.is_hidden() and download.is_disabled()
                else:
                    review.wait_for()
                    assert page.locator("#name").text_content() == "sample.bin"
                    assert not field.input_value() and len(downloads) == released
                    with page.expect_download() as result:
                        download.click()
                    assert result.value.suggested_filename == "sample.bin"
                    actual = result.value.path().read_bytes()
                    assert actual == (bytes(range(256)) * ((expected + 255) // 256))[:expected]
                    result.value.delete()
                    released += 1
                    assert review.is_hidden() and download.is_disabled()
                assert not requests and not errors and len(downloads) == released
            except Exception:
                raise AssertionError(f"offline exchange failed for {path.name}, expected {expected}") from None
        print(f"Offline browser passed {len(cases)} trials, {released} approved downloads")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        check_delivery(folder)
        cli = enroll(Path(sys.argv[2]).resolve(), folder)
        source = folder / "Note & report.txt"
        source.write_bytes(b"synthetic guest sample\x00\xff")
        attachment = folder / "attachment.mguest"
        for managed in (False, True):
            company = enroll_company(cli, folder) if managed else ()
            extra = ["--no-sender-copy"] if managed else []
            key = create(cli, source, attachment, company=company, extra=extra)
            with browser() as page:
                check(page, folder, key, source, attachment)
            attachment.unlink()
        print("Personal and company CLI attachments passed offline review and download")
