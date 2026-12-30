"""Fresh, disposable browser profile. Fulfil test requests from memory only."""

import os
import sys
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

ORIGIN = "https://probe.invalid"


@contextmanager
def browser(assets=None):
    name = sys.argv[1]
    files = {"/": ("text/html", b'<input type="file">'), **(assets or {})}

    def respond(route):
        if route.request.url.startswith(f"blob:{ORIGIN}/"):
            return route.continue_()
        asset = files.get(route.request.url.removeprefix(ORIGIN))
        if asset:
            route.fulfill(content_type=asset[0], body=asset[1])
        else:
            route.abort()

    with sync_playwright() as pw, TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        chromium = name in ("chrome", "msedge", "chromium")
        engine = pw.chromium if chromium else getattr(pw, name)
        env = None
        if name == "firefox" and sys.platform == "darwin":
            # Firefox looks up shared app data outside -profile on macOS.
            # Precreate these folders so macOS won't give them deny-delete ACLs.
            home = root / "home"
            for folder in ("Library/Application Support", "Documents", "Downloads"):
                (home / folder).mkdir(parents=True)
            env = {**os.environ, "HOME": str(home), "CFFIXED_USER_HOME": str(home)}
        context = engine.launch_persistent_context(
            root / "profile",
            channel=name if name in ("chrome", "msedge") else None,
            env=env,
            downloads_path=root / "downloads",
            accept_downloads=True,
            timeout=15000,
        )
        try:
            print(name, context.browser.version)
            context.route("**/*", respond)
            page = context.pages[0]
            page.goto(ORIGIN)
            yield page
        finally:
            context.close()
