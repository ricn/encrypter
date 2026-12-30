"""Offline checks for the release-candidate inventory and package boundary."""

import hashlib
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import release_candidate as rc


def executable_header(target):
    arm = target.startswith("aarch64-")
    if target.endswith("linux-gnu"):
        return b"\x7fELF\x02\x01".ljust(18, b"\0") + (183 if arm else 62).to_bytes(2, "little")
    if target.endswith("windows-msvc"):
        return (b"MZ".ljust(60, b"\0") + (64).to_bytes(4, "little") + b"PE\0\0"
                + (0xaa64 if arm else 0x8664).to_bytes(2, "little"))
    if target == "aarch64-apple-darwin":
        return bytes.fromhex("cffaedfe0c000001")
    raise AssertionError(target)


def package(name, version="1", local=False):
    return {"id": name, "name": name, "version": version,
            "source": None if local else rc.REGISTRY,
            "manifest_path": str(rc.ROOT / "compat" / name / "Cargo.toml")}


class InventoryTests(unittest.TestCase):
    def setUp(self):
        self.setup_client("mooseoft", package("rpassword", local=True), package("real"))

    def setup_client(self, client, *compiled):
        self.client = client
        packages = [package(client, local=True), *compiled, package("optional"), package("test-only")]
        self.metadata = {
            "packages": packages,
            "workspace_members": [client],
            "resolve": {"root": client, "nodes": [
                {"id": p["id"], "deps": []} for p in packages
            ]},
        }
        self.metadata["resolve"]["nodes"][0]["deps"] = [
            {"pkg": p["id"], "dep_kinds": [{"kind": "dev" if p["id"] == "test-only" else None}]}
            for p in packages[1:]
        ]
        self.actual = {client} | {p["id"] for p in compiled}
        self.embedded = {"packages": [
            {"name": p["name"], "version": p["version"],
             "source": "crates.io" if p["source"] else "local"}
            for p in packages if p["id"] in self.actual
        ]}
        self.embedded["packages"][0]["root"] = True

    def inventory(self):
        return rc.check_inventory(self.client, self.metadata, self.actual, self.embedded)

    def test_only_compiled_packages_enter_sbom_and_local_patches_are_distinct(self):
        components = {p["name"]: p for p in self.inventory()}
        self.assertEqual(set(components), self.actual)
        self.assertEqual(components["real"]["purl"], "pkg:cargo/real@1")
        self.assertNotIn("purl", components["rpassword"])
        self.assertIn("compat/rpassword", json.dumps(components))
        self.assertNotIn(str(rc.ROOT), json.dumps(components))

    def test_resolution_only_package_must_not_appear_in_the_binary(self):
        optional = {"name": "optional", "version": "1", "source": "crates.io"}
        self.embedded["packages"].append(optional)
        with self.assertRaises(ValueError):
            self.inventory()
        self.actual.add("optional")
        self.assertIn("optional", {p["name"] for p in self.inventory()})
        self.embedded["packages"].pop()
        with self.assertRaises(ValueError):
            self.inventory()

    def test_missing_wrong_version_source_or_root_fails(self):
        for field, value in [("version", "2"), ("source", "crates.io"), ("root", True)]:
            with self.subTest(field=field), patch.dict(self.embedded["packages"][1], {field: value}):
                with self.assertRaises(ValueError):
                    self.inventory()
        self.embedded["packages"].pop(2)
        with self.assertRaises(ValueError):
            self.inventory()

    def test_unrelated_or_duplicate_entries_fail(self):
        for name in ("test-only", "real"):
            with self.subTest(name=name), patch.dict(self.embedded):
                self.embedded["packages"] = self.embedded["packages"] + [
                    {"name": name, "version": "1", "source": "crates.io"}]
                with self.assertRaises(ValueError):
                    self.inventory()

    def test_wrong_patch_directory_or_missing_compiled_patch_fails(self):
        with patch.dict(self.metadata["packages"][1], manifest_path="/tmp/other/Cargo.toml"):
            with self.assertRaises(ValueError):
                self.inventory()
        self.actual.remove("rpassword")
        with self.assertRaises(ValueError):
            self.inventory()

    def test_compiler_output_must_be_accounted_for(self):
        self.actual.add("test-only")
        with self.assertRaises(ValueError):
            self.inventory()

    def test_guest_candidate_cannot_enter_either_release_executable(self):
        for client in ("mooseoft", rc.DESKTOP):
            self.setup_client(client, package("mooseoft-app", local=True))
            self.metadata["workspace_members"].append("mooseoft-app")
            for enabled in (None, client, "mooseoft-app"):
                artifacts = [
                    {"reason": "compiler-artifact", "package_id": name, "fresh": True,
                     "features": ["guest-candidate"] if enabled == name else [],
                     "executable": client if name == client else None}
                    for name in ("mooseoft-app", client)
                ]
                output = "\n".join(map(json.dumps, artifacts))
                with (self.subTest(client=client, enabled=enabled),
                      patch.object(subprocess, "check_output", side_effect=[json.dumps(self.metadata), output]),
                      patch.object(rc, "read_inventory") as read,
                      patch.object(rc, "check_inventory", return_value=[{"name": client, "version": "1"}]),
                      patch.object(rc, "native_components", return_value=[]),
                      patch.object(rc, "desktop_assets", return_value=[])):
                    if enabled:
                        with self.assertRaisesRegex(ValueError, "guest-candidate"):
                            rc.build(client, "x86_64-unknown-linux-gnu")
                        read.assert_not_called()
                    else:
                        self.assertEqual(rc.build(client, "x86_64-unknown-linux-gnu")[0], Path(client))

    def test_unreviewed_local_replacement_is_not_a_workspace_package(self):
        self.metadata["packages"][2]["source"] = None
        self.embedded["packages"][2]["source"] = "local"
        with self.assertRaises(ValueError):
            self.inventory()

    def test_only_windows_inventories_the_embedded_icon(self):
        for platform in ("win32", "linux", "darwin"):
            with self.subTest(platform=platform), patch.object(rc.sys, "platform", platform):
                names = {item["name"] for item in rc.desktop_assets({})}
                self.assertEqual("Mooseoft.ico" in names, platform == "win32")

    def test_desktop_inventories_registry_kit_and_gpui_pre_macros_without_a_patch(self):
        dependencies = [package("gpui", "0.3.0"), package("gpui-pre-macros", "0.3.16"),
                        package("gpui-kit-assets", "1.1.0")]
        self.setup_client(rc.DESKTOP, *dependencies)
        components = {p["name"]: p for p in self.inventory()}
        self.assertEqual(set(components), self.actual)
        for p in dependencies:
            self.assertEqual(components[p["name"]]["purl"], f"pkg:cargo/{p['name']}@{p['version']}")

    def test_desktop_rejects_local_patches_including_the_retired_shim(self):
        for name in ("gpui-pre", "rpassword"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "Unrecognized local package"):
                self.setup_client(rc.DESKTOP, package(name, local=True))
                self.inventory()

    def test_mac_desktop_inventories_only_the_expected_camera_library(self):
        self.setup_client(rc.DESKTOP, package("aws-lc-sys", "0.48.0"))

        def build(target, libraries):
            messages = [
                {"reason": "compiler-artifact", "package_id": rc.DESKTOP, "executable": "desktop"},
                {"reason": "compiler-artifact", "package_id": "aws-lc-sys"},
                {"reason": "build-script-executed", "package_id": "aws-lc-sys",
                 "linked_libs": ["static=crypto"]},
                {"reason": "build-script-executed", "package_id": rc.DESKTOP,
                 "linked_libs": ["framework=Vision", *libraries]},
            ]
            outputs = [json.dumps(self.metadata), "\n".join(map(json.dumps, messages))]
            with patch.object(subprocess, "check_output", side_effect=outputs), \
                 patch.object(rc, "read_inventory", return_value=self.embedded):
                return rc.build(rc.DESKTOP, target)[3]

        mac = "aarch64-apple-darwin"
        camera = "static=device_camera"
        components = build(mac, [camera])
        library, = [c for c in components if c["name"] == "device_camera"]
        self.assertEqual(library["type"], "library")
        self.assertEqual(library["version"], "1")
        self.assertIn("src/device_code/camera.m", library["description"])
        for target, links in [(mac, []), (mac, [camera, "static=extra"]),
                              ("x86_64-unknown-linux-gnu", [camera])]:
            with self.subTest(target=target, links=links), self.assertRaisesRegex(ValueError, rc.DESKTOP):
                build(target, links)

    def test_only_linux_embeds_the_desktop_png(self):
        for platform in ("linux", "darwin", "win32"):
            with self.subTest(platform=platform), patch.object(rc.sys, "platform", platform):
                assets = rc.desktop_assets({})
                self.assertEqual("Mooseoft.png" in {item["name"] for item in assets},
                                 platform == "linux")


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.source = self.root / "mooseoft"
        self.source.write_bytes(b"synthetic executable")
        self.source.chmod(0o755)
        self.archive = self.root / "candidate.zip"
        self.files = {"mooseoft": self.source, "LICENSE": rc.ROOT / "LICENSE"}
        rc.write_package(self.archive, self.files)

    def test_extracted_executable_and_archive_have_separate_hashes(self):
        dest = self.root / "out"
        rc.verify_package(self.archive, self.files, dest)
        binary = dest / "mooseoft"
        self.assertEqual(binary.read_bytes(), self.source.read_bytes())
        self.assertEqual((dest / "LICENSE").read_bytes(), self.files["LICENSE"].read_bytes())
        bom = rc.sbom(self.archive, binary, "1.0", "target", "a" * 40, [])
        self.assertEqual(bom["specVersion"], "1.6")
        self.assertEqual(bom["bomFormat"], "CycloneDX")
        for path, component in [(self.archive, bom["metadata"]["component"]),
                                (binary, bom["components"][0])]:
            self.assertEqual(component["hashes"], [
                {"alg": "SHA-256", "content": hashlib.sha256(path.read_bytes()).hexdigest()}])
        self.assertNotIn(str(self.root), json.dumps(bom))

    def test_changed_bytes_and_extra_members_are_rejected(self):
        original = self.source.read_bytes()
        for replacement in (original[:-1], original.upper()):
            self.source.write_bytes(replacement)
            with self.assertRaises(ValueError):
                rc.verify_package(self.archive, self.files, self.root / "changed")
        self.source.write_bytes(original)
        with ZipFile(self.archive, "a") as archive:
            archive.writestr("../escaped", b"unwanted")
        with self.assertRaises(ValueError):
            rc.verify_package(self.archive, self.files, self.root / "extra")
        self.assertFalse((self.root / "escaped").exists())

    def test_audit_checks_extracted_bytes_and_propagates_scan_failure(self):
        binary = self.root / "extracted" / "mooseoft"
        with patch.object(rc, "read_inventory", return_value={"packages": []}) as read, \
             patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(1, "audit")) as run:
            with self.assertRaises(subprocess.CalledProcessError):
                rc.audit(binary, {"packages": []})
            read.assert_called_once_with(binary)
            self.assertIn(binary, run.call_args.args[0])
            self.assertTrue(run.call_args.kwargs["check"])

    def test_vendored_libraries_follow_static_linkage_and_provider_versions(self):
        static = {"aws-lc-sys", "libdbus-sys"}
        versions = {"aws-lc-sys": "0.48.0", "libdbus-sys": "0.2.7", "freetype-sys": "0.20.1"}
        # A wrapper update must also review the native version reported in the SBOM.
        self.assertIn('name = "aws-lc-sys"\nversion = "' + versions["aws-lc-sys"] + '"',
                      (rc.ROOT / "Cargo.lock").read_text())
        components = rc.native_components(versions, static)
        self.assertEqual(next(p["version"] for p in components if p["name"] == "AWS-LC"), "5.16.0")
        names = {p["name"] for p in components}
        self.assertEqual(names, {"AWS-LC", "libdbus"})
        versions["wayland-backend"] = "0.3.17"
        static.add("wayland-backend")
        self.assertIn("Wayland client and server logging shims",
                      {p["name"] for p in rc.native_components(versions, static)})
        static.add("freetype-sys")
        self.assertIn("FreeType", {p["name"] for p in rc.native_components(versions, static)})
        for change in ({"aws-lc-sys": "0.49.0"}, {"unknown": "1"}):
            with self.assertRaises(ValueError):
                rc.native_components({**versions, **change}, static | change.keys())

    def test_windows_visual_studio_discovery_is_a_build_tool(self):
        versions = {"aws-lc-sys": "0.48.0", "vswhom-sys": "0.1.3"}
        components = rc.native_components(versions, set(versions))
        helper = next(p for p in components if p["name"] == "vswhom")
        self.assertEqual(helper["version"], "1")
        self.assertEqual(helper["scope"], "excluded")
        self.assertIn("vswhom-sys 0.1.3", helper["description"])
        versions["vswhom-sys"] = "0.1.4"
        with self.assertRaisesRegex(ValueError, "vswhom-sys"):
            rc.native_components(versions, set(versions))

    def test_linux_and_windows_packages_include_only_expected_notices(self):
        for suffix, platform in [("", "linux"), (".exe", "win32")]:
            for client in ["mooseoft", "mooseoft-desktop"]:
                with self.subTest(client=client, platform=platform):
                    binary = self.root / (client + suffix)
                    binary.write_bytes(b"synthetic executable")
                    with patch.object(rc.sys, "platform", platform):
                        files, name = rc.package_files(client, binary)
                    self.assertEqual(name, binary.name)
                    expected = {name, "LICENSE"}
                    if client == "mooseoft-desktop":
                        expected.update({"DM-Sans-LICENSE.txt", "Lucide-LICENSE.txt"})
                    self.assertEqual(set(files), expected)

    def test_changed_metadata_after_signing_fails(self):
        with patch.object(rc, "read_inventory", return_value={"packages": []}):
            with self.assertRaises(ValueError):
                rc.audit(self.source, {"packages": [{"name": "missing"}]})

    def test_wrong_cpu_is_rejected_before_launch_even_with_emulation(self):
        for target in ("aarch64-unknown-linux-gnu", "aarch64-pc-windows-msvc"):
            self.source.write_bytes(executable_header(target.replace("aarch64", "x86_64")))
            with self.subTest(target=target), patch.object(rc.sys, "platform", rc.TARGETS[target][0]), \
                 patch.object(rc, "audit"), patch.object(subprocess, "run") as run:
                with self.assertRaisesRegex(ValueError, "architecture"):
                    rc.check_executable(rc.DESKTOP, self.source, {}, "1", "2", target, "abc")
                run.assert_not_called()

    def test_truncated_or_malformed_executable_headers_are_rejected(self):
        for target in rc.TARGETS:
            header = executable_header(target)
            for bad in (b"", header[:-1], b"!" + header[1:]):
                with self.subTest(target=target), self.assertRaisesRegex(ValueError, "format"):
                    rc.check_architecture(BytesIO(bad), target)
        stream = BytesIO(b"MZ".ljust(60, b"\0") + b"\xff" * 8192)
        with self.assertRaisesRegex(ValueError, "format"):
            rc.check_architecture(stream, "aarch64-pc-windows-msvc")
        self.assertEqual(stream.tell(), 4096)

    def test_only_the_requested_native_host_can_produce_a_release(self):
        target = "aarch64-pc-windows-msvc"
        with patch.dict(os.environ, MOOSEOFT_RELEASE_TARGET=target), \
             patch.object(rc.sys, "platform", "win32"), patch.object(subprocess, "check_output") as rustc:
            rustc.return_value = target
            self.assertEqual(rc.native_target(), target)
            for wrong in ("x86_64-pc-windows-msvc", "aarch64-unknown-linux-gnu", "unknown"):
                rustc.return_value = wrong
                with self.assertRaises(ValueError):
                    rc.native_target()

    def test_linux_executables_must_load_on_ubuntu_24_04(self):
        target = "x86_64-unknown-linux-gnu"
        self.source.write_bytes(executable_header(target))
        for client in ("mooseoft", rc.DESKTOP):
            with self.subTest(client=client), patch.object(rc.sys, "platform", "linux"), \
                 patch.object(rc, "audit"), patch.object(rc, "check_build_details"), \
                 patch.object(subprocess, "run"), patch.object(subprocess, "check_output") as read:
                def check():
                    rc.check_executable(client, self.source, {}, "1", "2", target, "abc")

                baseline = "Name: GLIBC_2.9  Flags: none\nName: GLIBC_2.39  Flags: none"
                read.return_value = baseline
                check()
                for extra in ("2.43", "2.39.1", "3.0"):
                    read.return_value = f"Name: GLIBC_{extra}  Flags: none\n{baseline}"
                    with self.assertRaisesRegex(ValueError, "GLIBC_"):
                        check()
                read.return_value = "No version information found"
                with self.assertRaisesRegex(ValueError, "GLIBC"):
                    check()

    def test_linux_launch_checks_the_extracted_desktop_before_accepting_it(self):
        built = (self.source, {}, "1.0", [])
        stage = self.root / "stage"
        with patch.object(rc.sys, "platform", "linux"), \
             patch.dict(os.environ, MOOSEOFT_BUILD_NUMBER="42.1"), \
             patch.object(rc, "build", return_value=built), patch.object(rc, "check_executable"), \
             patch.object(subprocess, "run", side_effect=subprocess.TimeoutExpired("launch", 60)) as run:
            with self.assertRaises(subprocess.TimeoutExpired):
                rc.candidate(rc.DESKTOP, "target", "abc", stage, self.root)
            self.assertEqual(run.call_args.args[0][-1], stage / "extracted" / self.source.name)
            self.assertTrue(run.call_args.kwargs["check"])
            self.assertFalse(Path(run.call_args.kwargs["env"]["HOME"]).exists())

    def test_extracted_cli_must_identify_the_requested_revision(self):
        report = "Version 1.0\nBuild 42.1\nSource revision abc\nTarget host\nProfile release\n"
        with patch.object(subprocess, "check_output", return_value=report) as about:
            rc.check_build_details(self.source, "1.0", "42.1", "host", "abc")
            for wrong in ("def", "abc (modified)"):
                about.return_value = report.replace("abc", wrong)
                with self.assertRaises(ValueError):
                    rc.check_build_details(self.source, "1.0", "42.1", "host", "abc")

    def test_failed_second_client_leaves_no_candidate_or_partial_manifest(self):
        def partial_run(client, target, revision, stage, output):
            if client == rc.DESKTOP:
                raise ValueError("Desktop audit failed")
            (output / "first.zip").write_bytes(b"synthetic")

        with patch.object(rc, "ROOT", self.root), patch.object(os, "chdir"), \
             patch.dict(os.environ, MOOSEOFT_BUILD_NUMBER="42.1", GITHUB_SHA="abc"), \
             patch.object(subprocess, "check_output", side_effect=["abc", b""]), \
             patch.object(rc, "native_target", return_value="aarch64-apple-darwin"), \
             patch.object(rc, "candidate", side_effect=partial_run):
            with self.assertRaisesRegex(ValueError, "Desktop audit failed"):
                rc.main()
            self.assertEqual(list((self.root / "target/candidates").iterdir()), [])

    def test_failed_arm_exchange_prevents_publication_of_both_packages(self):
        for target in ("aarch64-unknown-linux-gnu", "aarch64-pc-windows-msvc"):
            with self.subTest(target=target), patch.object(rc, "ROOT", self.root), \
                 patch.object(os, "chdir"), patch.object(rc, "native_target", return_value=target), \
                 patch.dict(os.environ, MOOSEOFT_BUILD_NUMBER="42.1", GITHUB_SHA="abc"), \
                 patch.object(subprocess, "check_output", side_effect=["abc", b""]), \
                 patch.object(rc, "candidate", side_effect=["cli", "desktop"]), \
                 patch.object(rc, "exchange", side_effect=ValueError("exchange failed")) as exchange:
                with self.assertRaisesRegex(ValueError, "exchange failed"):
                    rc.main()
                exchange.assert_called_once_with("cli", "desktop")
                self.assertEqual(list((self.root / "target/candidates").iterdir()), [])

    def test_audit_only_checks_both_builds_without_making_packages(self):
        self.source.write_bytes(executable_header("aarch64-apple-darwin"))
        built = (self.source, {"packages": []}, "1.0", [])
        with patch.object(rc, "ROOT", self.root), patch.object(os, "chdir"), \
             patch.object(rc.sys, "platform", "darwin"), \
             patch.dict(os.environ, MOOSEOFT_BUILD_NUMBER="42.1", GITHUB_SHA="abc"), \
             patch.object(subprocess, "check_output", side_effect=["abc", b""]), \
             patch.object(rc, "native_target", return_value="aarch64-apple-darwin"), \
             patch.object(rc, "build", return_value=built) as build, patch.object(rc, "audit") as audit, \
             patch.object(rc, "check_build_details") as about, patch.object(subprocess, "run") as run:
            rc.main(audit_only=True)
            self.assertEqual([c.args[0] for c in build.call_args_list], ["mooseoft", rc.DESKTOP])
            self.assertEqual(audit.call_count, 2)
            about.assert_called_once_with(self.source, "1.0", "42.1", "aarch64-apple-darwin", "abc")
            run.assert_called_once_with([self.source, "--version"], check=True)
            self.assertFalse((self.root / "target/candidates").exists())


if __name__ == "__main__":
    unittest.main()
