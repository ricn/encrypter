"""Rehearse a static reader cutover and recovery on disposable loopback HTTPS."""
import argparse
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import ssl
import subprocess
from tempfile import TemporaryDirectory
import time

from browser import browser
from test_candidate import credential
from test_privacy import Audit
from test_vectors import CORPUS
import read_vectors
from deployment import verify  # test_privacy imports the local reader


def check_response(port, tls, site):
    def request(method, path, status):
        connection = http.client.HTTPSConnection("127.0.0.1", port, context=tls, timeout=5)
        try:
            connection.request(method, path)
            response = connection.getresponse()
            assert response.status == status, (method, path, response.status)
            return response.headers, response.read(len(site["index.html"]) + 1)
        finally:
            connection.close()

    headers, body = request("GET", "/", 200)
    assert body == site["index.html"] and headers.get_content_type() == "text/html"
    for line in site["_headers"].decode().splitlines()[1:]:
        name, value = line.strip().split(": ", 1)
        assert headers.get_all(name) == [value], name
    for name in ("Set-Cookie", "Report-To", "Reporting-Endpoints", "NEL", "Link", "Refresh"):
        assert not headers.get_all(name), name
    for path in ("/_headers", "/wrangler.json", "/provenance.json", "/SHA256SUMS", "/unknown"):
        request("GET", path, 404)
    request("POST", "/", 405)


@contextmanager
def local_site(bundle, digest, port):
    # Wrangler creates its own state next to the config. Run from a checked
    # temporary copy, with no inherited login, account, environment or routes.
    site = verify(bundle, digest)
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        stage = folder / "release"
        shutil.copytree(bundle, stage, symlinks=True)
        verify(stage, digest)
        env = {"PATH": os.environ["PATH"], "HOME": tmp, "XDG_CONFIG_HOME": tmp,
               "WRANGLER_SEND_METRICS": "false", "WRANGLER_HIDE_BANNER": "true",
               "WRANGLER_CHECK_FOR_UPDATE": "false"}
        version = subprocess.check_output(["wrangler", "--version"], env=env, cwd=stage, text=True)
        assert version.strip() == "4.177.0", "Use the pinned Wrangler release"
        cert, key = folder / "cert.pem", folder / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                        "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
                        "-keyout", key, "-out", cert], check=True, stderr=subprocess.DEVNULL, timeout=15)
        tls = ssl.create_default_context(cafile=str(cert))
        subprocess.run(["wrangler", "deploy", "--dry-run", "--no-autoconfig", "--config",
                        "wrangler.json", "--outdir", folder / "dry"], cwd=stage, env=env,
                       check=True, timeout=30, stdout=subprocess.DEVNULL)
        command = ["wrangler", "dev", "--local", "--config", "wrangler.json", "--ip", "127.0.0.1",
                   "--port", str(port), "--inspector-port", "0", "--local-protocol", "https",
                   "--https-cert-path", cert, "--https-key-path", key, "--no-live-reload",
                   "--log-level", "none"]
        process = subprocess.Popen(command, cwd=stage, env=env, start_new_session=True,
                                   stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
        try:
            deadline = time.monotonic() + 30
            while process.poll() is None and time.monotonic() < deadline:
                try:
                    check_response(port, tls, site)
                    break
                except ConnectionRefusedError:
                    time.sleep(0.1)
            else:
                raise RuntimeError("Wrangler did not start")
            yield f"https://127.0.0.1:{port}/"
        finally:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=10)


def rehearsal(args):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    reader = args.reader, args.reader_digest, port
    fallback = args.hold, args.hold_digest, port
    with local_site(*reader):
        print("Reader bytes, headers and private file exclusions passed")
    with local_site(*fallback) as url, browser(name=args.browser, local_https=True) as page:
        page.route(url, lambda route: route.continue_())
        page.goto(url)
        assert "unavailable" in page.locator("h1").inner_text()
        assert not page.locator("script,input,textarea,button,form").count() and not page.workers
        print("Fallback on the same origin has no processing controls")

    # Restore the retained bytes on the same address. Stop the actual server
    # before the synthetic encrypted file or key is introduced.
    with browser(name=args.browser, local_https=True) as page:
        with local_site(*reader) as url:
            audit = Audit(page, url)
            audit.ready(page.goto(url))
        if args.browser != "webkit":
            page.context.set_offline(True)
        salt = bytes.fromhex(json.loads((CORPUS / "vectors.json").read_bytes())["salt"])
        key = credential(read_vectors.seed(salt, "guest/required-company"), False)
        pair = CORPUS / "required-company.mguest", key.decode("ascii")
        audit.choose(pair)
        audit.review(pair)
        audit.download(65537)
        print("Restored reader approved an exact offline download with zero processing requests")


if __name__ == "__main__":
    if not __debug__ or os.environ.get("DEBUG") or os.environ.get("PWDEBUG"):
        raise SystemExit("Enable assertions and disable Playwright logging")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", choices=("chrome", "firefox", "webkit", "chromium", "msedge"))
    for name in ("reader", "hold"):
        parser.add_argument(name, type=Path)
        parser.add_argument(name + "_digest")
    rehearsal(parser.parse_args())
