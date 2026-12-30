"""Opt-in browser check. Stop the fixture server before verification starts."""

from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from threading import Thread

import verify


def load_and_disconnect(page, root, requests):
    with verify.device_server(root, "127.0.0.1") as server:
        origin = f"http://127.0.0.1:{server.server_port}"
        # Permit only this server's random test path and its local Blob URLs.
        assets = origin + server.prefix + "**"
        page.route(assets, lambda route: route.continue_())
        page.route("blob:" + origin + "/**", lambda route: route.continue_())
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            page.goto(origin + server.prefix + "offline.html")
            page.get_by_text("Ready to disconnect", exact=True).wait_for(timeout=20000)
            page.context.on("request", lambda r: requests.append(r.url.split(":", 1)[0]))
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
    # A browser can suppress a duplicate download even when the page requests it.
    page.add_init_script("""
        window.handoffs = 0;
        document.addEventListener("click", event => {
            if (event.target.matches("a[download]")) window.handoffs++;
        }, true);
    """)
    if outcome in ("expire", "success"):
        page.clock.install()
    load_and_disconnect(page, root, requests)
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
    assert page.evaluate("window.handoffs") == len(downloads) == int(outcome == "success")
    assert not action.is_visible()
    assert not errors, "unexpected script error"
    assert all(scheme == "blob" for scheme in requests), "unexpected request after readiness"
    print(outcome, "passed after server shutdown")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable Python assertions for browser verification checks")
    from browser import browser

    with TemporaryDirectory() as tmp:
        root = Path(tmp) / "fixtures"
        verify.prepare_fixtures(root)
        for outcome in ("leave", "expire", "cancel", "abort", "success", "reject"):
            if outcome == "reject":
                shutil.copyfile(root / "digest", root / str(4 << 20))
            with browser() as page:
                check(page, root, outcome)
