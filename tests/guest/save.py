"""Test offline downloads. Optionally compare origin-private storage semantics."""

import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import uuid4

from browser import ORIGIN, browser

REQUESTED = "Download requested. Check your browser’s downloads."
FAILED = "Download request failed. Verify the file again to retry."
UNAVAILABLE = "This browser can’t download the decrypted file locally. Try a supported browser."

SETUP = """
async folder => {
    const root = await navigator.storage.getDirectory();
    window.dir = await root.getDirectoryHandle(folder, {create: true});
    window.entry = name => dir.getFileHandle(name, {create: true});
    window.inspectEntry = async name => {
        try {
            const handle = await dir.getFileHandle(name);
            const file = await handle.getFile();
            return file.size > 64 ? 'large' : await file.text();
        } catch (e) {
            if (e.name === 'NotFoundError') return null;
            throw e;
        }
    };
    window.writeEntry = async (name, data) => {
        const stream = await (await entry(name)).createWritable();
        await stream.write(data);
        await stream.close();
    };
}
"""


def check_readiness(page):
    check = page.get_by_role("button", name="Check browser")
    prepare = page.get_by_role("button", name="Prepare 4 MiB file")
    status = page.locator("output")
    assert check.count() == 1 and prepare.is_disabled()
    for api in ("Worker", "Blob"):
        page.evaluate("api => { window.saved = window[api]; window[api] = undefined; }", api)
        check.click()
        assert status.text_content() == UNAVAILABLE and prepare.is_disabled()
        page.evaluate("api => { window[api] = saved; }", api)
    check.click()
    page.wait_for_function("() => !document.querySelector('#check').disabled", timeout=6000)
    assert status.text_content() == "Ready for a synthetic file."
    assert prepare.is_enabled() and page.evaluate("handoffs") == 0


def check_replaced_action(page):
    # A previously prepared action loses its approval when replaced.
    page.get_by_role("button", name="Prepare empty file").click()
    page.evaluate("""() => {
        const previous = document.querySelector('#review button');
        stageDownload(32, 'declined');
        previous.click();
    }""")
    assert page.evaluate("handoffs") == 0


def check_downloads(page):
    # Model pre-handoff decisions separately from any real key or guest reader.
    events = []
    errors = []
    requests = []
    page.on("download", lambda download: events.append(download))
    page.on("pageerror", lambda _: errors.append(True))
    page.on("request", lambda request: requests.append(request.url.split(":", 1)[0]))
    # WebKit's offline emulation blocks even a new Blob worker. Finish startup
    # before going offline, then prepare every synthetic file without a network.
    check_readiness(page)
    page.context.set_offline(True)
    try:
        check_replaced_action(page)
        status = page.locator("output")
        # Keep a stale action reachable so the test actually attempts every click.
        for change in ("declined", "cancelled", "file-changed", "key-changed", "late-result"):
            page.evaluate("reason => stageDownload(32, reason)", change)
            page.get_by_role("button", name="Download decrypted file").click()
            assert page.evaluate("handoffs") == 0
            assert status.count() == 1 and not status.text_content()
        # Fail before the browser has a URL. Restoring the API must not make
        # the same approval usable for another attempt.
        page.evaluate("""() => {
            stageDownload(32);
            window.originalURL = URL.createObjectURL;
            URL.createObjectURL = () => { throw new Error('test failure'); };
        }""")
        button = page.get_by_role("button", name="Download decrypted file")
        button.click()
        page.evaluate("() => { URL.createObjectURL = originalURL; }")
        assert status.text_content() == FAILED
        button.click()
        page.wait_for_timeout(500)
        assert not events and page.evaluate("handoffs") == 0
        assert not page.locator("a").count() and status.text_content() == FAILED
        print("invalidated approvals and failed requests issued no downloads")

        for number, size in enumerate((0, 4 * 1024 * 1024), 1):
            label = "Prepare 4 MiB file" if size else "Prepare empty file"
            page.get_by_role("button", name=label).click()
            with page.expect_download(timeout=10000) as event:
                button.click()
            button.click()
            page.wait_for_function("() => !document.querySelector('a')", timeout=5000)
            assert status.text_content() == REQUESTED
            assert page.evaluate("handoffs") == len(events) == number
            # Only automation can check the completed file and suggested name.
            assert event.value.suggested_filename == "probe.bin"
            assert event.value.path().read_bytes() == bytes(range(256)) * (size // 256)
            print("offline download matched", size)
        if "--check-targets" in sys.argv:
            check_download_targets(page)
        assert not errors and all(scheme == "blob" for scheme in requests)
    finally:
        page.context.set_offline(False)


def check_download_targets(page):
    """Observe Chromium's forced download path, never the user's Downloads directory."""
    browser_instance = page.context.browser
    if browser_instance.browser_type.name != "chromium":
        sys.exit("--check-targets requires a Chromium browser")
    session = browser_instance.new_browser_cdp_session()
    try:
        for case in ("occupied", "competing", "cancel", "blocked"):
            with TemporaryDirectory() as tmp:
                root = Path(tmp).resolve()
                # Playwright normally assigns a unique ID to every download. Use
                # the suggested name only inside this empty, disposable folder.
                session.send("Browser.setDownloadBehavior", {
                    "behavior": "allow", "downloadPath": str(root), "eventsEnabled": True,
                })
                check_target(page, session, root, case)
    finally:
        session.detach()


def check_target(page, session, root, case):
    target = root / "probe.bin"
    if case == "occupied":
        target.write_bytes(b"occupied")
    if case == "blocked":
        target.mkdir()

    observed = []

    def started(event):
        if case == "competing":
            with target.open("xb") as file:
                file.write(b"competitor")
        if case == "cancel":
            session.send("Browser.cancelDownload", {"guid": event["guid"]})
        observed.append(event["suggestedFilename"])

    session.once("Browser.downloadWillBegin", started)
    page.evaluate("stageDownload(4194304)")
    with page.expect_download(timeout=10000) as event:
        page.get_by_role("button", name="Download decrypted file").click()
    result = event.value.failure()
    page.wait_for_function("() => !document.querySelector('a')", timeout=5000)
    assert observed == [target.name]
    assert page.locator("output").text_content() == REQUESTED
    # Inspect the directory separately. A cancellation can lose a race to completion.
    if case in ("occupied", "competing"):
        assert result is None and target.read_bytes() == bytes(range(256)) * 16384
    elif case == "blocked":
        assert result and target.is_dir() and not list(target.iterdir())
    else:
        assert result == "canceled" and not target.exists()
    assert set(root.iterdir()) == ({target} if case != "cancel" else set())
    print("forced download path", case, result or "completed", "no extra files")


def compare_opfs(page, folder):
    print("picker, directory, share", page.evaluate(
        "() => [typeof showSaveFilePicker, typeof showDirectoryPicker, typeof navigator.share]"
    ))
    print("occupied and competing writers", page.evaluate("""async () => {
        await writeEntry('taken', 'original');
        const target = await entry('taken');
        const writer = await target.createWritable({mode: 'exclusive'});
        let second = 'opened';
        try {
            const competitor = await target.createWritable({mode: 'exclusive'});
            await competitor.abort();
        } catch (e) { second = e.name; }
        await writer.write('replacement');
        const before = await inspectEntry('taken');
        await writer.close();
        return [second, before, await inspectEntry('taken')];
    }"""))

    other = page.context.new_page()
    other.goto(ORIGIN)
    other.evaluate(SETUP, folder)
    assert page.evaluate("inspectEntry('race')") is None
    other.evaluate("writeEntry('race', 'competitor')")
    print("after preflight", page.evaluate("""async () => {
        const handle = await entry('race');
        const existing = await (await handle.getFile()).text();
        const writer = await handle.createWritable({mode: 'exclusive'});
        await writer.write('replacement');
        await writer.close();
        return [existing, await inspectEntry('race')];
    }"""))

    print("move onto occupied name", page.evaluate("""async () => {
        await writeEntry('stage', 'complete');
        await writeEntry('destination', 'original');
        const stage = await entry('stage');
        if (!stage.move) return 'unavailable';
        let outcome = 'moved';
        try { await stage.move(dir, 'destination'); } catch (e) { outcome = e.name; }
        return [outcome, await inspectEntry('stage'), await inspectEntry('destination')];
    }"""))

    for case in ("cancel", "interrupt"):
        other.evaluate("""async name => {
            await writeEntry(name + '-existing', 'original');
            window.pending = [];
            for (const suffix of ['', '-existing']) {
                const stream = await (await entry(name + suffix)).createWritable();
                await stream.write('prefix');
                pending.push(stream);
            }
        }""", case)
        if case == "cancel":
            other.evaluate("Promise.all(pending.map(stream => stream.abort()))")
        else:
            other.close()
        print(case, page.evaluate("""name => Promise.all([
            inspectEntry(name), inspectEntry(name + '-existing')
        ])""", case))

    if page.context.browser.browser_type.name == "chromium":
        session = page.context.new_cdp_session(page)
        session.send("Storage.overrideQuotaForOrigin", {"origin": ORIGIN, "quotaSize": 65536})
        page.evaluate("writeEntry('quota-existing', 'original')")
        for name in ("quota", "quota-existing"):
            outcome = page.evaluate("""async name => {
                const w = await (await entry(name)).createWritable();
                await w.write('prefix');
                try {
                    await w.write(new Uint8Array(1024 * 1024));
                    await w.close();
                    return 'completed';
                } catch (e) { return e.name; }
            }""", name)
            print(name, outcome, repr(page.evaluate("name => inspectEntry(name)", name)))
            assert outcome == "QuotaExceededError"


def check_private_storage(page):
    folder = uuid4().hex
    page.evaluate(SETUP, folder)
    try:
        compare_opfs(page, folder)
    finally:
        page.evaluate("""async folder => {
            const root = await navigator.storage.getDirectory();
            await root.removeEntry(folder, {recursive: true});
        }""", folder)


if __name__ == "__main__":
    fixture = Path(__file__).with_name("download.html")
    with browser({"/": ("text/html", fixture.read_bytes())}) as page:
        check_downloads(page)
        if "--compare-opfs" in sys.argv:
            check_private_storage(page)
