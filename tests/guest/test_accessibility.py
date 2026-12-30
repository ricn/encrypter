"""Keyboard operation and accessible names on the offline candidate page."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory

from playwright.sync_api import expect

from browser import browser
from test_reader import enter_key, start_offline
from test_candidate import credential
from test_vectors import CORPUS, INDEX_SHA256
import read_vectors as reader


def focus(page, name):
    # WebKit can deliver focus before scrolling the field into view.
    page.wait_for_function("""id => {
        const element = document.getElementById(id);
        if (document.activeElement !== element) return false;
        const bounds = element.getBoundingClientRect();
        const style = getComputedStyle(element);
        // Layout uses fractional CSS pixels but scrolling rounds to device pixels.
        return bounds.left >= -1 && bounds.right <= innerWidth + 1 &&
            bounds.top >= -1 && bounds.bottom <= innerHeight + 1 &&
            style.outlineStyle !== "none" && parseFloat(style.outlineWidth) >= 2;
    }""", arg=name)


def fits(page):
    assert page.evaluate("""() => {
        const elements = document.querySelectorAll("header, main, section, .step, #drop, .actions, button, dl, dd");
        return document.documentElement.scrollWidth <= innerWidth &&
            [...elements].every(element => element.scrollWidth <= element.clientWidth + 1);
    }"""), "content clipped or requires horizontal scrolling"


def zoom_tab(page):
    context = page.context
    worker = context.service_workers[0] if context.service_workers else context.wait_for_event("serviceworker")
    page.set_viewport_size({"width": 640, "height": 880})
    assert page.evaluate("innerWidth") == 640
    level = worker.evaluate("""async () => {
        const [tab] = await chrome.tabs.query({active:true});
        await chrome.tabs.setZoom(tab.id, 2);
        return chrome.tabs.getZoom(tab.id);
    }""")
    assert level == 2
    page.wait_for_function("() => innerWidth === 320 && innerHeight === 440")


def exercise(page, attachment, key, wrong, zoom):
    requests, downloads, errors = start_offline(page)
    # A 640 px wide viewport at 200% zoom has 320 CSS pixels for layout.
    if zoom:
        zoom_tab(page)
    else:
        page.set_viewport_size({"width": 320, "height": 440})
    status = page.get_by_role("status")
    field = page.get_by_label("Guest key", exact=True)
    keyboard = page.keyboard
    # macOS WebKit uses Option-Tab to include buttons in keyboard navigation.
    mac_webkit = sys.platform == "darwin" and page.context.browser.browser_type.name == "webkit"
    tab = "Alt+Tab" if mac_webkit else "Tab"

    def choose_attachment():
        # Arm Playwright's native chooser interception before checking focus.
        with page.expect_file_chooser() as picker:
            focus(page, "choose")
            keyboard.press("Enter")
        picker.value.set_files(attachment)
        focus(page, "key")

    def tab_to_clear():
        keyboard.press(tab)
        if page.locator("#scan").is_visible():
            focus(page, "scan")
            keyboard.press(tab)
        focus(page, "clear")

    assert status.get_attribute("aria-atomic") == "true"
    fits(page)
    keyboard.press(tab)
    choose_attachment()
    expect(field).to_have_accessible_description(re.compile(".*" + re.escape(attachment.name) + ".*MG1-"))
    fits(page)
    enter_key(field, wrong)
    keyboard.press("Enter")
    status.filter(has_text="Check the guest key").wait_for()
    focus(page, "key")
    expect(status).to_be_in_viewport(ratio=0.99)
    assert field.get_attribute("aria-invalid") == "true"
    expect(field).to_have_accessible_description(re.compile("Check the guest key"))
    assert not field.input_value() and not downloads
    # Test text enlargement while the long, unbroken outer name is visible.
    page.evaluate("document.documentElement.style.fontSize = '200%'")
    fits(page)
    page.evaluate("document.documentElement.style.fontSize = ''")
    for cancel in (True, False):
        # Hold the file read during verification. A late read failure after
        # cancellation must leave the empty key field ready for the next try.
        page.evaluate("""() => {
            const slice = File.prototype.slice;
            File.prototype.slice = function() {
                File.prototype.slice = slice;
                return {arrayBuffer: () => new Promise((_, reject) => {
                    window.interrupt = () => { delete window.interrupt; reject(new Error()); };
                })};
            };
        }""")
        enter_key(field, key)
        assert field.get_attribute("aria-invalid") == "false"
        keyboard.press("Enter")
        page.wait_for_function("() => !!window.interrupt")
        focus(page, "cancel")
        if cancel:
            keyboard.press("Enter")
        page.evaluate("window.interrupt()")
        if cancel:
            status.filter(has_text="Review canceled").wait_for()
            focus(page, "key")
        else:
            status.filter(has_text="Couldn’t read this attachment").wait_for()
            expect(page.locator("#choose")).to_have_accessible_description(re.compile("Couldn’t read this attachment"))
            choose_attachment()
        assert not field.input_value() and not downloads
    enter_key(field, key)
    tab_to_clear()
    keyboard.press(tab)
    focus(page, "check")
    keyboard.press("Enter")
    back = page.get_by_role("button", name="Go back")
    back.wait_for()
    focus(page, "back")
    expect(back).to_have_accessible_description(re.compile("Sender identity unconfirmed.*sample.bin.*Signing name"))
    fits(page)
    assert not downloads
    keyboard.press("Enter")
    focus(page, "key")
    assert not field.input_value() and not downloads
    tab_to_clear()
    keyboard.press("Enter")
    assert field.is_hidden()
    choose_attachment()
    enter_key(field, key)
    keyboard.press("Enter")
    back.wait_for()
    focus(page, "back")
    page.evaluate("document.documentElement.style.fontSize = '200%'")
    fits(page)
    keyboard.press(tab)
    focus(page, "download")
    expect(page.locator("#download")).to_have_accessible_description(
        re.compile("unencrypted.*replace an existing file.*partial file"))
    keyboard.press("Shift+" + tab)
    focus(page, "back")
    keyboard.press(tab)
    focus(page, "download")
    with page.expect_download() as event:
        keyboard.press("Enter")
    status.filter(has_text="Download requested").wait_for()
    focus(page, "status")
    assert event.value.suggested_filename == "sample.bin"
    assert event.value.path().read_bytes() == bytes(range(256)) * 256 + b"\0"
    assert len(downloads) == 1 and not requests and not errors
    keyboard.press(tab)
    focus(page, "choose")
    fits(page)


if __name__ == "__main__":
    if not __debug__ or os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Enable assertions and disable Playwright logging")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", choices=("chrome", "msedge", "chromium", "firefox", "webkit"))
    parser.add_argument("--zoom", action="store_true", help="set actual tab zoom to 200% in Chromium")
    args = parser.parse_args()
    if args.zoom and args.browser != "chromium":
        parser.error("--zoom requires chromium")
    raw = (CORPUS / "vectors.json").read_bytes()
    assert sha256(raw).hexdigest() == INDEX_SHA256
    salt = bytes.fromhex(json.loads(raw)["salt"])
    with TemporaryDirectory() as tmp, browser(name=args.browser, tab_zoom=args.zoom) as page:
        path = Path(tmp) / ("Copy-" + "A" * 80 + ".mguest")
        path.write_bytes((CORPUS / "required-company.mguest").read_bytes())
        correct, wrong = (credential(reader.seed(salt, "guest/" + case), compact=False).decode("ascii")
                          for case in ("required-company", "guest-only"))
        exercise(page, path, correct, wrong, args.zoom)
        print("Keyboard, review, error recovery, reflow and approved download passed")
