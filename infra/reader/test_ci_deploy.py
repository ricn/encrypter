"""Unit, loopback, and workflow-invariant tests for the beta reader CI deploy helper."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WORKFLOW = ROOT / ".github/workflows/guest-reader-beta.yml"
sys.path.insert(0, str(HERE))

import check_live  # noqa: E402
import ci_deploy  # noqa: E402
from test_check_live import LoopbackServer, healthy_root, make_staged_bundle  # noqa: E402

ACCOUNT_ID = "0123456789abcdef0123456789abcdef"
SECRET_TOKEN = "cf-test-secret-token-never-log-me"


class HoldBootstrapTests(unittest.TestCase):
    def test_404_script_not_found_triggers_hold_bootstrap(self):
        payload = json.dumps({
            "success": False,
            "errors": [{"code": 10007, "message": "workers.api.error.script_not_found"}],
            "result": None,
        }).encode("utf-8")

        def handle(path):
            self.assertEqual(
                path,
                f"/client/v4/accounts/{ACCOUNT_ID}/workers/scripts/mooseoft-guest-reader/deployments",
            )
            return 404, [("Content-Type", "application/json")], payload

        with LoopbackServer(get_other=handle) as api:
            self.assertTrue(
                ci_deploy.needs_hold_bootstrap(
                    ACCOUNT_ID, SECRET_TOKEN, api_base=api.url.rstrip("/")
                )
            )

    def test_empty_deployments_list_triggers_hold_bootstrap(self):
        payload = json.dumps({"success": True, "errors": [], "result": {"deployments": []}}).encode("utf-8")
        with LoopbackServer(get_other=lambda _p: (200, [("Content-Type", "application/json")], payload)) as api:
            self.assertTrue(
                ci_deploy.needs_hold_bootstrap(
                    ACCOUNT_ID, SECRET_TOKEN, api_base=api.url.rstrip("/")
                )
            )

    def test_existing_deployment_skips_hold_bootstrap(self):
        payload = json.dumps({
            "success": True,
            "errors": [],
            "result": {"deployments": [{"id": "dep-1"}]},
        }).encode("utf-8")
        with LoopbackServer(get_other=lambda _p: (200, [("Content-Type", "application/json")], payload)) as api:
            self.assertFalse(
                ci_deploy.needs_hold_bootstrap(
                    ACCOUNT_ID, SECRET_TOKEN, api_base=api.url.rstrip("/")
                )
            )

    def test_auth_error_fails_without_leaking_token(self):
        payload = json.dumps({
            "success": False,
            "errors": [{"code": 10000, "message": "Authentication error"}],
        }).encode("utf-8")
        with LoopbackServer(get_other=lambda _p: (403, [("Content-Type", "application/json")], payload)) as api:
            with self.assertRaises(RuntimeError) as ctx:
                ci_deploy.needs_hold_bootstrap(
                    ACCOUNT_ID, SECRET_TOKEN, api_base=api.url.rstrip("/")
                )
            self.assertIn("403", str(ctx.exception))
            self.assertNotIn(SECRET_TOKEN, str(ctx.exception))

    def test_reject_invalid_account_id_or_missing_credentials(self):
        for bad_account in ("", "not-hex", "../evil", "0" * 31):
            with self.subTest(account=bad_account):
                with self.assertRaises(ValueError):
                    ci_deploy.needs_hold_bootstrap(bad_account, SECRET_TOKEN)
        with self.assertRaises(ValueError):
            ci_deploy.needs_hold_bootstrap(ACCOUNT_ID, "")

    def test_cli_needs_hold_bootstrap(self):
        payload = json.dumps({"success": True, "errors": [], "result": {"deployments": []}}).encode("utf-8")
        with LoopbackServer(get_other=lambda _p: (200, [("Content-Type", "application/json")], payload)) as api:
            env = {
                **os.environ,
                "CLOUDFLARE_ACCOUNT_ID": ACCOUNT_ID,
                "CLOUDFLARE_API_TOKEN": SECRET_TOKEN,
            }
            cli = subprocess.run(
                [
                    sys.executable, "-B", str(HERE / "ci_deploy.py"),
                    "needs-hold-bootstrap",
                    "--api-base", api.url.rstrip("/"),
                ],
                capture_output=True, text=True, env=env,
            )
            self.assertEqual(cli.returncode, 0, cli.stderr)
            self.assertEqual(cli.stdout.strip(), "true")


class ConditionalLiveVerifyTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.bundle = self.tmp / "bundle"
        self.digest = make_staged_bundle(self.bundle)
        self.expectation = check_live.load_bundle(self.bundle, expected_sha256=self.digest)

    def test_skips_cleanly_before_custom_domain_cutover(self):
        # Simulate mooseoft-open-synthetic: 200 HTML response with no X-Mooseoft-Reader header.
        synthetic_body = b"<!doctype html><title>Download test</title><h1>Test a local download</h1>"
        with LoopbackServer(
            get_root=lambda: (200, [("Content-Type", "text/html; charset=utf-8")], synthetic_body)
        ) as app:
            outcome = ci_deploy.verify_live_if_cutover(
                self.bundle,
                https_url=app.url,
                skip_http_redirect=True,
                expected_sha256=self.digest,
                allow_insecure_loopback=True,
            )
            self.assertEqual(outcome["status"], "skipped")
            self.assertFalse(outcome["serving_reader"])

            cli = subprocess.run(
                [
                    sys.executable, "-B", str(HERE / "ci_deploy.py"),
                    "verify-live",
                    str(self.bundle),
                    "--https-url", app.url,
                    "--skip-http-redirect",
                    "--sha256", self.digest,
                    "--allow-insecure-loopback",
                ],
                capture_output=True, text=True,
            )
            self.assertEqual(cli.returncode, 0, cli.stderr)
            self.assertIn("cutover", cli.stdout.lower())

    def test_verifies_live_once_reader_header_is_present(self):
        with LoopbackServer(get_root=lambda: healthy_root(self.expectation)) as app:
            outcome = ci_deploy.verify_live_if_cutover(
                self.bundle,
                https_url=app.url,
                skip_http_redirect=True,
                expected_sha256=self.digest,
                allow_insecure_loopback=True,
            )
            self.assertEqual(outcome["status"], "verified")
            self.assertTrue(outcome["serving_reader"])
            self.assertEqual(outcome["report"]["index_sha256"], self.expectation.index_sha256)

    def test_retries_brief_edge_propagation_then_passes(self):
        # First call is the cutover probe (serves old reader revision); second is attempt 1 (still stale);
        # third is attempt 2 (propagated new bytes).
        calls = {"n": 0}
        stale = self.expectation.index_bytes.replace(b"Synthetic reader", b"Previous reader!")

        def root():
            calls["n"] += 1
            if calls["n"] <= 2:
                return healthy_root(self.expectation, body=stale)
            return healthy_root(self.expectation)

        with LoopbackServer(get_root=root) as app:
            outcome = ci_deploy.verify_live_if_cutover(
                self.bundle,
                https_url=app.url,
                skip_http_redirect=True,
                expected_sha256=self.digest,
                retries=3,
                retry_delay=0.01,
                allow_insecure_loopback=True,
            )
            self.assertEqual(outcome["status"], "verified")
            self.assertGreaterEqual(calls["n"], 3)

    def test_persistent_failure_after_cutover_fails_nonzero(self):
        with LoopbackServer(
            get_root=lambda: healthy_root(
                self.expectation, extra=[("NEL", '{"max_age":60}')]
            )
        ) as app:
            cli = subprocess.run(
                [
                    sys.executable, "-B", str(HERE / "ci_deploy.py"),
                    "verify-live",
                    str(self.bundle),
                    "--https-url", app.url,
                    "--skip-http-redirect",
                    "--sha256", self.digest,
                    "--retries", "2",
                    "--retry-delay", "0.01",
                    "--allow-insecure-loopback",
                ],
                capture_output=True, text=True,
            )
            self.assertEqual(cli.returncode, 1)
            self.assertIn("NEL", cli.stderr)


class WorkflowInvariantsTests(unittest.TestCase):
    def test_beta_deploy_workflow_security_invariants(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        # Never allow PR events to reach deployment secrets.
        self.assertNotRegex(text, r"(?m)^\s*pull_request(_target)?\s*:")
        # Must use dedicated main-restricted environment and secrets.
        self.assertIn("environment: guest-reader-beta", text)
        self.assertIn("CLOUDFLARE_API_TOKEN", text)
        self.assertIn("CLOUDFLARE_ACCOUNT_ID", text)
        self.assertIn("github.ref == 'refs/heads/main'", text)
        self.assertIn("github.repository == 'ricn/encrypter'", text)
        # Must pin Wrangler via lockfile and disable checkout credential persistence.
        self.assertIn("npm ci --prefix", text)
        self.assertIn("4.177.0", text)
        pkg = json.loads((HERE / "tools/package.json").read_text(encoding="utf-8"))
        self.assertEqual(pkg["devDependencies"]["wrangler"], "4.177.0")
        self.assertTrue((HERE / "tools/package-lock.json").is_file())
        self.assertIn("persist-credentials: false", text)
        # Minimal permissions: no write scopes anywhere in this workflow.
        self.assertNotRegex(text, r"(?m)^\s*[a-z-]+:\s*write\b")
        # Every uses: reference must be pinned to a full 40-char commit SHA.
        uses_refs = re.findall(r"(?m)^\s*-?\s*uses:\s*([^\s#]+)", text)
        self.assertTrue(uses_refs, "Workflow must pin its GitHub Actions")
        for ref in uses_refs:
            self.assertRegex(ref, r"^[^@]+@[0-9a-f]{40}$", f"Unpinned action: {ref}")


if __name__ == "__main__":
    unittest.main()
