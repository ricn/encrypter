"""Unit and loopback tests for the live HTTPS guest reader verifier."""
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import shutil
import ssl
import subprocess
import sys
from tempfile import TemporaryDirectory
import threading
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import build  # noqa: E402
import check_live  # noqa: E402
from deployment import inventory  # noqa: E402


def make_staged_bundle(root: Path, *, kind: str = "guest-candidate", headers_override: bytes | None = None):
    """Create a synthetic staged bundle matching deployment.stage() layout."""
    html = (
        "<!doctype html>\n"
        '<html lang="en" data-reader="guest-v1-test"><meta charset="utf-8">'
        "<title>Guest reader</title><main>Synthetic reader</main></html>\n"
    ).encode("utf-8")
    policy = "default-src 'none'; base-uri 'none'; form-action 'none'"
    assets = build.assets(html.decode("utf-8"), policy, "guest-v1-test", camera=(kind != "hold"))
    headers = headers_override if headers_override is not None else (
        "/*\n" + "".join(f"  {line}\n" for line in assets["headers.txt"].decode().splitlines())
    ).encode("utf-8")
    config = {
        "name": "mooseoft-guest-reader",
        "compatibility_date": "2026-11-21",
        "workers_dev": False,
        "preview_urls": False,
        "observability": {"enabled": False},
        "assets": {"directory": "./site", "not_found_handling": "none"},
    }
    prov = {
        "kind": kind,
        "python": sys.version.split()[0],
        "base_commit": "0" * 40,
        "source_sha256": "1" * 64,
    }
    files = {
        "site/index.html": assets["index.html"],
        "site/_headers": headers,
        "wrangler.json": (json.dumps(config, sort_keys=True, indent=2) + "\n").encode("utf-8"),
        "provenance.json": (json.dumps(prov, sort_keys=True, indent=2) + "\n").encode("utf-8"),
    }
    files["SHA256SUMS"] = inventory(files)
    root.mkdir(parents=True, exist_ok=False)
    (root / "site").mkdir()
    for name, data in files.items():
        (root / name).write_bytes(data)
    return sha256(files["SHA256SUMS"]).hexdigest()


class LoopbackServer:
    """Configurable loopback HTTP/HTTPS server for verifier tests."""

    def __init__(self, *, get_root=None, get_other=None, post_root=None, ssl_context=None):
        self.get_root = get_root
        self.get_other = get_other
        self.post_root = post_root
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_args):
                pass

            def _send(self, status, headers, body):
                self.send_response(status)
                for name, value in headers:
                    self.send_header(name, value)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                if self.path == "/" and outer.get_root is not None:
                    status, headers, body = outer.get_root()
                elif outer.get_other is not None:
                    status, headers, body = outer.get_other(self.path)
                else:
                    status, headers, body = 404, [("Content-Type", "text/plain")], b"Not Found"
                self._send(status, headers, body)

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                if length > 0:
                    self.rfile.read(length)
                if self.path == "/" and outer.post_root is not None:
                    status, headers, body = outer.post_root()
                else:
                    status, headers, body = 405, [("Content-Type", "text/plain")], b"Method Not Allowed"
                self._send(status, headers, body)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        if ssl_context is not None:
            self.server.socket = ssl_context.wrap_socket(self.server.socket, server_side=True)
        self.port = self.server.server_port
        self.scheme = "https" if ssl_context is not None else "http"
        self.url = f"{self.scheme}://127.0.0.1:{self.port}/"
        self._thread = threading.Thread(
            target=self.server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
        )

    def __enter__(self):
        self._thread.start()
        return self

    def __exit__(self, *_exc):
        self.server.shutdown()
        self.server.server_close()
        self._thread.join(timeout=5)


def healthy_root(expectation, *, overrides=None, omit=(), extra=(), body=None, status=200,
                 content_type="text/html; charset=utf-8"):
    omit_lower = {name.lower() for name in omit}
    override_lower = {name.lower(): value for name, value in (overrides or {}).items()}
    headers = [("Content-Type", content_type)]
    for name, value in expectation.headers.items():
        if name.lower() in omit_lower:
            continue
        headers.append((name, override_lower.get(name.lower(), value)))
    headers.extend(extra)
    return status, headers, expectation.index_bytes if body is None else body


class BundleValidationTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)

    def test_load_real_hold_bundle_and_verify_sha256(self):
        bundle = self.tmp / "hold"
        result = subprocess.run(
            [sys.executable, "-B", build.__file__, "--stage", bundle, "--hold"],
            capture_output=True, text=True, check=True,
        )
        digest = result.stdout.strip()
        exp = check_live.load_bundle(bundle, expected_sha256=digest)
        self.assertEqual(exp.kind, "hold")
        self.assertEqual(exp.inventory_sha256, digest)
        self.assertEqual(exp.headers["X-Mooseoft-Reader"], "hold-v1")
        # Also works without explicit --sha256 while still verifying internal SHA256SUMS.
        exp2 = check_live.load_bundle(bundle)
        self.assertEqual(exp2.index_sha256, exp.index_sha256)

    def test_load_preview_bundle(self):
        bundle = self.tmp / "preview"
        bundle.mkdir()
        out = build.hold()
        for name, data in out.items():
            (bundle / name).write_bytes(data)
        exp = check_live.load_bundle(bundle)
        self.assertEqual(exp.kind, "preview")
        self.assertEqual(exp.headers["X-Mooseoft-Reader"], "hold-v1")

    def test_reject_wrong_sha256_or_tampered_file(self):
        bundle = self.tmp / "staged"
        digest = make_staged_bundle(bundle)
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle, expected_sha256="0" * 64)
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle, expected_sha256="not-hex")
        page = bundle / "site/index.html"
        page.write_bytes(page.read_bytes() + b" ")
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle)
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle, expected_sha256=digest)

    def test_reject_malformed_provenance_and_headers(self):
        bundle = self.tmp / "bad-headers"
        make_staged_bundle(bundle, headers_override=b"Cache-Control: no-store\n")
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle)

        bundle_dup = self.tmp / "dup-headers"
        raw = (
            b"/*\n"
            b"  Content-Security-Policy: default-src 'none'\n"
            b"  content-security-policy: default-src 'none'\n"
        )
        make_staged_bundle(bundle_dup, headers_override=raw)
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle_dup)

        bundle_prov = self.tmp / "bad-prov"
        make_staged_bundle(bundle_prov)
        prov_path = bundle_prov / "provenance.json"
        prov_path.write_text(json.dumps({"kind": "unknown"}) + "\n", encoding="utf-8")
        # Recompute SHA256SUMS so inventory matches, isolating provenance validation.
        files = {
            "provenance.json": prov_path.read_bytes(),
            "wrangler.json": (bundle_prov / "wrangler.json").read_bytes(),
            "site/index.html": (bundle_prov / "site/index.html").read_bytes(),
            "site/_headers": (bundle_prov / "site/_headers").read_bytes(),
        }
        (bundle_prov / "SHA256SUMS").write_bytes(inventory(files))
        with self.assertRaises(ValueError):
            check_live.load_bundle(bundle_prov)

    def test_url_validation(self):
        with self.assertRaises(ValueError):
            check_live.normalize_origin("https://open.mooseoft.com/beta/", allowed_schemes=("https",))
        with self.assertRaises(ValueError):
            check_live.normalize_origin("https://open.mooseoft.com/?a=1", allowed_schemes=("https",))
        with self.assertRaises(ValueError):
            check_live.normalize_origin("https://open.mooseoft.com/#frag", allowed_schemes=("https",))
        with self.assertRaises(ValueError):
            check_live.normalize_origin("http://open.mooseoft.com/", allowed_schemes=("https",),
                                        allow_loopback_http=True)
        self.assertEqual(
            check_live.normalize_origin("https://open.mooseoft.com", allowed_schemes=("https",))[3],
            "https://open.mooseoft.com/",
        )
        self.assertEqual(
            check_live.normalize_origin("https://open.mooseoft.com:443/", allowed_schemes=("https",))[3],
            "https://open.mooseoft.com/",
        )


class LoopbackVerificationTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.bundle = self.tmp / "bundle"
        self.digest = make_staged_bundle(self.bundle)
        self.expectation = check_live.load_bundle(self.bundle, expected_sha256=self.digest)

    def test_full_pass_with_http_redirect_and_cli(self):
        with LoopbackServer(get_root=lambda: healthy_root(self.expectation)) as app:
            redirect_stub = (
                b"<html><head><title>301 Moved Permanently</title></head>"
                b"<body><h1>301 Moved Permanently</h1></body></html>"
            )
            with LoopbackServer(
                get_root=lambda: (301, [("Location", app.url), ("Content-Type", "text/html")], redirect_stub)
            ) as http_srv:
                report = check_live.check_live(
                    self.bundle,
                    https_url=app.url,
                    http_url=http_srv.url,
                    expected_sha256=self.digest,
                    allow_insecure_loopback=True,
                )
                self.assertEqual(report["index_sha256"], self.expectation.index_sha256)
                self.assertTrue(report["http_redirect_checked"])
                self.assertEqual(report["post_status"], 405)

                cli = subprocess.run(
                    [
                        sys.executable, "-B", str(HERE / "check_live.py"),
                        str(self.bundle),
                        "--https-url", app.url,
                        "--http-url", http_srv.url,
                        "--sha256", self.digest,
                        "--allow-insecure-loopback",
                    ],
                    capture_output=True, text=True,
                )
                self.assertEqual(cli.returncode, 0, cli.stderr)
                self.assertIn(self.expectation.index_sha256, cli.stdout)

    def test_pass_with_skip_http_redirect(self):
        with LoopbackServer(get_root=lambda: healthy_root(self.expectation)) as app:
            report = check_live.check_live(
                self.bundle,
                https_url=app.url,
                skip_http_redirect=True,
                expected_sha256=self.digest,
                allow_insecure_loopback=True,
            )
            self.assertFalse(report["http_redirect_checked"])

    def test_real_tls_loopback_pass(self):
        if shutil.which("openssl") is None:
            self.skipTest("openssl not installed")
        cert, key = self.tmp / "cert.pem", self.tmp / "key.pem"
        subprocess.run(
            [
                "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
                "-keyout", str(key), "-out", str(cert),
            ],
            check=True, stderr=subprocess.DEVNULL, timeout=15,
        )
        server_ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        server_ctx.load_cert_chain(certfile=str(cert), keyfile=str(key))
        with LoopbackServer(
            get_root=lambda: healthy_root(self.expectation),
            ssl_context=server_ctx,
        ) as https_srv:
            with LoopbackServer(
                get_root=lambda: (301, [("Location", https_srv.url)], b"")
            ) as http_srv:
                report = check_live.check_live(
                    self.bundle,
                    https_url=https_srv.url,
                    http_url=http_srv.url,
                    expected_sha256=self.digest,
                    ca_file=cert,
                )
                self.assertEqual(report["index_sha256"], self.expectation.index_sha256)
                self.assertTrue(report["http_redirect_checked"])

    def test_digest_mismatch_fails(self):
        tampered = self.expectation.index_bytes.replace(b"Synthetic reader", b"Tampered reader!")
        with LoopbackServer(get_root=lambda: healthy_root(self.expectation, body=tampered)) as app:
            with self.assertRaises(check_live.VerificationError) as ctx:
                check_live.check_live(
                    self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                )
            self.assertIn("SHA-256", str(ctx.exception))

    def test_wrong_content_type_and_encoding_fail(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(
                self.expectation, content_type="text/plain", extra=[("Content-Encoding", "gzip")]
            )
        ) as app:
            with self.assertRaises(check_live.VerificationError) as ctx:
                check_live.check_live(
                    self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                )
            text = str(ctx.exception)
            self.assertIn("Content-Type", text)
            self.assertIn("Content-Encoding", text)

    def test_missing_or_mismatched_security_header_fails(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(
                self.expectation,
                omit=("Content-Security-Policy",),
                overrides={"X-Frame-Options": "SAMEORIGIN"},
            )
        ) as app:
            with self.assertRaises(check_live.VerificationError) as ctx:
                check_live.check_live(
                    self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                )
            text = str(ctx.exception)
            self.assertIn("Content-Security-Policy", text)
            self.assertIn("X-Frame-Options", text)

    def test_duplicate_security_header_fails(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(
                self.expectation, extra=[("Cache-Control", "public, max-age=60")]
            )
        ) as app:
            with self.assertRaises(check_live.VerificationError) as ctx:
                check_live.check_live(
                    self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                )
            self.assertIn("Cache-Control", str(ctx.exception))

    def test_forbidden_telemetry_and_cookie_headers_fail(self):
        for name, value in (
            ("NEL", '{"report_to":"cf-nel","max_age":604800}'),
            ("Report-To", '{"group":"cf-nel","endpoints":[]}'),
            ("Reporting-Endpoints", 'default="https://example.invalid/r"'),
            ("Set-Cookie", "sid=abc; Secure; HttpOnly"),
            ("nel", '{"max_age":60}'),
            ("Link", "<https://example.invalid>; rel=preconnect"),
            ("Refresh", "0; url=https://example.invalid/"),
        ):
            with self.subTest(header=name):
                with LoopbackServer(
                    get_root=lambda n=name, v=value: healthy_root(self.expectation, extra=[(n, v)])
                ) as app:
                    with self.assertRaises(check_live.VerificationError) as ctx:
                        check_live.check_live(
                            self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                        )
                    self.assertIn(name.lower(), str(ctx.exception).lower())

    def test_exposed_headers_and_unknown_subpaths_fail(self):
        for exposed in ("/_headers", "/wrangler.json", "/provenance.json", "/SHA256SUMS", "/unknown",
                        "/nonexistent/subpath"):
            with self.subTest(path=exposed):
                def other(path, target=exposed):
                    if path == target:
                        return 200, [("Content-Type", "text/plain")], b"leaked"
                    return 404, [("Content-Type", "text/plain")], b"Not Found"

                with LoopbackServer(
                    get_root=lambda: healthy_root(self.expectation),
                    get_other=other,
                ) as app:
                    with self.assertRaises(check_live.VerificationError) as ctx:
                        check_live.check_live(
                            self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                        )
                    self.assertIn(exposed, str(ctx.exception))

    def test_bad_post_status_fails(self):
        for bad_status in (200, 404, 500):
            with self.subTest(post_status=bad_status):
                with LoopbackServer(
                    get_root=lambda: healthy_root(self.expectation),
                    post_root=lambda s=bad_status: (s, [("Content-Type", "text/plain")], b"unexpected"),
                ) as app:
                    with self.assertRaises(check_live.VerificationError) as ctx:
                        check_live.check_live(
                            self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                        )
                    text = str(ctx.exception)
                    self.assertIn("POST ", text)
                    self.assertIn("expected status 405", text)

    def test_lowercase_http2_header_names_and_real_hold_bundle_pass(self):
        hold_bundle = self.tmp / "real-hold"
        result = subprocess.run(
            [sys.executable, "-B", build.__file__, "--stage", hold_bundle, "--hold"],
            capture_output=True, text=True, check=True,
        )
        hold_digest = result.stdout.strip()
        hold_exp = check_live.load_bundle(hold_bundle, expected_sha256=hold_digest)

        def lowercase_root():
            status, headers, body = healthy_root(hold_exp)
            return status, [(k.lower(), v) for k, v in headers], body

        with LoopbackServer(get_root=lowercase_root) as app:
            report = check_live.check_live(
                hold_bundle,
                https_url=app.url,
                skip_http_redirect=True,
                expected_sha256=hold_digest,
                allow_insecure_loopback=True,
            )
            self.assertEqual(report["kind"], "hold")
            self.assertEqual(report["index_sha256"], hold_exp.index_sha256)

    def test_forbidden_headers_on_404_and_405_and_leaked_body_fail(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(self.expectation),
            get_other=lambda path: (
                404,
                [("Set-Cookie", "leak=1")] if path == "/_headers" else [],
                b"X-Mooseoft-Reader: guest-v1-test\n" if path == "/_headers" else b"Not Found",
            ),
            post_root=lambda: (405, [("NEL", '{"max_age":60}')], b"Method Not Allowed"),
        ) as app:
            with self.assertRaises(check_live.VerificationError) as ctx:
                check_live.check_live(
                    self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                )
            text = str(ctx.exception)
            self.assertIn("Set-Cookie", text)
            self.assertIn("leaked", text)
            self.assertIn("NEL", text)

    def test_non_200_https_root_and_missing_http_url_for_custom_port_fail(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(self.expectation, status=503)
        ) as app:
            with self.assertRaises(check_live.VerificationError) as ctx:
                check_live.check_live(
                    self.bundle, https_url=app.url, skip_http_redirect=True, allow_insecure_loopback=True
                )
            self.assertIn("expected status 200, got 503", str(ctx.exception))

            with self.assertRaises(ValueError):
                check_live.check_live(
                    self.bundle, https_url=app.url, allow_insecure_loopback=True
                )

    def test_missing_http_redirect_fails(self):
        with LoopbackServer(get_root=lambda: healthy_root(self.expectation)) as app:
            # Plain HTTP returns 200 with reader body instead of 301 redirect.
            with LoopbackServer(get_root=lambda: healthy_root(self.expectation)) as http_srv:
                with self.assertRaises(check_live.VerificationError) as ctx:
                    check_live.check_live(
                        self.bundle,
                        https_url=app.url,
                        http_url=http_srv.url,
                        allow_insecure_loopback=True,
                    )
                text = str(ctx.exception)
                self.assertIn("301", text)
                self.assertIn("reader", text.lower())

    def test_http_302_or_wrong_location_or_body_leak_fails(self):
        with LoopbackServer(get_root=lambda: healthy_root(self.expectation)) as app:
            # 302 instead of 301
            with LoopbackServer(
                get_root=lambda: (302, [("Location", app.url)], b"")
            ) as http_302:
                with self.assertRaises(check_live.VerificationError) as ctx:
                    check_live.check_live(
                        self.bundle, https_url=app.url, http_url=http_302.url, allow_insecure_loopback=True
                    )
                self.assertIn("301", str(ctx.exception))

            # 301 to wrong location
            with LoopbackServer(
                get_root=lambda: (301, [("Location", "https://wrong.example/")], b"")
            ) as http_wrong_loc:
                with self.assertRaises(check_live.VerificationError) as ctx:
                    check_live.check_live(
                        self.bundle, https_url=app.url, http_url=http_wrong_loc.url, allow_insecure_loopback=True
                    )
                self.assertIn("Location", str(ctx.exception))

            # 301 that leaks reader body and X-Mooseoft-Reader header
            with LoopbackServer(
                get_root=lambda: (
                    301,
                    [("Location", app.url), ("X-Mooseoft-Reader", "guest-v1-test")],
                    self.expectation.index_bytes,
                )
            ) as http_leak:
                with self.assertRaises(check_live.VerificationError) as ctx:
                    check_live.check_live(
                        self.bundle, https_url=app.url, http_url=http_leak.url, allow_insecure_loopback=True
                    )
                text = str(ctx.exception)
                self.assertIn("X-Mooseoft-Reader", text)
                self.assertIn("reader body", text.lower())

            # 301 that emits forbidden NEL header
            with LoopbackServer(
                get_root=lambda: (301, [("Location", app.url), ("NEL", '{"max_age":60}')], b"")
            ) as http_nel:
                with self.assertRaises(check_live.VerificationError) as ctx:
                    check_live.check_live(
                        self.bundle, https_url=app.url, http_url=http_nel.url, allow_insecure_loopback=True
                    )
                self.assertIn("NEL", str(ctx.exception))

    def test_cli_returns_nonzero_on_failure_and_bad_args(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(self.expectation, omit=("Referrer-Policy",))
        ) as app:
            cli = subprocess.run(
                [
                    sys.executable, "-B", str(HERE / "check_live.py"),
                    str(self.bundle),
                    "--https-url", app.url,
                    "--skip-http-redirect",
                    "--allow-insecure-loopback",
                ],
                capture_output=True, text=True,
            )
            self.assertEqual(cli.returncode, 1)
            self.assertIn("Referrer-Policy", cli.stderr)

        conflict = subprocess.run(
            [
                sys.executable, "-B", str(HERE / "check_live.py"),
                str(self.bundle),
                "--http-url", "http://127.0.0.1:8080/",
                "--skip-http-redirect",
            ],
            capture_output=True, text=True,
        )
        self.assertNotEqual(conflict.returncode, 0)


if __name__ == "__main__":
    unittest.main()
