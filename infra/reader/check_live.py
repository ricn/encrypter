"""Verify a live HTTPS guest reader origin against a staged bundle."""
import argparse
from dataclasses import dataclass
from hashlib import sha256
import http.client
import json
from pathlib import Path
import re
import ssl
import sys
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from deployment import PRIVATE, SITE, inventory, read_exact, verify  # noqa: E402

DEFAULT_HTTPS_URL = "https://open.mooseoft.com/"
USER_AGENT = "Mooseoft-Live-Check/1.0"
MAX_RESPONSE_BYTES = 5 * 1024 * 1024
MAX_CONTROL_BODY_BYTES = 64 * 1024
MAX_REDIRECT_BODY_BYTES = 4096
SHA256_HEX_RE = re.compile(r"^[0-9a-f]{64}$")
LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost"})

FORBIDDEN_HEADERS = (
    "NEL",
    "Report-To",
    "Reporting-Endpoints",
    "Set-Cookie",
    "Link",
    "Refresh",
)

NOT_FOUND_PATHS = (
    "/_headers",
    "/wrangler.json",
    "/provenance.json",
    "/SHA256SUMS",
    "/unknown",
    "/nonexistent/subpath",
)

REQUIRED_SECURITY_HEADERS = (
    "Content-Security-Policy",
    "Permissions-Policy",
    "X-Mooseoft-Reader",
    "Referrer-Policy",
    "Cross-Origin-Resource-Policy",
    "Cache-Control",
    "X-Content-Type-Options",
    "X-Frame-Options",
    "X-Robots-Tag",
)

READER_BODY_MARKERS = (
    b"data-reader",
    b"<script",
    b"<input",
    b"embeddedWasm",
    b"Mooseoft Encrypter",
    b"Guest reader",
    b"Guest reader unavailable",
)


class VerificationError(Exception):
    """Raised when one or more live origin verification checks fail."""

    def __init__(self, failures: list[str]):
        self.failures = list(failures)
        super().__init__("\n".join(self.failures))


@dataclass(frozen=True)
class BundleExpectation:
    kind: str
    index_bytes: bytes
    index_sha256: str
    inventory_sha256: str
    headers: dict[str, str]
    provenance: dict | None


def parse_headers_file(raw: bytes, *, cloudflare_format: bool) -> dict[str, str]:
    """Parse site/_headers (Cloudflare rule format) or headers.txt into a strict mapping."""
    try:
        lines = raw.decode("utf-8").splitlines()
    except UnicodeDecodeError as error:
        raise ValueError("Header policy file is not valid UTF-8") from error
    if not lines:
        raise ValueError("Header policy file is empty")
    if cloudflare_format:
        if lines[0] != "/*":
            raise ValueError("Cloudflare _headers must begin with '/*'")
        rule_lines = lines[1:]
        if not rule_lines:
            raise ValueError("Cloudflare _headers contains no header rules")
    else:
        rule_lines = lines

    parsed: dict[str, str] = {}
    seen_lower: set[str] = set()
    for line in rule_lines:
        if cloudflare_format:
            if not line.startswith("  "):
                raise ValueError(f"Malformed Cloudflare _headers rule line: {line!r}")
            entry = line[2:]
        else:
            entry = line
        if ": " not in entry:
            raise ValueError(f"Malformed header policy entry: {line!r}")
        name, value = entry.split(": ", 1)
        if not name or any(ch.isspace() for ch in name) or not value:
            raise ValueError(f"Invalid header name or value: {line!r}")
        lower = name.lower()
        if lower in seen_lower:
            raise ValueError(f"Duplicate header in policy file: {name}")
        seen_lower.add(lower)
        parsed[name] = value

    missing = [name for name in REQUIRED_SECURITY_HEADERS if name.lower() not in seen_lower]
    if missing:
        raise ValueError(f"Header policy missing required security headers: {', '.join(missing)}")
    return parsed


def load_bundle(bundle: Path, expected_sha256: str | None = None) -> BundleExpectation:
    """Validate a staged bundle (or local preview directory) and extract expected responses."""
    if expected_sha256 is not None and not SHA256_HEX_RE.fullmatch(expected_sha256):
        raise ValueError("Expected SHA-256 must be 64 lowercase hexadecimal characters")
    if bundle.is_symlink() or not bundle.is_dir():
        raise ValueError(f"Bundle directory does not exist or is a symlink: {bundle}")

    site_dir = bundle / "site"
    if site_dir.exists() or site_dir.is_symlink():
        try:
            private = read_exact(bundle, PRIVATE | {"SHA256SUMS"}, directories={"site"})
            site = read_exact(site_dir, SITE)
        except OSError as error:
            raise ValueError("Cannot read staged bundle files") from error
        saved = private.pop("SHA256SUMS")
        current = inventory({**private, **{"site/" + name: data for name, data in site.items()}})
        if saved != current:
            raise ValueError("Staged bundle differs from its SHA256SUMS inventory")
        inventory_sha256 = sha256(current).hexdigest()
        if expected_sha256 is not None:
            verify(bundle, expected_sha256)
        try:
            prov = json.loads(private["provenance.json"].decode("utf-8"))
            wrangler = json.loads(private["wrangler.json"].decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise ValueError("Invalid JSON in staged bundle metadata") from error
        if (
            not isinstance(prov, dict)
            or prov.get("kind") not in ("guest-candidate", "hold")
            or not isinstance(prov.get("base_commit"), str)
            or not prov["base_commit"]
            or not isinstance(prov.get("source_sha256"), str)
            or not prov["source_sha256"]
        ):
            raise ValueError("Invalid or incomplete provenance.json in staged bundle")
        if not isinstance(wrangler, dict) or wrangler.get("assets", {}).get("directory") != "./site":
            raise ValueError("Unexpected wrangler.json assets configuration in staged bundle")
        headers = parse_headers_file(site["_headers"], cloudflare_format=True)
        index_bytes = site["index.html"]
        return BundleExpectation(
            kind=prov["kind"],
            index_bytes=index_bytes,
            index_sha256=sha256(index_bytes).hexdigest(),
            inventory_sha256=inventory_sha256,
            headers=headers,
            provenance=prov,
        )

    headers_txt = bundle / "headers.txt"
    if headers_txt.exists() or headers_txt.is_symlink():
        try:
            files = read_exact(bundle, {"index.html", "headers.txt", "SHA256SUMS"})
        except OSError as error:
            raise ValueError("Cannot read preview bundle files") from error
        saved = files.pop("SHA256SUMS")
        current = inventory(files)
        if saved != current:
            raise ValueError("Preview bundle differs from its SHA256SUMS inventory")
        inventory_sha256 = sha256(current).hexdigest()
        if expected_sha256 is not None and inventory_sha256 != expected_sha256:
            raise ValueError("Preview bundle differs from the expected SHA-256")
        headers = parse_headers_file(files["headers.txt"], cloudflare_format=False)
        index_bytes = files["index.html"]
        return BundleExpectation(
            kind="preview",
            index_bytes=index_bytes,
            index_sha256=sha256(index_bytes).hexdigest(),
            inventory_sha256=inventory_sha256,
            headers=headers,
            provenance=None,
        )

    raise ValueError(f"Unrecognized reader bundle layout at {bundle}")


def _format_netloc(scheme: str, host: str, port: int) -> str:
    bracketed = f"[{host}]" if ":" in host else host
    default_port = 443 if scheme == "https" else 80
    if port == default_port:
        return bracketed
    return f"{bracketed}:{port}"


def normalize_origin(
    url: str, *, allowed_schemes: tuple[str, ...], allow_loopback_http: bool = False
) -> tuple[str, str, int, str]:
    """Validate a bare-root origin URL and return (scheme, host, port, canonical_root_url)."""
    parsed = urlsplit(url)
    scheme = parsed.scheme.lower()
    host = parsed.hostname
    if not host:
        raise ValueError(f"URL is missing a hostname: {url!r}")
    if parsed.username is not None or parsed.password is not None:
        raise ValueError(f"URL must not contain credentials: {url!r}")
    if parsed.path not in ("", "/"):
        raise ValueError(f"Reader origin must be bare root '/': {url!r}")
    if parsed.query or parsed.fragment:
        raise ValueError(f"Reader origin must not contain a query or fragment: {url!r}")

    scheme_ok = scheme in allowed_schemes or (
        allow_loopback_http and scheme == "http" and host.lower() in LOOPBACK_HOSTS
    )
    if not scheme_ok:
        raise ValueError(f"Disallowed URL scheme for {url!r} (expected {', '.join(allowed_schemes)})")

    try:
        port = parsed.port
    except ValueError as error:
        raise ValueError(f"Invalid port in URL: {url!r}") from error
    if port is None:
        port = 443 if scheme == "https" else 80
    canonical = f"{scheme}://{_format_netloc(scheme, host, port)}/"
    return scheme, host, port, canonical


def derive_http_url(https_scheme: str, host: str, https_port: int) -> str:
    if https_scheme == "https" and https_port == 443:
        return f"http://{_format_netloc('http', host, 80)}/"
    raise ValueError(
        "Specify --http-url or --skip-http-redirect when using a non-standard port or HTTP loopback URL"
    )


def _make_ssl_context(ca_file: Path | None) -> ssl.SSLContext:
    context = ssl.create_default_context(cafile=str(ca_file) if ca_file is not None else None)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    return context


def _request(
    scheme: str,
    host: str,
    port: int,
    method: str,
    path: str,
    *,
    ssl_context: ssl.SSLContext | None,
    timeout: float,
    max_bytes: int,
) -> tuple[int, http.client.HTTPMessage, bytes]:
    if scheme == "https":
        conn: http.client.HTTPConnection = http.client.HTTPSConnection(
            host, port, timeout=timeout, context=ssl_context
        )
    else:
        conn = http.client.HTTPConnection(host, port, timeout=timeout)
    headers = {"User-Agent": USER_AGENT, "Accept-Encoding": "identity"}
    body = b"" if method == "POST" else None
    try:
        conn.request(method, path, body=body, headers=headers)
        response = conn.getresponse()
        data = response.read(max_bytes)
        return response.status, response.headers, data
    finally:
        conn.close()


def _check_forbidden_headers(label: str, headers: http.client.HTTPMessage, failures: list[str]) -> None:
    for name in FORBIDDEN_HEADERS:
        values = headers.get_all(name)
        if values:
            failures.append(f"{label}: forbidden header {name} present ({len(values)} value(s))")


def _body_looks_like_reader(body: bytes, expected_index_bytes: bytes) -> bool:
    if body == expected_index_bytes:
        return True
    return any(marker in body for marker in READER_BODY_MARKERS)


def check_live(
    bundle: Path,
    *,
    https_url: str = DEFAULT_HTTPS_URL,
    http_url: str | None = None,
    skip_http_redirect: bool = False,
    expected_sha256: str | None = None,
    ca_file: Path | None = None,
    timeout: float = 15.0,
    allow_insecure_loopback: bool = False,
) -> dict:
    """Verify a deployed HTTPS guest reader origin against a staged bundle directory."""
    if http_url is not None and skip_http_redirect:
        raise ValueError("Cannot combine --http-url with --skip-http-redirect")
    if timeout <= 0:
        raise ValueError("Timeout must be positive")

    expectation = load_bundle(bundle, expected_sha256=expected_sha256)
    https_scheme, https_host, https_port, canonical_https = normalize_origin(
        https_url, allowed_schemes=("https",), allow_loopback_http=allow_insecure_loopback
    )

    resolved_http: tuple[str, str, int, str] | None = None
    if not skip_http_redirect:
        raw_http = http_url if http_url is not None else derive_http_url(https_scheme, https_host, https_port)
        resolved_http = normalize_origin(raw_http, allowed_schemes=("http",))

    ssl_context = _make_ssl_context(ca_file) if https_scheme == "https" else None
    failures: list[str] = []

    # 1. Plain HTTP redirect check
    if resolved_http is not None:
        h_scheme, h_host, h_port, canonical_http = resolved_http
        label = f"GET {canonical_http}"
        try:
            status, headers, body = _request(
                h_scheme,
                h_host,
                h_port,
                "GET",
                "/",
                ssl_context=None,
                timeout=timeout,
                max_bytes=MAX_CONTROL_BODY_BYTES + 1,
            )
        except (OSError, http.client.HTTPException) as error:
            failures.append(f"{label}: connection failed: {error}")
        else:
            if status != 301:
                failures.append(f"{label}: expected HTTP 301 redirect to HTTPS, got {status}")
            locations = headers.get_all("Location")
            if locations != [canonical_https]:
                failures.append(
                    f"{label}: expected Location header {[canonical_https]!r}, got {locations!r}"
                )
            if headers.get_all("X-Mooseoft-Reader"):
                failures.append(f"{label}: unexpected X-Mooseoft-Reader header on HTTP redirect")
            if len(body) > MAX_REDIRECT_BODY_BYTES or _body_looks_like_reader(body, expectation.index_bytes):
                failures.append(
                    f"{label}: plain HTTP response served a reader body or oversized payload ({len(body)} bytes)"
                )
            _check_forbidden_headers(label, headers, failures)

    # 2. HTTPS GET / body & security headers check
    root_label = f"GET {canonical_https}"
    root_limit = max(len(expectation.index_bytes), MAX_RESPONSE_BYTES) + 1
    try:
        status, headers, body = _request(
            https_scheme,
            https_host,
            https_port,
            "GET",
            "/",
            ssl_context=ssl_context,
            timeout=timeout,
            max_bytes=root_limit,
        )
    except (OSError, http.client.HTTPException) as error:
        failures.append(f"{root_label}: connection failed: {error}")
    else:
        if status != 200:
            failures.append(f"{root_label}: expected status 200, got {status}")
        content_type = headers.get_content_type()
        if content_type != "text/html":
            failures.append(f"{root_label}: expected Content-Type text/html, got {content_type!r}")
        encodings = headers.get_all("Content-Encoding")
        if encodings and [enc.strip().lower() for enc in encodings] != ["identity"]:
            failures.append(f"{root_label}: unexpected Content-Encoding {encodings!r}")
        actual_sha256 = sha256(body).hexdigest()
        if actual_sha256 != expectation.index_sha256 or body != expectation.index_bytes:
            failures.append(
                f"{root_label}: index.html SHA-256 mismatch "
                f"(expected {expectation.index_sha256} [{len(expectation.index_bytes)} bytes], "
                f"got {actual_sha256} [{len(body)} bytes])"
            )
        for name, expected_value in expectation.headers.items():
            actual_values = headers.get_all(name)
            if actual_values != [expected_value]:
                failures.append(
                    f"{root_label}: header {name} mismatch "
                    f"(expected {[expected_value]!r}, got {actual_values!r})"
                )
        _check_forbidden_headers(root_label, headers, failures)

    # 3. Private files & unknown subpaths must return 404
    for path in NOT_FOUND_PATHS:
        label = f"GET {canonical_https.rstrip('/')}{path}"
        try:
            status, headers, body = _request(
                https_scheme,
                https_host,
                https_port,
                "GET",
                path,
                ssl_context=ssl_context,
                timeout=timeout,
                max_bytes=MAX_CONTROL_BODY_BYTES + 1,
            )
        except (OSError, http.client.HTTPException) as error:
            failures.append(f"{label}: connection failed: {error}")
        else:
            if status != 404:
                failures.append(f"{label}: expected status 404, got {status}")
            if _body_looks_like_reader(body, expectation.index_bytes) or b"X-Mooseoft-Reader:" in body:
                failures.append(f"{label}: 404 probe leaked reader or _headers content")
            _check_forbidden_headers(label, headers, failures)

    # 4. POST / must return 405
    post_label = f"POST {canonical_https}"
    post_status = None
    try:
        post_status, headers, body = _request(
            https_scheme,
            https_host,
            https_port,
            "POST",
            "/",
            ssl_context=ssl_context,
            timeout=timeout,
            max_bytes=MAX_CONTROL_BODY_BYTES + 1,
        )
    except (OSError, http.client.HTTPException) as error:
        failures.append(f"{post_label}: connection failed: {error}")
    else:
        if post_status != 405:
            failures.append(f"{post_label}: expected status 405, got {post_status}")
        if _body_looks_like_reader(body, expectation.index_bytes):
            failures.append(f"{post_label}: POST response served reader body")
        _check_forbidden_headers(post_label, headers, failures)

    if failures:
        raise VerificationError(failures)

    return {
        "https_url": canonical_https,
        "http_url": resolved_http[3] if resolved_http is not None else None,
        "http_redirect_checked": resolved_http is not None,
        "kind": expectation.kind,
        "inventory_sha256": expectation.inventory_sha256,
        "index_sha256": expectation.index_sha256,
        "index_bytes": len(expectation.index_bytes),
        "headers_verified": len(expectation.headers),
        "not_found_paths_checked": list(NOT_FOUND_PATHS),
        "post_status": post_status,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "bundle",
        type=Path,
        help="Path to staged bundle directory (with site/, provenance.json, SHA256SUMS) or local preview directory",
    )
    parser.add_argument(
        "--https-url",
        default=DEFAULT_HTTPS_URL,
        help=f"Deployed HTTPS origin root to verify (default: {DEFAULT_HTTPS_URL})",
    )
    parser.add_argument(
        "--http-url",
        default=None,
        help="Explicit plain HTTP URL to check for 301 -> HTTPS redirect (default: http://<host>/)",
    )
    parser.add_argument(
        "--skip-http-redirect",
        action="store_true",
        help="Skip the plain HTTP -> HTTPS 301 redirect check (for loopback tests without an HTTP listener)",
    )
    parser.add_argument(
        "--sha256",
        default=None,
        help="Expected SHA-256 of the bundle's SHA256SUMS inventory from the build record",
    )
    parser.add_argument(
        "--ca-file",
        type=Path,
        default=None,
        help="Optional PEM CA certificate file for verifying a loopback HTTPS server",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=15.0,
        help="Per-request socket timeout in seconds (default: 15.0)",
    )
    parser.add_argument(
        "--allow-insecure-loopback",
        action="store_true",
        help="Allow an http:// --https-url for loopback addresses only (automated testing)",
    )
    args = parser.parse_args(argv)
    if args.http_url is not None and args.skip_http_redirect:
        parser.error("--http-url and --skip-http-redirect are mutually exclusive")

    try:
        report = check_live(
            args.bundle,
            https_url=args.https_url,
            http_url=args.http_url,
            skip_http_redirect=args.skip_http_redirect,
            expected_sha256=args.sha256,
            ca_file=args.ca_file,
            timeout=args.timeout,
            allow_insecure_loopback=args.allow_insecure_loopback,
        )
    except ValueError as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    except VerificationError as error:
        for failure in error.failures:
            print(f"FAIL: {failure}", file=sys.stderr)
        return 1

    redirect_note = f"HTTP 301 from {report['http_url']}" if report["http_redirect_checked"] else "HTTP redirect skipped"
    print(
        f"Verified {report['https_url']} ({report['kind']}): "
        f"index.html sha256={report['index_sha256']} ({report['index_bytes']} bytes), "
        f"SHA256SUMS sha256={report['inventory_sha256']}, "
        f"{report['headers_verified']} security headers, "
        f"{len(report['not_found_paths_checked'])} 404 probes, POST 405, {redirect_note}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
