"""CI deployment helpers for the closed-beta Cloudflare Worker mooseoft-guest-reader."""
import argparse
import http.client
import json
import os
from pathlib import Path
import re
import ssl
import sys
import time
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import check_live  # noqa: E402

DEFAULT_WORKER = "mooseoft-guest-reader"
DEFAULT_API_BASE = "https://api.cloudflare.com"
USER_AGENT = "Mooseoft-Beta-Deploy/1.0"
ACCOUNT_ID_RE = re.compile(r"^[0-9a-fA-F]{32}$")
WORKER_NAME_RE = re.compile(r"^[a-z0-9][a-z0-9-]{0,62}$")
MAX_API_BODY_BYTES = 1024 * 1024
PROBE_MAX_BYTES = 64 * 1024


def _make_ssl_context(ca_file: Path | None) -> ssl.SSLContext:
    context = ssl.create_default_context(cafile=str(ca_file) if ca_file is not None else None)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    return context


def _parse_api_base(api_base: str) -> tuple[str, str, int, str]:
    parsed = urlsplit(api_base)
    scheme = parsed.scheme.lower()
    host = parsed.hostname
    if not host or parsed.username is not None or parsed.password is not None:
        raise ValueError(f"Invalid API base URL: {api_base!r}")
    if parsed.query or parsed.fragment:
        raise ValueError(f"API base URL must not have a query or fragment: {api_base!r}")
    if scheme == "https":
        pass
    elif scheme == "http" and host.lower() in check_live.LOOPBACK_HOSTS:
        pass
    else:
        raise ValueError(f"API base URL must use https (or loopback http for tests): {api_base!r}")
    try:
        port = parsed.port
    except ValueError as error:
        raise ValueError(f"Invalid port in API base URL: {api_base!r}") from error
    if port is None:
        port = 443 if scheme == "https" else 80
    prefix = parsed.path.rstrip("/")
    return scheme, host, port, prefix


def needs_hold_bootstrap(
    account_id: str,
    api_token: str,
    *,
    worker: str = DEFAULT_WORKER,
    api_base: str = DEFAULT_API_BASE,
    ca_file: Path | None = None,
    timeout: float = 15.0,
) -> bool:
    """Return True if the Worker does not exist yet or has zero recorded deployments."""
    if not ACCOUNT_ID_RE.fullmatch(account_id or ""):
        raise ValueError("CLOUDFLARE_ACCOUNT_ID must be a 32-character hexadecimal account ID")
    if not api_token or any(ch in api_token for ch in ("\r", "\n")):
        raise ValueError("CLOUDFLARE_API_TOKEN is missing or contains invalid characters")
    if not WORKER_NAME_RE.fullmatch(worker):
        raise ValueError(f"Invalid Worker name: {worker!r}")
    if timeout <= 0:
        raise ValueError("Timeout must be positive")

    scheme, host, port, prefix = _parse_api_base(api_base)
    path = f"{prefix}/client/v4/accounts/{account_id}/workers/scripts/{worker}/deployments"
    if scheme == "https":
        conn: http.client.HTTPConnection = http.client.HTTPSConnection(
            host, port, timeout=timeout, context=_make_ssl_context(ca_file)
        )
    else:
        conn = http.client.HTTPConnection(host, port, timeout=timeout)

    headers = {
        "Authorization": f"Bearer {api_token}",
        "Accept": "application/json",
        "User-Agent": USER_AGENT,
    }
    try:
        conn.request("GET", path, headers=headers)
        response = conn.getresponse()
        status = response.status
        raw = response.read(MAX_API_BODY_BYTES + 1)
    except (OSError, http.client.HTTPException) as error:
        raise RuntimeError(f"Cloudflare deployments API request failed: {type(error).__name__}") from None
    finally:
        conn.close()

    if len(raw) > MAX_API_BODY_BYTES:
        raise RuntimeError("Cloudflare deployments API response exceeded size limit")
    if status == 404:
        return True

    try:
        payload = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RuntimeError(f"Cloudflare deployments API returned invalid JSON (HTTP {status})") from error

    if not isinstance(payload, dict):
        raise RuntimeError(f"Unexpected Cloudflare deployments API response shape (HTTP {status})")

    errors = payload.get("errors")
    if isinstance(errors, list) and any(
        isinstance(item, dict) and item.get("code") == 10007 for item in errors
    ):
        return True

    if status != 200 or payload.get("success") is not True:
        codes = [
            item.get("code")
            for item in (errors if isinstance(errors, list) else [])
            if isinstance(item, dict)
        ]
        raise RuntimeError(f"Cloudflare deployments API failed with HTTP {status} (error codes: {codes})")

    result = payload.get("result")
    if isinstance(result, dict):
        deployments = result.get("deployments")
    elif isinstance(result, list):
        deployments = result
    else:
        deployments = None
    if not isinstance(deployments, list):
        raise RuntimeError("Cloudflare deployments API returned unexpected result.deployments payload")
    return len(deployments) == 0


def probe_serving_reader(
    https_url: str,
    *,
    ca_file: Path | None = None,
    timeout: float = 15.0,
    allow_insecure_loopback: bool = False,
) -> bool:
    """Return True when GET / on https_url emits the X-Mooseoft-Reader header."""
    scheme, host, port, _canonical = check_live.normalize_origin(
        https_url, allowed_schemes=("https",), allow_loopback_http=allow_insecure_loopback
    )
    ssl_context = _make_ssl_context(ca_file) if scheme == "https" else None
    if scheme == "https":
        conn: http.client.HTTPConnection = http.client.HTTPSConnection(
            host, port, timeout=timeout, context=ssl_context
        )
    else:
        conn = http.client.HTTPConnection(host, port, timeout=timeout)
    try:
        conn.request(
            "GET",
            "/",
            headers={"User-Agent": USER_AGENT, "Accept-Encoding": "identity"},
        )
        response = conn.getresponse()
        response.read(PROBE_MAX_BYTES)
        return bool(response.headers.get_all("X-Mooseoft-Reader"))
    finally:
        conn.close()


def verify_live_if_cutover(
    bundle: Path,
    *,
    https_url: str = check_live.DEFAULT_HTTPS_URL,
    http_url: str | None = None,
    skip_http_redirect: bool = False,
    expected_sha256: str | None = None,
    ca_file: Path | None = None,
    timeout: float = 15.0,
    retries: int = 6,
    retry_delay: float = 5.0,
    allow_insecure_loopback: bool = False,
) -> dict:
    """Verify the live origin only if it already serves mooseoft-guest-reader (X-Mooseoft-Reader)."""
    if retries < 1:
        raise ValueError("retries must be at least 1")
    if retry_delay < 0:
        raise ValueError("retry_delay must be non-negative")

    _scheme, _host, _port, canonical_https = check_live.normalize_origin(
        https_url, allowed_schemes=("https",), allow_loopback_http=allow_insecure_loopback
    )
    if not probe_serving_reader(
        canonical_https,
        ca_file=ca_file,
        timeout=timeout,
        allow_insecure_loopback=allow_insecure_loopback,
    ):
        return {
            "status": "skipped",
            "serving_reader": False,
            "https_url": canonical_https,
        }

    last_error: check_live.VerificationError | None = None
    for attempt in range(1, retries + 1):
        try:
            report = check_live.check_live(
                bundle,
                https_url=canonical_https,
                http_url=http_url,
                skip_http_redirect=skip_http_redirect,
                expected_sha256=expected_sha256,
                ca_file=ca_file,
                timeout=timeout,
                allow_insecure_loopback=allow_insecure_loopback,
            )
            return {
                "status": "verified",
                "serving_reader": True,
                "https_url": canonical_https,
                "attempt": attempt,
                "report": report,
            }
        except check_live.VerificationError as error:
            last_error = error
            if attempt < retries:
                time.sleep(retry_delay)

    assert last_error is not None
    raise last_error


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    bootstrap = subparsers.add_parser(
        "needs-hold-bootstrap",
        help="Print 'true' if the Worker has no deployments yet and needs a --hold bootstrap deploy first",
    )
    bootstrap.add_argument("--worker", default=DEFAULT_WORKER)
    bootstrap.add_argument("--api-base", default=DEFAULT_API_BASE)
    bootstrap.add_argument("--ca-file", type=Path, default=None)
    bootstrap.add_argument("--timeout", type=float, default=15.0)

    verify_cmd = subparsers.add_parser(
        "verify-live",
        help="Run check_live.py only if https_url already serves X-Mooseoft-Reader",
    )
    verify_cmd.add_argument("bundle", type=Path)
    verify_cmd.add_argument("--https-url", default=check_live.DEFAULT_HTTPS_URL)
    verify_cmd.add_argument("--http-url", default=None)
    verify_cmd.add_argument("--skip-http-redirect", action="store_true")
    verify_cmd.add_argument("--sha256", default=None)
    verify_cmd.add_argument("--ca-file", type=Path, default=None)
    verify_cmd.add_argument("--timeout", type=float, default=15.0)
    verify_cmd.add_argument("--retries", type=int, default=6)
    verify_cmd.add_argument("--retry-delay", type=float, default=5.0)
    verify_cmd.add_argument("--allow-insecure-loopback", action="store_true")

    args = parser.parse_args(argv)
    if args.command == "needs-hold-bootstrap":
        try:
            needed = needs_hold_bootstrap(
                os.environ.get("CLOUDFLARE_ACCOUNT_ID", ""),
                os.environ.get("CLOUDFLARE_API_TOKEN", ""),
                worker=args.worker,
                api_base=args.api_base,
                ca_file=args.ca_file,
                timeout=args.timeout,
            )
        except (ValueError, RuntimeError) as error:
            print(f"FAIL: {error}", file=sys.stderr)
            return 1
        print("true" if needed else "false")
        return 0

    try:
        outcome = verify_live_if_cutover(
            args.bundle,
            https_url=args.https_url,
            http_url=args.http_url,
            skip_http_redirect=args.skip_http_redirect,
            expected_sha256=args.sha256,
            ca_file=args.ca_file,
            timeout=args.timeout,
            retries=args.retries,
            retry_delay=args.retry_delay,
            allow_insecure_loopback=args.allow_insecure_loopback,
        )
    except (ValueError, OSError, http.client.HTTPException) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    except check_live.VerificationError as error:
        for failure in error.failures:
            print(f"FAIL: {failure}", file=sys.stderr)
        return 1

    if outcome["status"] == "skipped":
        print(
            f"Live verification skipped: {outcome['https_url']} does not yet serve "
            "X-Mooseoft-Reader (Custom Domain cutover pending)."
        )
        return 0

    report = outcome["report"]
    print(
        f"Verified live origin {report['https_url']} ({report['kind']}, attempt {outcome['attempt']}): "
        f"index.html sha256={report['index_sha256']} ({report['index_bytes']} bytes), "
        f"SHA256SUMS sha256={report['inventory_sha256']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
