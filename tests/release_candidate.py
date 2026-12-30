"""Build and audit local release candidates. Never publish or use signing credentials."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import quote
from zipfile import ZIP_DEFLATED, ZipFile

from release_exchange import exchange
from release_installers import ENTRY, LINUX, build_installers, check_installers

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "apps/desktop/assets"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
DESKTOP = "mooseoft-desktop"
BUNDLE = "Mooseoft Encrypter.app"
BUNDLE_EXECUTABLE = f"{BUNDLE}/Contents/MacOS/Mooseoft Encrypter"

# A target triple identifies one native job, its output, and its executable format.
TARGETS = {
    "aarch64-apple-darwin": ("darwin", 0x0100000C),
    "aarch64-unknown-linux-gnu": ("linux", 183),
    "x86_64-unknown-linux-gnu": ("linux", 62),
    "aarch64-pc-windows-msvc": ("win32", 0xAA64),
    "x86_64-pc-windows-msvc": ("win32", 0x8664),
}


def native_target():
    host = subprocess.check_output(["rustc", "--print", "host-tuple"], text=True).strip()
    if host not in TARGETS or TARGETS[host][0] != sys.platform:
        raise ValueError(f"Unsupported release host: {host}")
    if host != os.environ.get("MOOSEOFT_RELEASE_TARGET", host):
        raise ValueError(f"Rust host {host} does not match the requested release target")
    return host


def check_architecture(stream, target):
    # Check the bytes before launching. In particular Windows on ARM can run x64
    # programs transparently. Only inspect the first page, even inside a ZIP.
    platform, machine = TARGETS[target]
    header = stream.read(4096)
    if platform == "linux":
        valid = (header.startswith(b"\x7fELF\x02\x01")
                 and header[18:20] == machine.to_bytes(2, "little"))
    elif platform == "win32":
        offset = int.from_bytes(header[60:64], "little")
        valid = (header.startswith(b"MZ") and offset >= 64
                 and header[offset:offset+6] == b"PE\0\0" + machine.to_bytes(2, "little"))
    else:
        valid = header.startswith(b"\xcf\xfa\xed\xfe" + machine.to_bytes(4, "little"))
    if not valid:
        raise ValueError(f"Unexpected executable format or architecture for {target}")


def executable_name(client, target):
    platform, _ = TARGETS[target]
    if platform == "darwin" and client == DESKTOP:
        return BUNDLE_EXECUTABLE
    return client + (".exe" if platform == "win32" else "")


def resolved_packages(metadata):
    # Stable cargo-auditable follows non-dev edges of platform-filtered cargo
    # metadata. Workspace feature unification can include optional packages
    # which never produced a compiler artifact for this client.
    nodes = {p["id"]: p["deps"] for p in metadata["resolve"]["nodes"]}
    pending = [metadata["resolve"]["root"]]
    resolved = set()
    while pending:
        parent = pending.pop()
        if parent in resolved:
            continue
        resolved.add(parent)
        for edge in nodes[parent]:
            if any(k["kind"] != "dev" for k in edge["dep_kinds"]):
                pending.append(edge["pkg"])
    return resolved


def check_inventory(client, metadata, actual, embedded):
    packages = {p["id"]: p for p in metadata["packages"]}
    root = metadata["resolve"]["root"]
    resolved = resolved_packages(metadata)
    if root not in actual or not actual <= resolved or packages[root]["name"] != client:
        raise ValueError("Compiler output inconsistent with target resolution")

    patches = set() if client == DESKTOP else {"rpassword"}
    expected = set()
    components = []
    for package_id in sorted(resolved):
        p = packages[package_id]
        name, version = p["name"], p["version"]
        if p["source"] not in (None, REGISTRY):
            raise ValueError("Unexpected Cargo source")
        local = p["source"] is None
        expected.add((name, version, "local" if local else "crates.io", package_id == root))
        if package_id not in actual:
            continue
        component = {"type": "application" if package_id == root else "library",
                     "name": name, "version": version}
        if name in patches:
            patch = "compat/" + name
            if not local or Path(p["manifest_path"]) != ROOT / patch / "Cargo.toml":
                raise ValueError(f"Unexpected source for {name}")
            patches.remove(name)
            component["description"] = f"Local compatibility patch in {patch}"
        elif local:
            if package_id not in metadata["workspace_members"]:
                raise ValueError(f"Unrecognized local package {name}")
            component["description"] = "Local workspace package"
        else:
            component["purl"] = f"pkg:cargo/{name}@{quote(version, safe='')}"
        components.append(component)

    records = embedded["packages"]
    reported = {(p["name"], p["version"], p["source"], p.get("root", False)) for p in records}
    if patches or reported != expected or len(records) != len(resolved):
        raise ValueError("Embedded inventory or compatibility patches differ from locked target")
    print(f"{client}: {len(actual)} compiled packages, {len(resolved - actual)} resolution-only")
    return components


def stream_digest(stream):
    result = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        result.update(chunk)
    return result.hexdigest()


def digest(path):
    with path.open("rb") as stream:
        return stream_digest(stream)


def file_component(path):
    return {"type": "file", "name": path.name,
            "hashes": [{"alg": "SHA-256", "content": digest(path)}]}


def sbom(archive, binary, version, target, revision, components):
    package = file_component(archive)
    package["version"] = version
    package["properties"] = [{"name": "mooseoft:target", "value": target},
                             {"name": "mooseoft:revision", "value": revision}]
    return {"bomFormat": "CycloneDX", "specVersion": "1.6", "version": 1,
            "metadata": {"component": package},
            "components": [file_component(binary), *components]}


def write_package(archive, files):
    with ZipFile(archive, "x", ZIP_DEFLATED) as output:
        for name, path in sorted(files.items()):
            output.write(path, name)


def verify_package(archive, files, dest):
    # Only materialize known paths from our own staging directory.
    with ZipFile(archive) as package:
        if sorted(package.namelist()) != sorted(files):
            raise ValueError("Unexpected or duplicate ZIP members")
        for name, original in files.items():
            member = package.getinfo(name)
            if member.file_size != original.stat().st_size:
                raise ValueError("Package member size changed")
            extracted = dest / name
            extracted.parent.mkdir(parents=True, exist_ok=True)
            with package.open(name) as source, extracted.open("xb") as output:
                shutil.copyfileobj(source, output)
            if digest(extracted) != digest(original):
                raise ValueError("Package contents changed")
            if os.name != "nt":
                extracted.chmod((member.external_attr >> 16) & 0o777)


def read_inventory(binary):
    return json.loads(subprocess.check_output(["rust-audit-info", binary]))


def audit(binary, before):
    if read_inventory(binary) != before:
        raise ValueError("Dependency metadata changed during signing or packaging")
    subprocess.run(["cargo", "audit", "--deny", "unsound", "--deny", "yanked",
                    "bin", "--max-binary-size", "268435456", binary], check=True)


def native_components(versions, static):
    # Version declarations in aws-lc/include/openssl/base.h, vendor/dbus/configure.ac
    # and freetype2/include/freetype/freetype.h. Recheck when a wrapper changes.
    vendored = {
        ("aws-lc-sys", "0.48.0"): ("AWS-LC", "5.16.0"),
        ("libdbus-sys", "0.2.7"): ("libdbus", "1.14.4"),
        ("freetype-sys", "0.20.1"): ("FreeType", "2.13.2"),
        # Both log_shim.c files ship in the crate and use its version.
        ("wayland-backend", "0.3.17"): ("Wayland client and server logging shims", "0.3.17"),
        # Version in ext/vswhom.cpp, compiled for GPUI's embed-resource build dependency.
        ("vswhom-sys", "0.1.3"): ("vswhom", "1"),
    }
    if "aws-lc-sys" not in static or ("libdbus-sys" in versions and "libdbus-sys" not in static):
        raise ValueError("Expected vendored native libraries")
    components = []
    for crate in sorted(static):
        provider = (crate, versions[crate])
        if provider not in vendored:
            raise ValueError(f"Review static library inventory for {crate}")
        name, version = vendored[provider]
        component = {"type": "library", "name": name, "version": version,
                     "description": f"Vendored by {crate} {versions[crate]}"}
        if crate == "vswhom-sys":
            component["scope"] = "excluded"
            component["description"] += " for Visual Studio discovery at build time"
        components.append(component)
    return components


def desktop_assets(versions):
    files = [ASSETS / "dm-sans.ttf", ASSETS / "moose-mark.svg", *sorted(ASSETS.glob("icons/*.svg"))]
    if sys.platform == "linux":
        files.append(ASSETS / "Mooseoft.png")
    components = [file_component(path) for path in files]
    if sys.platform == "win32":
        components.append(file_component(ASSETS / "Mooseoft.ico"))
    for crate, name in [("gpui-kit-assets", "Lucide icons"),
                        ("gpui_platform_apple", "Metal shaders"),
                        ("gpui_renderer_wgpu", "WGSL shaders"),
                        ("gpui_renderer_d3d11", "Direct3D shaders")]:
        if crate in versions:
            components.append({"type": "file", "name": name,
                               "description": f"Embedded by {crate} {versions[crate]}"})
    return components


def package_files(client, binary):
    if sys.platform == "darwin" and client == DESKTOP:
        subprocess.run(["apps/desktop/bundle-macos.sh", "--from-release", binary.parent], check=True)
        bundle = binary.parent / BUNDLE
        files = {path.relative_to(binary.parent).as_posix(): path
                 for path in bundle.rglob("*") if path.is_file()}
        return files, BUNDLE_EXECUTABLE

    if sys.platform == "darwin":
        subprocess.run(["codesign", "--force", "--sign", "-", binary], check=True)
    files = {binary.name: binary, "LICENSE": ROOT / "LICENSE"}
    if client == DESKTOP:
        for notice in ("DM-Sans-LICENSE.txt", "Lucide-LICENSE.txt"):
            files[notice] = ASSETS / notice
    return files, binary.name


def build(client, target):
    manifest = "apps/desktop/Cargo.toml" if client == DESKTOP else "apps/cli/Cargo.toml"
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1",
        "--filter-platform", target, "--manifest-path", manifest,
    ]))
    # One Cargo invocation per client keeps the compiler records attributable
    # to that executable, including build scripts and cached dependencies.
    messages = subprocess.check_output([
        "cargo", "auditable", "build", "--locked", "--release", "-p", client,
        "--message-format=json-render-diagnostics",
    ])
    compiled, static = set(), {}
    binary = None
    for message in map(json.loads, messages.splitlines()):
        if message["reason"] == "compiler-artifact":
            # #189 keeps guest sharing local to test builds. Check the actual
            # compilation, including cached libraries and transitive features.
            if ("guest-candidate" in message.get("features", ())
                    and message["package_id"] in metadata["workspace_members"]):
                raise ValueError(f"Cannot release {client} with guest-candidate enabled")
            compiled.add(message["package_id"])
            if message["package_id"] == metadata["resolve"]["root"] and message["executable"]:
                binary = Path(message["executable"])
        if message["reason"] == "build-script-executed":
            for lib in message["linked_libs"]:
                if lib.startswith("static"):
                    static.setdefault(message["package_id"], set()).add(lib)
    if binary is None:
        raise ValueError(f"No executable produced for {client}")

    embedded = read_inventory(binary)
    components = check_inventory(client, metadata, compiled, embedded)
    versions = {p["name"]: p["version"] for p in components}
    if client == DESKTOP and target == "aarch64-apple-darwin":
        # Desktop builds this library from its own source in apps/desktop/build.rs.
        if static.pop(metadata["resolve"]["root"], set()) != {"static=device_camera"}:
            raise ValueError(f"Review static library inventory for {client}")
        components.append({"type": "library", "name": "device_camera", "version": versions[client],
                           "description": "Built from apps/desktop/src/device_code/camera.m"})
    providers = {p["name"] for p in metadata["packages"] if p["id"] in static}
    components.extend(native_components(versions, providers))
    if client == DESKTOP:
        components.extend(desktop_assets(versions))
    return binary, embedded, versions[client], components


def check_build_details(binary, version, number, target, revision):
    report = subprocess.check_output([binary, "about"], encoding="utf-8")
    fields = [line.split() for line in report.splitlines()]
    for label, value in (("Version", version), ("Build", number), ("Source revision", revision),
                         ("Target", target), ("Profile", "release")):
        if [*label.split(), value] not in fields:
            raise ValueError(f"Extracted CLI has unexpected {label}")


def check_executable(client, binary, embedded, version, number, target, revision):
    with binary.open("rb") as stream:
        check_architecture(stream, target)
    if sys.platform == "linux":
        versions = subprocess.check_output(["readelf", "--version-info", "--wide", binary], text=True)
        required = re.findall(r"\bGLIBC_([0-9]+(?:\.[0-9]+)+)\b", versions)
        if not required:
            raise ValueError(f"No GLIBC requirements found for {client}")
        for version_name in set(required):
            if tuple(map(int, version_name.split("."))) > (2, 39):
                raise ValueError(f"{client} requires GLIBC_{version_name} beyond Ubuntu 24.04")
    audit(binary, embedded)
    if client == DESKTOP:
        subprocess.run([binary, "--version"], check=True)
    else:
        check_build_details(binary, version, number, target, revision)


def installer_components(installer):
    if installer.name.endswith(tuple(LINUX)):
        return [file_component(ENTRY)]
    if installer.name.endswith("-Setup.exe"):
        return [{"type": "application", "name": "Inno Setup", "version": "7.1.1",
                 "description": "Windows installer and uninstaller runtime"}]
    return []


def candidate(client, target, revision, stage, output):
    binary, embedded, version, components = build(client, target)
    stage.mkdir()
    # codesign modifies its input. Never touch Cargo's cached executable.
    staged = stage / binary.name
    shutil.copy2(binary, staged)
    files, name = package_files(client, staged)
    number = os.environ["MOOSEOFT_BUILD_NUMBER"]
    stem = f"{client}-{version}-{number}-{target}"
    archive = output / f"{stem}.zip"
    write_package(archive, files)
    extraction = stage / "extracted"
    verify_package(archive, files, extraction)
    extracted = extraction / name
    if sys.platform == "darwin":
        signed = extraction / BUNDLE if client == DESKTOP else extracted
        subprocess.run(["codesign", "--verify", "--strict", signed], check=True)
    check_executable(client, extracted, embedded, version, number, target, revision)
    if sys.platform == "linux" and client == DESKTOP:
        with tempfile.TemporaryDirectory() as home:
            subprocess.run(["xvfb-run", "-a", "bash", "tests/launch-linux.sh", extracted],
                           env={**os.environ, "HOME": home}, check=True, timeout=60)
    components.extend(file_component(extraction / path) for path in sorted(files) if path != name)

    def inventory(package, filename, extra=()):
        items = [*components, *extra]
        document = sbom(package, extracted, version, target, revision, items)
        (output / filename).write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")

    inventory(archive, f"{stem}.cdx.json")
    if client == DESKTOP:
        for installer in build_installers(extracted, version, target, output, stem):
            inventory(installer, installer.name + ".cdx.json", installer_components(installer))
    return extracted


def main(audit_only=False):
    os.chdir(ROOT)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    if revision != os.environ.get("GITHUB_SHA", revision):
        raise ValueError("Checkout does not match the workflow revision")
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=normal"]):
        raise ValueError("Build candidates from a clean checkout")
    target = native_target()
    number = os.environ.get("MOOSEOFT_BUILD_NUMBER", "")
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", number):
        raise ValueError("Set MOOSEOFT_BUILD_NUMBER to one to three dot-separated integers")
    os.environ["CARGO_PROFILE_RELEASE_STRIP"] = "symbols"
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    os.environ["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([
        f"--remap-path-prefix={cargo_home}=/cargo", f"--remap-path-prefix={ROOT}=/source",
    ])
    os.environ["CARGO_TARGET_DIR"] = str(ROOT / "target/candidate-build")
    if audit_only:
        for client in ("mooseoft", DESKTOP):
            binary, embedded, version, _ = build(client, target)
            check_executable(client, binary, embedded, version, number, target, revision)
        return
    parent = ROOT / "target/candidates"
    parent.mkdir(parents=True, exist_ok=True)
    final = parent / f"{target}-{number}"
    if final.exists():
        raise FileExistsError("Choose a new MOOSEOFT_BUILD_NUMBER")
    with tempfile.TemporaryDirectory(dir=parent) as work:
        output = Path(work) / "packages"
        output.mkdir()
        cli, desktop = [candidate(client, target, revision, Path(work) / client, output)
                        for client in ("mooseoft", DESKTOP)]
        if target in ("aarch64-unknown-linux-gnu", "aarch64-pc-windows-msvc"):
            exchange(cli, desktop)
        check_installers(cli, desktop, output, target)
        checksums = "".join(f"{digest(p)}  {p.name}\n" for p in sorted(output.iterdir()))
        (output / "SHA256SUMS").write_text(checksums, encoding="ascii")
        output.rename(final)
    print(f"Checked {revision} on {target}\n{checksums}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--audit-only", action="store_true", help="Check builds without packaging")
    main(audit_only=parser.parse_args().audit_only)
