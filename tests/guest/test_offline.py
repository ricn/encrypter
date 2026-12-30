"""Opt-in browser check. Stop the fixture server before verification starts."""

from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from threading import Thread

import verify

SAMPLE = str(4 << 20)


def check_stalled_load(page, url):
    # Keep a sample fetch pending without relying on network timeouts.
    page.clock.install()
    page.add_init_script("""
        window.fetch = (_, {signal}) => new Promise((resolve, reject) => {
            window.sampleSignal = signal;
            signal.addEventListener("abort", () => reject(signal.reason));
        });
    """)
    for cancel in (False, True):
        page.goto(url)
        assert page.evaluate("window.sampleSignal && !sampleSignal.aborted")
        if cancel:
            page.get_by_role("button", name="Cancel").click(timeout=3000)
        page.clock.fast_forward(16000)
        assert page.evaluate("sampleSignal.aborted"), "stalled fixture request still running"
        expected = "Canceled" if cancel else "Sample loading timed out. Reconnect and reload."
        assert page.locator("output").text_content() == expected
        assert page.locator("#verify").is_disabled() and not page.locator("#download").is_visible()
        assert not page.workers
    print("stalled load timeout and cancellation passed")


def load_and_disconnect(page, root, requests):
    with verify.device_server(root, "127.0.0.1") as server:
        origin = f"http://127.0.0.1:{server.server_port}"
        base = origin + server.prefix
        assets = base + "**"
        # A request from the ready handler can precede Playwright seeing the
        # message. Observe from navigation and allow each startup asset once.
        files = ("offline.html", "measure.js", SAMPLE, "worker.js", "guest_probe.wasm")
        startup = {base + name for name in files}

        def observe(request):
            if request.method == "GET" and request.url in startup:
                startup.remove(request.url)
            elif not request.url.startswith("blob:" + origin + "/"):
                requests.append(request.url.split(":", 1)[0])

        page.context.on("request", observe)
        page.route(assets, lambda route: route.continue_())
        page.route("blob:" + origin + "/**", lambda route: route.continue_())
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            page.goto(base + "offline.html")
            page.get_by_text("Ready to disconnect", exact=True).wait_for(timeout=20000)
            startup.clear()
            page.unroute(assets)
        finally:
            server.shutdown()
            thread.join()

    # WebKit's offline emulation also prevents local Blob reads.
    if page.context.browser.browser_type.name != "webkit":
        page.context.set_offline(True)
        assert not page.evaluate("navigator.onLine")


def check(page, root, outcome):
    downloads, requests, errors = [], [], []
    page.on("download", lambda event: downloads.append(event))
    page.on("pageerror", lambda _: errors.append(True))
    # Observe the real calls independently of page status and browser download
    # events. Browsers can suppress duplicate requests.
    page.add_init_script("""
        window.trialEvents = [];
        const send = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(...args) {
            send.apply(this, args);
            trialEvents.push(args[0].file.size);
        };
        let target;
        document.addEventListener("click", event => {
            if (event.target.matches("#cancel")) trialEvents.push("cancel");
            if (event.target.matches("a[download]")) {
                target = event.target.href;
                trialEvents.push("download");
            }
        }, true);
        const revoke = URL.revokeObjectURL;
        URL.revokeObjectURL = url => {
            revoke(url);
            if (target && url === target) trialEvents.push("revoked");
        };
    """)
    if outcome in ("expire", "success"):
        page.clock.install()
    load_and_disconnect(page, root, requests)
    assert page.evaluate("window.trialEvents") == [], "unexpected action before disconnect"
    assert len(page.workers) == 1, "expected a ready worker"
    action = page.get_by_role("button", name="Download marker")
    assert not action.is_visible()
    if outcome == "expire":
        page.clock.fast_forward(121000)
        assert page.get_by_role("button", name="Verify sample").is_disabled()
        assert page.locator("output").text_content() == "Trial expired. Reconnect and reload."
    elif outcome == "cancel":
        page.get_by_role("button", name="Cancel").click()
        page.get_by_text("Canceled", exact=True).wait_for(timeout=3000)
    elif outcome == "abort":
        # Cancel after dispatch, before a worker result can be handled.
        page.evaluate("""() => {
            document.querySelector('#verify').click();
            queueMicrotask(() => document.querySelector('#cancel').click());
        }""")
        page.get_by_text("Canceled", exact=True).wait_for(timeout=3000)
    else:
        if outcome == "success":
            # Time spent disconnecting must not consume the 15 s worker budget.
            page.clock.fast_forward(20000)
        page.get_by_role("button", name="Verify sample").click()
        if outcome == "reject":
            page.get_by_text("Sample rejected", exact=True).wait_for(timeout=18000)
        elif outcome == "leave":
            action.wait_for(timeout=18000)
            # Model page caching with a retained reference to the old button.
            page.evaluate("""() => {
                const old = document.querySelector('#download');
                dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
                old.click();
            }""")
        else:
            action.wait_for(timeout=18000)
            assert page.locator("output").text_content().startswith("Verified ·")
            assert not downloads
            with page.expect_download(timeout=10000) as event:
                action.click()
            page.locator("#download").evaluate("button => button.click()")
            assert event.value.suggested_filename.startswith("mooseoft-test-")
            assert page.locator("output").text_content() == "Download requested. Check your browser’s downloads."
            page.wait_for_function("() => !document.querySelector('a')", timeout=5000)
            assert event.value.path().read_bytes() == bytes(range(256)) * 16384
    page.wait_for_timeout(500)
    sent = (root / SAMPLE).stat().st_size
    expected = {
        "expire": [],
        "cancel": ["cancel"],
        "abort": [sent, "cancel"],
        "reject": [sent],
        "leave": [sent],
        "success": [sent, "download", "revoked"],
    }
    assert page.evaluate("window.trialEvents") == expected[outcome], "unexpected worker or download sequence"
    assert not page.workers, "verification worker still running"
    assert len(downloads) == int(outcome == "success")
    assert not action.is_visible()
    assert not errors, "unexpected script error"
    assert not requests, "unexpected request outside fixture loading"
    print(outcome, "passed after server shutdown")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable Python assertions for browser verification checks")
    from browser import ORIGIN, browser

    with browser({
        "/offline.html": ("text/html", (verify.HERE / "offline.html").read_bytes()),
        "/measure.js": ("text/javascript", (verify.HERE / "measure.js").read_bytes()),
    }) as page:
        check_stalled_load(page, ORIGIN + "/offline.html")
    with TemporaryDirectory() as tmp:
        root = Path(tmp) / "fixtures"
        verify.prepare_fixtures(root)
        for outcome in ("leave", "expire", "cancel", "abort", "success", "reject"):
            if outcome == "reject":
                shutil.copyfile(root / "digest", root / SAMPLE)
            with browser() as page:
                check(page, root, outcome)
