"""Offline build contract for the dedicated synthetic origin."""

import base64
import hashlib
import json
import re
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent


def build(path, *args):
    return subprocess.run(
        [sys.executable, HERE / "build.py", path, *args], capture_output=True, text=True
    )


class SyntheticBuild(unittest.TestCase):
    def test_reproducible_allowlist_and_integrity(self):
        with TemporaryDirectory() as tmp:
            builds = []
            for name in ("a", "b"):
                out = Path(tmp) / name
                result = build(out)
                self.assertEqual(result.returncode, 0, result.stderr)
                files = {f.name: f.read_bytes() for f in (out / "site").iterdir()}
                manifest = (out / "SHA256SUMS").read_text()
                self.assertEqual(manifest, "".join(
                    f"{hashlib.sha256(files[f]).hexdigest()}  {f}\n" for f in sorted(files)
                ))
                builds.append(files)
            self.assertEqual(*builds)
            html = files.pop("index.html").decode()
            headers = files.pop("_headers").decode()
            self.assertEqual(len(files), 2)
            for tag in ("script", "style"):
                content, = re.findall(f"<{tag}>(.*?)</{tag}>", html, re.DOTALL)
                digest = base64.b64encode(hashlib.sha256(content.encode()).digest()).decode()
                self.assertIn(f"{tag}-src 'sha256-{digest}'", headers)
            for name, data in files.items():
                self.assertRegex(name, r"^(worker-[a-f0-9]{64}\.js|sample-[a-f0-9]{64}\.wasm)$")
                self.assertIn(hashlib.sha256(data).hexdigest(), name)
                self.assertIn(name, html)
            self.assertIn("frame-ancestors 'none'", headers)
            self.assertNotIn("unsafe-inline", headers)
            self.assertNotIn("unsafe-eval'", headers.replace("wasm-unsafe-eval'", ""))

    def test_refuse_to_mix_with_stale_output(self):
        with TemporaryDirectory() as tmp:
            stale = Path(tmp) / "site" / "old.txt"
            stale.parent.mkdir()
            stale.write_text("stale")
            self.assertIn("already exists", build(tmp).stderr)
            self.assertEqual(list(stale.parent.iterdir()), [stale])

    def test_preflight_refuses_unexpected_or_changed_files(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "build"
            self.assertEqual(build(out).returncode, 0)
            self.assertEqual(build(out, "--check").returncode, 0)
            extra = out / "site" / "old.txt"
            extra.write_text("stale")
            self.assertIn("Unexpected contents", build(out, "--check").stderr)
            extra.unlink()
            (out / "site" / "index.html").write_text("changed")
            self.assertIn("Unexpected contents", build(out, "--check").stderr)

    def test_only_dedicated_static_origin(self):
        config = json.loads((HERE / "wrangler.jsonc").read_text())
        self.assertEqual(config["name"], "mooseoft-open-synthetic")
        self.assertEqual(config["routes"], [
            {"pattern": "open.mooseoft.com", "custom_domain": True}
        ])
        self.assertFalse(config["workers_dev"])
        self.assertFalse(config["preview_urls"])
        self.assertFalse(config["observability"]["enabled"])
        self.assertEqual(config["assets"]["directory"], "../../target/open-synthetic/site")
        self.assertEqual(config["build"]["command"], "python3 build.py --check")
        self.assertNotIn("main", config)


if __name__ == "__main__":
    unittest.main()
