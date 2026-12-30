"""Offline checks for the exact upload set, inventory and hold page."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

import build
from serve import reader


class Deployment(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "bundle"

    def run_build(self, *args, succeeds=True):
        result = subprocess.run([sys.executable, "-B", build.__file__, "--stage", self.root,
                                 "--hold", *args], capture_output=True, text=True)
        if succeeds:
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0)
        return result.stdout.strip()

    def test_isolated_hold_is_reproducible(self):
        digest = self.run_build()
        self.assertEqual(digest, sha256((self.root / "SHA256SUMS").read_bytes()).hexdigest())
        self.assertEqual(digest, self.run_build("--check"))
        self.run_build(succeeds=False)
        site = self.root / "site"
        self.assertEqual({f.name for f in site.iterdir()}, {"_headers", "index.html"})
        page = (site / "index.html").read_bytes()
        for value in (b"<input", b"<script", b"<form", b"<video", b"http:"):
            self.assertNotIn(value, page)
        self.assertIn(b"unavailable", page)
        self.assertIn("camera=()", (site / "_headers").read_text())
        config = json.loads((self.root / "wrangler.json").read_text())
        self.assertFalse(config["workers_dev"] or config["preview_urls"] or config.get("routes"))
        self.assertEqual(config["assets"]["directory"], "./site")
        self.assertNotIn("main", config)
        record = json.loads((self.root / "provenance.json").read_bytes())
        self.assertEqual(record["kind"], "hold")
        digest = sha256()
        for name in ("infra/reader/build.py", "infra/reader/deployment.py"):
            digest.update(name.encode() + b"\0")
            digest.update(sha256((build.ROOT / name).read_bytes()).digest())
        self.assertEqual(record["source_sha256"], digest.hexdigest())

    def test_refuse_drift_even_with_matching_local_inventory(self):
        digest = self.run_build()
        from deployment import verify
        verify(self.root, digest)
        for name in ("site/index.html", "site/_headers", "provenance.json", "wrangler.json", "SHA256SUMS"):
            path = self.root / name
            good = path.read_bytes()
            path.unlink()
            with self.assertRaises(ValueError):
                verify(self.root, digest)
            path.write_bytes(good + b" ")
            with self.assertRaises(ValueError):
                verify(self.root, digest)
            path.write_bytes(good)
        self.root.joinpath("site/extra").write_bytes(b"unexpected")
        self.run_build("--check", succeeds=False)
        with self.assertRaises(ValueError):
            verify(self.root, digest)
        self.root.joinpath("site/extra").unlink()
        with self.assertRaises(ValueError):
            verify(self.root, "0" * 64)
        page = self.root / "site/index.html"
        outside = self.root.parent / "outside"
        page.rename(outside)
        page.symlink_to(outside)
        with self.assertRaises(ValueError):
            verify(self.root, digest)
        self.run_build("--check", succeeds=False)

    def test_local_preview_rejects_symlink_and_extra_files(self):
        self.root.mkdir()
        target = self.root.parent / "index"
        target.write_bytes(b"test")
        (self.root / "index.html").symlink_to(target)
        headers = b"Cache-Control: no-store\n"
        (self.root / "headers.txt").write_bytes(headers)
        (self.root / "SHA256SUMS").write_text(
            f"{sha256(b'test').hexdigest()}  index.html\n{sha256(headers).hexdigest()}  headers.txt\n")
        with self.assertRaises(ValueError), reader(root=self.root):
            pass
        (self.root / "index.html").unlink()
        target.rename(self.root / "index.html")
        (self.root / "extra").touch()
        with self.assertRaises(ValueError), reader(root=self.root):
            pass


if __name__ == "__main__":
    unittest.main()
