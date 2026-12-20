"""Offline release-tag and draft upload checks. Never contact GitHub."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import release_tag as tag

SHA = "1" * 40
SHA256 = "1" * 64
TAG = "v0.1.0"


class TagTests(unittest.TestCase):
    def test_annotated_tag_must_be_reachable_from_main(self):
        with tempfile.TemporaryDirectory() as work, patch.dict(
                os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1"):
            def git(*args):
                return subprocess.check_output(
                    ["git", "-c", "user.name=Tester", "-c", "user.email=test@example.invalid", *args],
                    cwd=work, text=True, stderr=subprocess.PIPE).strip()

            git("init", "-b", "main")
            git("commit", "--allow-empty", "-m", "Reviewed")
            git("update-ref", "refs/remotes/origin/main", "HEAD")
            git("tag", "-a", TAG, "-m", "Candidate")
            versions = {"mooseoft": "0.1.0", "mooseoft-desktop": "0.1.0"}
            with patch.object(tag, "git", side_effect=git):
                tag.check_tag(TAG, git("rev-parse", "HEAD"), versions)
                git("commit", "--allow-empty", "-m", "Unreviewed")
                git("tag", "-f", TAG)
                with self.assertRaises(subprocess.CalledProcessError):
                    tag.check_tag(TAG, git("rev-parse", "HEAD"), versions)

    def test_only_matching_client_versions_and_reviewed_revision_are_allowed(self):
        for version in ("0.1.0", "1.0.0-rc.1"):
            with patch.object(tag, "git", side_effect=[SHA, SHA, ""]):
                tag.check_tag("v" + version, SHA, {"mooseoft": version, "mooseoft-desktop": version})
        for name in ("v0.2.0", "0.1.0", "v0.1.0/test", "v0.1.0-rc.1"):
            with self.assertRaises(ValueError):
                tag.check_tag(name, SHA, {"mooseoft": "0.1.0", "mooseoft-desktop": "0.1.0"})
        with self.assertRaises(ValueError):
            tag.check_tag(TAG, SHA, {"mooseoft": "0.1.0", "mooseoft-desktop": "0.2.0"})
        with patch.object(tag, "git", side_effect=[SHA, "wrong"]), self.assertRaises(ValueError):
            tag.check_tag(TAG, SHA, {"mooseoft": "0.1.0", "mooseoft-desktop": "0.1.0"})

    def test_create_only_a_draft_and_reject_existing_release(self):
        draft = {"id": 42, "draft": True, "tag_name": TAG}
        with patch.object(tag, "api", side_effect=[{"sha": SHA}, [], draft]) as api:
            self.assertEqual(tag.create(TAG, SHA), 42)
            self.assertIs(api.call_args.kwargs["body"]["draft"], True)
        with patch.object(tag, "api", side_effect=[{"sha": SHA}, [draft]]) as api:
            with self.assertRaises(ValueError):
                tag.create(TAG, SHA)
            self.assertEqual(api.call_count, 2)

    def test_upload_checks_the_server_digest_and_never_replaces_files(self):
        draft = {"draft": True, "tag_name": TAG}
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "candidate.zip"
            path.write_bytes(b"synthetic")
            for content in (b"synthetic", b"changed"):
                asset = {"name": path.name, "state": "uploaded",
                         "digest": "sha256:" + hashlib.sha256(content).hexdigest()}
                with patch.object(tag, "api", side_effect=[{"sha": SHA}, draft, asset]) as api:
                    if content == path.read_bytes():
                        self.assertEqual(tag.upload(42, TAG, SHA, {path.name: path}),
                                         {path.name: tag.digest(path)})
                    else:
                        with self.assertRaises(ValueError):
                            tag.upload(42, TAG, SHA, {path.name: path})
                    self.assertEqual(api.call_args.args[0], "releases/42/assets?name=candidate.zip")
                    self.assertEqual(api.call_args.kwargs["method"], "POST")

    def test_complete_set_is_left_in_draft_and_partial_sets_are_rejected(self):
        targets = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu",
                   "aarch64-pc-windows-msvc", "aarch64-unknown-linux-gnu"]
        assets = [{"name": name, "state": "uploaded", "digest": "sha256:" + SHA256}
                  for t in targets for name in tag.names(TAG, "7.1", t)]
        self.assertEqual(len({a["name"] for a in assets}), 43)
        updated = {"draft": True, "tag_name": TAG}
        expected = {a["name"]: SHA256 for a in assets}
        with patch.object(tag, "require_draft", return_value={"assets": assets}), \
             patch.object(tag, "api", return_value=updated) as api:
            with self.assertRaises(ValueError):
                tag.finish(42, TAG, SHA, "7.1", expected)
            for name in ("release-manifest.json", "provenance.jsonl"):
                assets.append({"name": name, "state": "uploaded", "digest": "sha256:" + SHA256})
                expected[name] = SHA256
            tag.finish(42, TAG, SHA, "7.1", expected)
            self.assertIs(api.call_args.kwargs["body"]["draft"], True)
            self.assertEqual(api.call_args.kwargs["body"].get("tag_name"), TAG)
            notes = api.call_args.kwargs["body"]["body"]
            for requirement in ("Ubuntu 24.04", "glibc 2.39", "Vulkan", "ARM64", "x86-64",
                                "Setup.exe", ".dmg", ".deb", ".rpm", ".pkg.tar.zst"):
                self.assertIn(requirement, notes)
            self.assertNotIn("disposable data", notes)
            self.assertEqual(api.call_args.kwargs["method"], "PATCH")
            for change in ({"tag_name": "untagged-abc123"}, {"draft": False}):
                api.return_value = {**updated, **change}
                with self.assertRaisesRegex(ValueError, "version tag"):
                    tag.finish(42, TAG, SHA, "7.1", expected)
            api.reset_mock()
            with patch.dict(assets[0], digest="sha256:" + "2" * 64), self.assertRaises(ValueError):
                tag.finish(42, TAG, SHA, "7.1", expected)
            assets.pop()
            with self.assertRaises(ValueError):
                tag.finish(42, TAG, SHA, "7.1", expected)
            api.assert_not_called()

    def test_github_redirect_is_rejected_without_forwarding_credentials(self):
        with patch.dict(os.environ, GITHUB_REPOSITORY="example/project", GH_TOKEN="test"), \
             patch.object(tag, "HTTPSConnection") as https:
            client = https.return_value
            client.getresponse.return_value.status = 302
            with self.assertRaises(RuntimeError):
                tag.api("releases", method="POST", body={"draft": True})
            https.assert_called_once_with("api.github.com", timeout=120)
            self.assertEqual(client.request.call_args.args[1], "/repos/example/project/releases")
            self.assertEqual(json.loads(client.request.call_args.kwargs["body"]), {"draft": True})
            client.close.assert_called_once()

    def test_wrong_tag_published_release_or_changed_commit_blocks_upload(self):
        for changed in ({"tag_name": "v0.2.0"}, {"draft": False}):
            draft = {"draft": True, "tag_name": TAG, **changed}
            with patch.object(tag, "api", side_effect=[{"sha": SHA}, draft]), self.assertRaises(ValueError):
                tag.require_draft(42, TAG, SHA)
        with patch.object(tag, "api", return_value={"sha": "different"}), self.assertRaises(ValueError):
            tag.require_draft(42, TAG, SHA)

    def test_missing_extra_or_corrupted_assets_block_upload(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            target = "x86_64-pc-windows-msvc"
            for name in tag.names(TAG, "7.1", target)[:-1]:
                (folder / name).write_bytes(b"synthetic")
            with self.assertRaises(ValueError):
                tag.files(folder, TAG, "7.1", target)
            sums = folder / "SHA256SUMS"
            sums.write_text("".join(f"{tag.digest(p)}  {p.name}\n" for p in sorted(folder.iterdir())))
            self.assertEqual(list(tag.files(folder, TAG, "7.1", target)), tag.names(TAG, "7.1", target))
            extra = folder / "unexpected.txt"
            extra.touch()
            with self.assertRaises(ValueError):
                tag.files(folder, TAG, "7.1", target)
            extra.unlink()
            next(folder.glob("*.zip")).write_bytes(b"changed")
            with self.assertRaises(ValueError):
                tag.files(folder, TAG, "7.1", target)


if __name__ == "__main__":
    unittest.main()
