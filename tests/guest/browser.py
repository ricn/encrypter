"""Fresh, disposable browser profile. Fulfil test requests from memory only."""

import json
import os
import sys
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

ORIGIN = "https://probe.invalid"


@contextmanager
def browser(assets=None, *, name=None, local_https=False, tab_zoom=False, fake_video=None,
            native_downloads=None):
    name = name or sys.argv[1]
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
        channel = name if name in ("chrome", "msedge") else None
        args = []
        if fake_video is not None:
            if not chromium or tab_zoom or not fake_video.is_file():
                raise ValueError("A local virtual camera fixture requires Chromium")
            args = ["--use-fake-device-for-media-stream",
                    f"--use-file-for-fake-video-capture={fake_video.resolve()}"]
        if tab_zoom:
            if name != "chromium":
                raise ValueError("Tab zoom requires Playwright's full Chromium build")
            # Only the explicit zoom test uses a temporary extension. It has
            # no host permissions or content scripts. The reader is unchanged.
            channel = "chromium"
            extension = root / "zoom"
            extension.mkdir()
            (extension / "manifest.json").write_text(
                '{"name":"Test zoom","version":"1","manifest_version":3,'
                '"background":{"service_worker":"worker.js"}}')
            (extension / "worker.js").write_text("chrome.runtime.onInstalled.addListener(() => {});")
            args = [f"--disable-extensions-except={extension}", f"--load-extension={extension}"]
        env = None
        if native_downloads is not None:
            if not chromium or not native_downloads.is_dir() or not native_downloads.is_absolute():
                raise ValueError("Use a disposable Chromium download folder")
            # Use Chromium's own destination logic instead of Playwright's UUID names.
            prefs = root / "profile/Default/Preferences"
            prefs.parent.mkdir(parents=True)
            prefs.write_text(json.dumps({"download": {
                "default_directory": str(native_downloads), "directory_upgrade": True,
                "prompt_for_download": False,
            }}))
        if (name == "firefox" and sys.platform == "darwin") or native_downloads is not None:
            # Firefox looks up shared app data outside -profile on macOS.
            # Precreate these folders so macOS won't give them deny-delete ACLs.
            home = root / "home"
            for folder in ("Library/Application Support", "Documents", "Downloads"):
                (home / folder).mkdir(parents=True)
            env = {**os.environ, "HOME": str(home), "CFFIXED_USER_HOME": str(home)}
        context = engine.launch_persistent_context(
            root / "profile",
            channel=channel,
            args=args,
            executable_path=os.environ.get("MOOSEOFT_TEST_EDGE") if name == "msedge" else None,
            ignore_https_errors=local_https,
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
            # The native interruption trial closes its own browser during a write.
            if context.browser.is_connected():
                context.close()
