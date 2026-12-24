"""Offline checks for final release subjects and the independent download verifier."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import release_provenance as proof
import release_tag
from release_candidate import DESKTOP, digest, executable_name, sbom
from test_release_candidate import executable_header


TAG, SHA, NUMBER = "v0.1.2", "a" * 40, "9.1"


class ProvenanceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.outputs = {}
        self.hashes = {}
        for target in proof.TARGETS:
            names = proof.names(TAG, NUMBER, target)
            for i in range(0, len(names) - 1, 2):
                archive = self.folder / names[i + 1]
                client = DESKTOP if i else "mooseoft"
                binary = self.folder / Path(executable_name(client, target)).name
                binary.write_bytes(executable_header(target))
                if i < 4:
                    with ZipFile(archive, "x") as package:
                        package.write(binary, executable_name(client, target))
                else:
                    archive.write_bytes(b"synthetic installer")
                document = sbom(archive, binary, TAG[1:], target, SHA, [])
                binary.unlink()
                (self.folder / names[i]).write_text(json.dumps(document))
            sums = "".join(f"{digest(self.folder / n)}  {n}\n" for n in sorted(names[:-1]))
            (self.folder / names[-1]).write_text(sums)
            hashes = {n: digest(self.folder / n) for n in names}
            self.outputs[target] = json.dumps(hashes)
            self.hashes.update(hashes)

    def manifest(self):
        return proof.build_manifest(self.folder, TAG, SHA, NUMBER, self.outputs)

    def test_native_targets_are_distinct_and_all_required(self):
        for target in ("aarch64-unknown-linux-gnu", "aarch64-pc-windows-msvc"):
            with self.subTest(target=target), patch.dict(self.outputs):
                self.assertIn(target, self.outputs)
                assets = json.loads(self.outputs[target])
                del assets[proof.names(TAG, NUMBER, target)[3]]
                self.outputs[target] = json.dumps(assets)
                with self.assertRaises(ValueError):
                    self.manifest()

    def test_exact_final_assets_and_deterministic_manifest_are_attested(self):
        hashes = self.manifest()
        self.assertEqual(len(hashes), 44)
        manifest = self.folder / "release-manifest.json"
        self.assertEqual(hashes, {**self.hashes, manifest.name: digest(manifest)})
        self.assertEqual(json.loads(manifest.read_bytes())["assets"], self.hashes)
        self.outputs = dict(reversed(list(self.outputs.items())))
        self.assertEqual(hashes, self.manifest())
        proof.check_downloads(self.folder, TAG, SHA, NUMBER)

    def test_missing_platform_renamed_assets_and_checksum_injection_fail(self):
        with patch.dict(self.outputs):
            self.outputs.pop("aarch64-unknown-linux-gnu")
            with self.assertRaises(ValueError):
                self.manifest()
        original = json.loads(self.outputs["aarch64-unknown-linux-gnu"])
        for invalid in ({"other": SHA}, {next(iter(original)): "0" * 64 + "  extra.zip\n"}):
            self.outputs["aarch64-unknown-linux-gnu"] = json.dumps({**original, **invalid})
            with self.assertRaises(ValueError):
                self.manifest()

    def test_mac_and_matrix_outputs_feed_the_same_five_builds_to_attestation_and_review(self):
        outputs = {}
        output_file = self.folder / "job-output"
        env = dict(GITHUB_REF_NAME=TAG, GITHUB_SHA=SHA, MOOSEOFT_BUILD_NUMBER=NUMBER,
                   DRAFT_ID="42", GITHUB_OUTPUT=str(output_file))
        with patch.dict(os.environ, env), patch.object(release_tag, "files", return_value={}), \
             patch.object(release_tag, "upload") as upload:
            for target in proof.TARGETS:
                upload.return_value = json.loads(self.outputs[target])
                with patch.dict(os.environ, MOOSEOFT_RELEASE_TARGET=target), \
                     patch.object(release_tag.sys, "platform", proof.TARGETS[target][0]), \
                     patch.object(subprocess, "check_output", return_value=target):
                    release_tag.main("upload")
            for line in output_file.read_text().splitlines():
                key, value = line.split("=", 1)
                outputs[key] = value
            self.assertEqual(outputs, self.outputs)
            os.environ["MACOS_BUILD"] = outputs.pop("aarch64-apple-darwin")
            os.environ["BUILDS"] = json.dumps(outputs)
            with patch.object(release_tag, "review") as review:
                release_tag.main("finish")
                review.assert_called_once_with(42, TAG, SHA, NUMBER, self.outputs)
            with patch.object(Path, "cwd", return_value=self.folder):
                release_tag.main("subjects")
        lines = (self.folder / "subjects.sha256").read_text().splitlines()
        self.assertEqual(lines, [f"{digest(self.folder / name)}  {name}"
                                 for name in sorted([*self.hashes, proof.MANIFEST])])

    def test_matrix_cannot_supply_or_replace_the_mac_build(self):
        matrix = dict(self.outputs)
        mac = matrix.pop("aarch64-apple-darwin")
        env = dict(GITHUB_REF_NAME=TAG, GITHUB_SHA=SHA, MOOSEOFT_BUILD_NUMBER=NUMBER)
        with patch.dict(os.environ, env), patch.object(Path, "cwd", return_value=self.folder):
            for builds, mac_output in ((self.outputs, mac), (self.outputs, ""), (matrix, ""),
                                       (matrix, "{}"), (matrix, matrix["x86_64-pc-windows-msvc"])):
                with self.subTest(targets=list(builds), mac_present=bool(mac_output)), \
                     patch.dict(os.environ, BUILDS=json.dumps(builds), MACOS_BUILD=mac_output):
                    with self.assertRaises(ValueError):
                        release_tag.main("subjects")
                    self.assertFalse((self.folder / "subjects.sha256").exists())

    def test_matching_inventory_cannot_substitute_for_the_expected_executable(self):
        target = "aarch64-unknown-linux-gnu"
        names = proof.names(TAG, NUMBER, target)
        archive = self.folder / names[1]
        with ZipFile(archive, "w") as package:
            package.writestr("other", executable_header(target))
        document = sbom(archive, archive, TAG[1:], target, SHA, [])
        (self.folder / names[0]).write_text(json.dumps(document))
        with self.assertRaisesRegex(ValueError, "Missing or duplicate"):
            proof.check_downloads(self.folder, TAG, SHA, NUMBER)

    def test_wrong_cpu_rejected_even_when_zip_and_sbom_agree(self):
        target = "aarch64-pc-windows-msvc"
        names = proof.names(TAG, NUMBER, target)
        archive = self.folder / names[3]
        with ZipFile(archive, "w") as package:
            package.writestr("mooseoft-desktop.exe", executable_header("x86_64-pc-windows-msvc"))
        document = sbom(archive, archive, TAG[1:], target, SHA, [])
        (self.folder / names[2]).write_text(json.dumps(document))
        with self.assertRaisesRegex(ValueError, "architecture"):
            proof.check_downloads(self.folder, TAG, SHA, NUMBER)

    def test_wrong_sbom_fails_even_if_uploaded(self):
        path = next(self.folder.glob("*.cdx.json"))
        data = json.loads(path.read_bytes())
        data["metadata"]["component"]["hashes"][0]["content"] = "0" * 64
        path.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "SBOM"):
            proof.check_downloads(self.folder, TAG, SHA, NUMBER)

    def test_absent_installer_or_inventory_blocks_attestation(self):
        target = "aarch64-unknown-linux-gnu"
        for name in proof.names(TAG, NUMBER, target)[4:-1]:
            with self.subTest(name=name), patch.dict(self.outputs):
                assets = json.loads(self.outputs[target])
                del assets[name]
                self.outputs[target] = json.dumps(assets)
                with self.assertRaisesRegex(ValueError, "build assets"):
                    self.manifest()

    def test_installer_inventory_must_describe_final_file_and_same_desktop(self):
        inventory = next(self.folder.glob("*.pkg.tar.zst.cdx.json"))
        for section in ("metadata", "components"):
            doc = json.loads(inventory.read_bytes())
            element = doc["metadata"]["component"] if section == "metadata" else doc["components"][0]
            element["hashes"][0]["content"] = "0" * 64
            original = inventory.read_bytes()
            inventory.write_text(json.dumps(doc))
            with self.assertRaisesRegex(ValueError, "SBOM"):
                proof.check_downloads(self.folder, TAG, SHA, NUMBER)
            inventory.write_bytes(original)

    def test_inventories_cannot_agree_on_a_different_executable(self):
        names = proof.names(TAG, NUMBER, "aarch64-apple-darwin")
        for index in (2, 4):
            path = self.folder / names[index]
            doc = json.loads(path.read_bytes())
            doc["components"][0]["hashes"][0]["content"] = "0" * 64
            path.write_text(json.dumps(doc))
        sums = "".join(f"{digest(self.folder / n)}  {n}\n" for n in sorted(names[:-1]))
        (self.folder / names[-1]).write_text(sums)
        with self.assertRaisesRegex(ValueError, "executable"):
            proof.check_downloads(self.folder, TAG, SHA, NUMBER)

    def test_invalid_checksums_fail(self):
        next(self.folder.glob("SHA256SUMS-*")).write_text("")
        with self.assertRaisesRegex(ValueError, "checksums"):
            proof.check_downloads(self.folder, TAG, SHA, NUMBER)

    def test_replaced_download_is_rejected_without_execution(self):
        asset = {"id": 314, "name": "client.zip", "digest": "sha256:" + "0" * 64,
                 "size": 7, "state": "uploaded"}

        def changed(args, **kwargs):
            self.assertIn("releases/assets/314", args[2])
            kwargs["stdout"].write(b"changed")

        with patch.object(subprocess, "run", side_effect=changed), self.assertRaisesRegex(ValueError, "digest"):
            proof.download(self.folder, asset)

    def test_tag_review_then_public_download_check_are_bound_to_identical_files(self):
        stored = {p.name: p.read_bytes() for p in self.folder.iterdir()}

        def metadata():
            return [{"name": n, "state": "uploaded", "digest": "sha256:" + hashlib.sha256(b).hexdigest()}
                    for n, b in stored.items()]

        def download(folder, asset):
            name = asset["name"]
            (folder / name).write_bytes(stored[name])

        def upload(path, **kwargs):
            if kwargs["method"] == "PATCH":
                return {"draft": True, "tag_name": TAG}
            name = path.split("?name=")[1]
            self.assertNotIn(name, stored)
            stored[name] = kwargs["asset"].read()
            return metadata()[-1]

        with patch.object(proof, "download", side_effect=download), \
             patch.object(proof, "verified_bundle", return_value={"example": 1}), \
             patch.object(proof, "verify_package") as verify_package, patch.object(subprocess, "run"), \
             patch.object(release_tag, "require_draft", side_effect=lambda *a: {"assets": metadata()}), \
             patch.object(release_tag, "check_remote"):
            with patch.object(release_tag, "api", side_effect=upload):
                release_tag.review(42, TAG, SHA, NUMBER, self.outputs)
            self.assertEqual(len(stored), 45)
            self.assertEqual(verify_package.call_count, 19)
            release = {"draft": False, "tag_name": TAG, "assets": metadata()}
            with patch.object(release_tag, "api", return_value=release) as get:
                release_tag.verify_published(42, TAG, SHA)
                self.assertEqual(verify_package.call_count, 38)
                get.assert_called_once_with("releases/42")
                stored[proof.BUNDLE] = b'{"replaced":true}'
                release["assets"] = metadata()
                with self.assertRaises(ValueError):
                    release_tag.verify_published(42, TAG, SHA)
                release["draft"] = True
                with self.assertRaises(ValueError):
                    release_tag.verify_published(42, TAG, SHA)

    def test_verification_failure_leaves_draft_incomplete(self):
        assets = [{"name": n, "state": "uploaded", "digest": "sha256:" + h}
                  for n, h in self.hashes.items()]
        with patch.object(release_tag, "require_draft", return_value={"assets": assets}), \
             patch.object(proof, "verify", side_effect=ValueError("Invalid provenance")), \
             patch.object(release_tag, "api") as api, self.assertRaisesRegex(ValueError, "Invalid provenance"):
            release_tag.review(42, TAG, SHA, NUMBER, self.outputs)
        api.assert_not_called()

    def test_online_verification_must_cover_the_exact_subject_set(self):
        hashes = self.manifest()
        subjects = [{"name": n, "digest": {"sha256": d}} for n, d in hashes.items()]
        result = {"attestation": {"bundle": {"example": 1}},
                  "verificationResult": {"statement": {"subject": subjects}}}
        with patch.object(subprocess, "check_output", return_value=json.dumps([result])) as verify:
            bundle = proof.verified_bundle(self.folder, hashes, TAG, SHA)
            self.assertEqual(bundle, {"example": 1})
            args = verify.call_args.args[0]
            for flag, value in (("--repo", "ricn/encrypter"), ("--source-digest", SHA),
                                ("--source-ref", "refs/tags/" + TAG),
                                ("--signer-workflow", "ricn/encrypter/.github/workflows/release-candidate.yml")):
                self.assertEqual(args[args.index(flag) + 1], value)
            self.assertIn("--deny-self-hosted-runners", args)
            self.assertNotIn("--bundle", args)
            subjects.pop(0)
            verify.return_value = json.dumps([result])
            with self.assertRaises(ValueError):
                proof.verified_bundle(self.folder, hashes, TAG, SHA)

    def test_forgeries_must_be_rejected_and_original_must_pass(self):
        archive = next(self.folder.glob("*.zip"))
        before = digest(archive)

        def run(args, **kwargs):
            changed = digest(Path(args[3])) != before
            wrong_identity = args[args.index("--signer-workflow") + 1] != proof.WORKFLOW
            self.assertIn("--bundle", args)
            return subprocess.CompletedProcess(args, int(changed or wrong_identity))

        with patch.object(subprocess, "run", side_effect=run) as verify, patch("builtins.print"):
            proof.verify_package(archive, TAG, SHA)
            self.assertEqual(verify.call_count, 3)
        self.assertEqual(digest(archive), before)
        for status in (0, 1, 2):
            with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], status)), \
                 self.assertRaises(ValueError):
                proof.verify_package(archive, TAG, SHA)


if __name__ == "__main__":
    unittest.main()
