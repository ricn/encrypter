"""Offline release checks. Native installer transactions run in the candidate jobs."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installer_check as lifecycle
import release_candidate as rc
import release_provenance as proof
import release_installers as installers


class InstallerTests(unittest.TestCase):
    def test_exact_installer_matrix_including_both_arch_targets(self):
        downloads = set()
        for target in rc.TARGETS:
            names = proof.names("v1.2.3-rc.1", "9.2", target)
            stem = f"mooseoft-desktop-1.2.3-rc.1-9.2-{target}"
            if "linux" in target:
                extensions = (".deb", ".rpm", ".pkg.tar.zst")
            elif "windows" in target:
                extensions = ("-Setup.exe",)
            else:
                extensions = (".dmg",)
            self.assertEqual(names[3], stem + ".zip")
            self.assertEqual(names[-1], "SHA256SUMS-" + target)
            self.assertEqual(set(names[4:-1]), {
                stem + ext + suffix for ext in extensions for suffix in ("", ".cdx.json")
            })
            downloads.update(n for n in names[:-1] if not n.endswith(".json"))
        self.assertEqual(len(downloads), 19)

    def test_linux_payload_is_system_wide_and_arch_prereleases_remain_distinct(self):
        for cpu, arch in (("x86_64", "amd64"), ("aarch64", "arm64")):
            for ext in (".deb", ".rpm", ".pkg.tar.zst"):
                config = installers.linux_config(Path("payload/mooseoft-desktop"), "1.0.0-rc.2",
                                                 cpu + "-unknown-linux-gnu", ext)
                self.assertEqual(config["arch"], arch)
                if ext == ".pkg.tar.zst":
                    self.assertEqual(config["version"], "1.0.0rc.2")
                    self.assertIn("glibc>=2.39", config["depends"])
                paths = {f["dst"]: f["file_info"]["mode"] for f in config["contents"]}
                self.assertEqual(paths.pop("/usr/bin/mooseoft-desktop"), 0o755)
                self.assertEqual(len(paths), 5)
                self.assertIn("/usr/share/applications/com.mooseoft.encrypter.desktop", paths)
                self.assertTrue(all(path.startswith("/usr/share/") and mode == 0o644
                                    for path, mode in paths.items()))
                self.assertIn("xdg-desktop-portal", config["depends"])

    def test_a_no_op_upgrade_cannot_pass_the_installed_file_comparison(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            desktop = folder / "extracted" / "mooseoft-desktop.exe"
            desktop.parent.mkdir()
            desktop.write_bytes(b"audited desktop")
            (desktop.parent / "LICENSE").write_bytes(b"notice")
            output = folder / "packages"
            output.mkdir()
            (output / "desktop-Setup.exe").touch()
            with patch.object(installers, "package") as package, patch.object(installers.subprocess, "run"):
                installers.check_installers(folder / "cli.exe", desktop, output, "aarch64-pc-windows-msvc")
            previous, version, _, _, path = package.call_args.args
            self.assertEqual(version, "0.0.0")
            self.assertNotEqual(path.parent, output)
            self.assertEqual(previous.name, desktop.name)
            self.assertNotEqual(previous.read_bytes(), desktop.read_bytes())
            self.assertEqual(desktop.read_bytes(), b"audited desktop")
            self.assertEqual((previous.parent / "LICENSE").read_bytes(), b"notice")

    def test_setup_inventory_tracks_the_pinned_runtime_and_correct_native_arch(self):
        for cpu, arch in (("x86_64", "x64os"), ("aarch64", "arm64")):
            with patch.object(installers.subprocess, "run") as compile_setup:
                [path] = installers.build_installers(
                    Path("payload/app.exe"), "1.0.0", cpu + "-pc-windows-msvc", Path("out"), "desktop")
                self.assertIn("/DNativeArch=" + arch, compile_setup.call_args.args[0])
            self.assertEqual(path.name, "desktop-Setup.exe")
            extra = rc.installer_components(path)
            self.assertEqual(len(extra), 1)
            self.assertEqual(extra[0]["name"], "Inno Setup")
            script = (installers.ROOT / "tests/install-release-tools.sh").read_text()
            self.assertIn(f"innosetup-{extra[0]['version']}-x86.exe", script)

    def test_both_cli_and_desktop_archives_survive_uninstall(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            installed = folder / "installed"
            original = folder / "audited"
            original.write_bytes(b"audited desktop")

            def command(owner, operation, path, *args, **kwargs):
                if operation == "encrypt":
                    args[-1].write_bytes(b"CLI archive")
                else:
                    return (folder / "sample").read_bytes()

            def encrypt(app, home, source, dest):
                self.assertEqual(app.read_bytes(), original.read_bytes())
                self.assertEqual(home, folder / "profile")
                self.assertEqual(source, folder / "sample")
                dest.write_bytes(b"Desktop archive")

            def remove():
                installed.unlink()
                (folder / "desktop.moose").write_bytes(b"changed")

            installed.write_bytes(installers.UPGRADE_MARKER)
            with patch.object(lifecycle.sys, "platform", "win32"), patch.object(lifecycle, "enroll"), \
                 patch.object(lifecycle, "device", return_value="same"), patch.object(lifecycle, "command"), \
                 patch.object(lifecycle, "run", side_effect=command), \
                 patch.object(lifecycle, "desktop_encrypt", side_effect=encrypt), \
                 self.assertRaisesRegex(ValueError, "archive changed"):
                lifecycle.exercise(folder, "cli", installed, {installed: original},
                                   lambda: installed.write_bytes(original.read_bytes()), remove)

    def test_installer_check_failure_prevents_candidate_publication(self):
        with tempfile.TemporaryDirectory() as work, patch.object(rc, "ROOT", Path(work)), \
             patch.object(rc.os, "chdir"), patch.dict(rc.os.environ, MOOSEOFT_BUILD_NUMBER="8.1",
                                                       GITHUB_SHA="abc"), \
             patch.object(rc.subprocess, "check_output", side_effect=["abc", b""]), \
             patch.object(rc, "native_target", return_value="aarch64-apple-darwin"), \
             patch.object(rc, "candidate", side_effect=["cli", "desktop"]), \
             patch.object(rc, "check_installers", side_effect=ValueError("upgrade failed")):
            with self.assertRaisesRegex(ValueError, "upgrade failed"):
                rc.main()
            self.assertEqual(list((rc.ROOT / "target/candidates").iterdir()), [])

    def test_installer_sbom_binds_final_bytes_to_the_audited_executable(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            stage = folder / "stage"
            binary = folder / rc.DESKTOP
            binary.write_bytes(b"audited")
            target = "aarch64-unknown-linux-gnu"
            with patch.object(rc, "build", return_value=(binary, {}, "1.2.3", [])), \
                 patch.object(rc, "check_executable"), patch.object(rc.subprocess, "run"), \
                 patch.object(rc.sys, "platform", "linux"), \
                 patch.dict(rc.os.environ, MOOSEOFT_BUILD_NUMBER="9.2"), \
                 patch.object(rc, "build_installers") as build:
                def package(extracted, version, target, output, stem):
                    self.assertEqual(extracted.read_bytes(), binary.read_bytes())
                    for ext in (".deb", ".rpm", ".pkg.tar.zst"):
                        path = output / (stem + ext)
                        path.write_bytes(b"final" + ext.encode())
                        yield path
                build.side_effect = package
                rc.candidate(rc.DESKTOP, target, "abc", stage, folder)
            for ext in (".deb", ".rpm", ".pkg.tar.zst"):
                path = folder / f"mooseoft-desktop-1.2.3-9.2-{target}{ext}"
                doc = json.loads(path.with_name(path.name + ".cdx.json").read_bytes())
                self.assertEqual(doc["metadata"]["component"]["hashes"], rc.file_component(path)["hashes"])
                self.assertIn(rc.file_component(binary), doc["components"])
                self.assertIn(rc.file_component(installers.ENTRY), doc["components"])


if __name__ == "__main__":
    unittest.main()
