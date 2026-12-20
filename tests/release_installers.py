"""Build native Desktop installers from the verified ZIP payload, without recompiling."""

import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
UPGRADE_MARKER = b"Mooseoft installer upgrade fixture"
PACKAGING = ROOT / "apps/desktop/packaging"
ENTRY = PACKAGING / "com.mooseoft.encrypter.desktop"
ICON = ROOT / "apps/desktop/assets/Mooseoft.png"

# Runtime names differ even for identical shared libraries. A desktop session
# supplies the portal backend, a Vulkan driver and (optionally) Secret Service.
LINUX = {
    ".deb": ("deb", [
        "libc6 (>= 2.39)", "libgcc-s1", "libxcb1", "libfreetype6", "libfontconfig1",
        "libxkbcommon-x11-0", "libx11-xcb1", "libxcb-randr0", "libxcb-shape0",
        "libxcb-xfixes0", "libwayland-client0", "libwayland-cursor0", "libvulkan1",
        "xdg-desktop-portal",
    ]),
    ".rpm": ("rpm", [
        "glibc >= 2.39", "libgcc", "libxcb", "freetype", "fontconfig", "libxkbcommon-x11",
        "libX11-xcb", "libwayland-client", "libwayland-cursor", "vulkan-loader",
        "xdg-desktop-portal",
    ]),
    ".pkg.tar.zst": ("archlinux", [
        "glibc>=2.39", "gcc-libs", "libxcb", "freetype2", "fontconfig", "libxkbcommon-x11",
        "libx11", "wayland", "vulkan-icd-loader", "xdg-desktop-portal",
    ]),
}


def extensions(target):
    if target.endswith("-linux-gnu"):
        return tuple(LINUX)
    if target.endswith("-windows-msvc"):
        return ("-Setup.exe",)
    if target == "aarch64-apple-darwin":
        return (".dmg",)
    raise ValueError("Unsupported installer target")


def linux_config(binary, version, target, ext):
    def item(source, dest):
        return {"src": str(source), "dst": dest,
                "file_info": {"mode": 0o755 if source == binary else 0o644}}

    files = [
        item(binary, "/usr/bin/mooseoft-desktop"),
        item(ENTRY, "/usr/share/applications/" + ENTRY.name),
        item(ICON, "/usr/share/icons/hicolor/256x256/apps/com.mooseoft.encrypter.png"),
    ]
    for notice in ("LICENSE", "DM-Sans-LICENSE.txt", "Lucide-LICENSE.txt"):
        files.append(item(binary.parent / notice, "/usr/share/licenses/mooseoft-desktop/" + notice))
    arch = {"aarch64": "arm64", "x86_64": "amd64"}[target.split("-")[0]]
    # nFPM's Arch writer drops the prerelease field without an epoch. Keep it
    # in pkgver (which cannot contain hyphens), e.g. 1.0.0rc.1 before 1.0.0.
    if ext == ".pkg.tar.zst":
        core, _, pre = version.partition("-")
        if pre and not pre[0].isalpha():
            pre = "pre" + pre
        version = core + pre.replace("-", "_")
    return {
        "name": "mooseoft-desktop", "version": version, "release": "1",
        "version_schema": "none" if ext == ".pkg.tar.zst" else "semver",
        "platform": "linux", "arch": arch, "license": "Apache-2.0",
        "archlinux": {"packager": "Mooseoft"},
        "maintainer": "Mooseoft <ricn@users.noreply.github.com>",
        "homepage": "https://github.com/ricn/encrypter",
        "description": "Mooseoft Encrypter desktop app for offline file encryption",
        "contents": files, "depends": LINUX[ext][1],
    }


def package(binary, version, target, ext, path):
    if ext in LINUX:
        config = binary.parent.parent / "nfpm.json"
        config.write_text(json.dumps(linux_config(binary, version, target, ext)), encoding="utf-8")
        subprocess.run(["nfpm", "package", "--config", config, "--packager", LINUX[ext][0],
                        "--target", path], check=True)
    elif ext == "-Setup.exe":
        architecture = "arm64" if target.startswith("aarch64-") else "x64os"
        subprocess.run([ROOT / "target/release-tools/inno/ISCC.exe", "/Q", "/NI", f"/DNativeArch={architecture}",
                        f"/DProductVersion={version}", f"/DPayload={binary.parent}",
                        f"/O{path.parent}", f"/F{path.stem}", PACKAGING / "windows.iss"], check=True)
    elif ext == ".dmg":
        bundle = binary.parents[2]
        source = path.parent.parent / "image"
        source.mkdir()
        shutil.copytree(bundle, source / bundle.name)
        (source / "Applications").symlink_to("/Applications", target_is_directory=True)
        subprocess.run(["hdiutil", "create", "-volname", "Mooseoft Encrypter", "-fs", "HFS+",
                        "-srcfolder", source, "-format", "UDZO", path], check=True, timeout=180)
    else:
        raise ValueError("Unsupported installer format")


def build_installers(binary, version, target, output, stem):
    for ext in extensions(target):
        path = output / (stem + ext)
        package(binary, version, target, ext, path)
        yield path


# Pin the clean test systems. The official Arch image is x86-64 only.
IMAGES = {
    "deb": "ubuntu:24.04@sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18",
    "rpm": "fedora:44@sha256:15da97ed9aa94dd3d92c3925eb89520f6c80e07ea7ee24cba848d1f8b6912b3e",
    "archlinux": "archlinux@sha256:41533ff3bb032b592d715e3b9cb77853bb2135778af096eb618cec6e80eac08c",
    "archlinuxarm": "menci/archlinuxarm@sha256:0b8a9759edb1ff9924d40249014e4137fd0e7fd0b3466ae609f916983c351c35",
}


def check_installers(cli, desktop, output, target):
    if not target.endswith("-apple-darwin"):
        # Never ship this fixture. A successful no-op upgrade must fail the
        # installed file comparison, even if the package manager returns zero.
        fixture = output.parent / "previous-payload"
        shutil.copytree(desktop.parent, fixture, ignore=shutil.ignore_patterns(desktop.name))
        marker = fixture / desktop.name
        marker.write_bytes(UPGRADE_MARKER)

    for ext in extensions(target):
        [installer] = output.glob("*" + ext)
        print("Checking install, upgrade and removal of", installer.name, flush=True)
        if ext == ".dmg":
            subprocess.run([sys.executable, "-B", ROOT / "tests/installer_check.py",
                            cli, desktop, installer], check=True, timeout=240)
            continue

        previous = output.parent / ("previous" + ext)
        package(marker, "0.0.0", target, ext, previous)
        if ext == "-Setup.exe":
            subprocess.run([sys.executable, "-B", ROOT / "tests/installer_check.py",
                            cli, desktop, installer, previous], check=True, timeout=300)
            continue

        kind = LINUX[ext][0]
        image = "archlinuxarm" if kind == "archlinux" and target.startswith("aarch64-") else kind
        inputs = {
            "/tests": ROOT / "tests",
            "/testdata/identity/recovery-v1.json": ROOT / "testdata/identity/recovery-v1.json",
            "/input/mooseoft": cli,
            "/input/desktop": desktop.parent,
            "/input/entry": ENTRY, "/input/icon": ICON,
            "/input/previous" + ext: previous, "/input/candidate" + ext: installer,
        }
        mounts = [arg for dest, path in inputs.items() for arg in ("-v", f"{path}:{dest}:ro")]
        subprocess.run(["docker", "run", "--rm", *mounts, IMAGES[image], "bash",
                        "/tests/installer_linux.sh", kind], check=True, timeout=900)
