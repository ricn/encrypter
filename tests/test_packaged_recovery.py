"""Offline checks for the packaged recovery drill. Never touch an OS credential store."""

import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import packaged_recovery as drill
from release_candidate import digest
from test_release_candidate import executable_header


class RecoveryTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.target = "aarch64-unknown-linux-gnu"
        self.sha = "a" * 40
        self.tag = "v0.1.3"
        self.hashes = {}
        for client in ("mooseoft", "mooseoft-desktop"):
            archive = self.root / f"{client}-0.1.3-15.1-{self.target}.zip"
            with ZipFile(archive, "x") as package:
                package.writestr(client, executable_header(self.target))
            self.hashes[archive.name] = digest(archive)
        self.manifest = drill.proof.manifest_data(self.tag, self.sha, "15.1", self.hashes)
        self.assets = [{"name": n} for n in [*self.hashes, drill.proof.MANIFEST]]

    def fetch(self):
        (self.root / drill.proof.MANIFEST).write_text(json.dumps(self.manifest))
        with patch.object(drill.proof, "download"), patch.object(subprocess, "run") as verify:
            result = drill.packages(self.root, self.assets, self.tag, self.sha, self.target)
            self.assertEqual(verify.call_count, 3)
            for call in verify.call_args_list:
                self.assertIn(self.sha, call.args[0])
                self.assertIn("refs/tags/v0.1.3", call.args[0])
                self.assertIn(drill.proof.WORKFLOW, call.args[0])
                self.assertTrue(call.kwargs["check"])
            return result

    def test_only_the_expected_two_executables_are_staged(self):
        binaries, evidence = self.fetch()
        self.assertEqual([p.name for p in binaries], ["mooseoft", "mooseoft-desktop"])
        self.assertEqual(evidence, self.hashes)

    def test_untrusted_or_missing_inputs_stop_before_launch(self):
        with patch.dict(self.manifest, commit="b" * 40), self.assertRaises(ValueError):
            self.fetch()
        with patch.dict(self.manifest, build="../bad"), self.assertRaises(ValueError):
            self.fetch()
        with patch.dict(self.hashes, {next(iter(self.hashes)): "0" * 64}), self.assertRaises(ValueError):
            self.fetch()
        self.assets.pop(0)
        with self.assertRaises(ValueError):
            self.fetch()

    def test_invalid_attestation_stops_before_extraction(self):
        with patch.object(drill.proof, "download"), patch.object(
            subprocess, "run", side_effect=subprocess.CalledProcessError(1, ["gh"])
        ), self.assertRaises(subprocess.CalledProcessError):
            drill.packages(self.root, self.assets, self.tag, self.sha, self.target)
        self.assertFalse((self.root / "mooseoft").exists())

    def test_tree_comparison_rejects_missing_extra_and_changed_entries(self):
        project = self.root / "Project"
        (project / "empty").mkdir(parents=True)
        file = project / "note"
        file.write_bytes(b"a")
        expected = drill.contents(self.root)
        file.write_bytes(b"b")
        self.assertNotEqual(expected, drill.contents(self.root))
        file.write_bytes(b"a")
        (project / "empty").rmdir()
        self.assertNotEqual(expected, drill.contents(self.root))
        (project / "empty").mkdir()
        (project / "extra").touch()
        self.assertNotEqual(expected, drill.contents(self.root))

    def test_denial_requires_expected_exit_and_zero_stdout(self):
        for status, data in [(0, b""), (1, b""), (3, b"unexpected")]:
            with self.subTest(status=status), patch("sys.stdout", new_callable=io.StringIO), self.assertRaises(RuntimeError):
                drill.check_result(status, data, 3)
        drill.check_result(3, b"", 3)

    def test_only_a_new_empty_windows_workspace_can_be_prepared(self):
        folder = self.root / "work"
        folder.mkdir()
        with patch.object(subprocess, "run") as prepare:
            drill.prepare_windows_folder(folder)
            self.assertTrue(prepare.call_args.kwargs["check"])
            self.assertGreaterEqual(prepare.call_args.kwargs["timeout"], 60)
            self.assertTrue(prepare.call_args.kwargs["capture_output"])
            self.assertEqual(prepare.call_args.kwargs["env"]["DRILL_PATH"], str(folder))
            (folder / "existing").touch()
            with self.assertRaises(ValueError):
                drill.prepare_windows_folder(folder)
            self.assertEqual(prepare.call_count, 1)

    def test_worker_failure_is_redacted_on_windows_and_unix(self):
        for end in (b"\r\n", b"\n"):
            result = subprocess.CompletedProcess([], 1, b"private" + end + b"drill-failure 140,9,2" + end)
            with self.subTest(end=end), patch.object(subprocess, "run", return_value=result), \
                 patch("sys.stdout", new_callable=io.StringIO) as log, self.assertRaises(RuntimeError):
                drill.rehearse("cli", "desktop", "vault")
            self.assertIn("140,9,2", log.getvalue())
            self.assertNotIn("private", log.getvalue())

    def test_failure_does_not_forward_subprocess_diagnostics(self):
        with patch.object(drill, "main", side_effect=ValueError("private")), \
             patch("sys.argv", ["packaged_recovery.py"]), \
             patch("sys.stderr", new_callable=io.StringIO) as errors, self.assertRaises(SystemExit) as exc:
            drill.safe_main()
        self.assertNotIn("private", str(exc.exception) + errors.getvalue())


if __name__ == "__main__":
    unittest.main()
