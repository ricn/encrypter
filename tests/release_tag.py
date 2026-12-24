"""Stage versioned packages on a new GitHub draft. Never publish or replace assets."""

from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import quote

import release_provenance as proof
from release_candidate import digest, DESKTOP, native_target
from release_provenance import names

VERSION_TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?")


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def check_tag(tag, sha, versions):
    if (not VERSION_TAG.fullmatch(tag)
            or versions != {"mooseoft": tag[1:], DESKTOP: tag[1:]}):
        raise ValueError("The tag must be v followed by both clients' Cargo version")
    if git("rev-parse", "HEAD") != sha or git("rev-parse", f"refs/tags/{tag}^{{commit}}") != sha:
        raise ValueError("Tag does not point to this checkout")
    git("merge-base", "--is-ancestor", sha, "refs/remotes/origin/main")


def api(path, *, body=None, method="GET", asset=None):
    # Use fixed hosts and never forward the job token to a redirect.
    host = "uploads.github.com" if asset else "api.github.com"
    headers = {"Authorization": "Bearer " + os.environ["GH_TOKEN"],
               "User-Agent": "mooseoft-release", "Accept": "application/vnd.github+json"}
    if asset:
        headers["Content-Type"] = "application/octet-stream"
        headers["Content-Length"] = str(os.fstat(asset.fileno()).st_size)
    elif body is not None:
        headers["Content-Type"] = "application/json"
        body = json.dumps(body).encode()
    connection = HTTPSConnection(host, timeout=120)
    try:
        url = f"/repos/{os.environ['GITHUB_REPOSITORY']}/{path}"
        connection.request(method, url, body=asset or body, headers=headers)
        response = connection.getresponse()
        if response.status not in (200, 201):
            raise RuntimeError(f"GitHub {method} failed with status {response.status}")
        return json.load(response)
    finally:
        connection.close()


def check_remote(tag, sha):
    if api(f"commits/refs/tags/{quote(tag, safe='')}")["sha"] != sha:
        raise ValueError("Remote tag moved")


def create(tag, sha):
    check_remote(tag, sha)
    page = 1
    while True:
        releases = api(f"releases?per_page=100&page={page}")
        if any(r["tag_name"] == tag for r in releases):
            raise ValueError("Release or draft already exists for this tag")
        if len(releases) < 100:
            break
        page += 1
    release = api("releases", method="POST", body={
        "tag_name": tag, "target_commitish": sha, "draft": True, "prerelease": "-" in tag,
        "name": f"Incomplete build — {tag}",
        "body": f"Waiting for all native package audits of `{sha}`. Do not publish.",
    })
    if not release["draft"] or release["tag_name"] != tag:
        raise ValueError("Unexpected release response")
    return release["id"]


def require_draft(release_id, tag, sha):
    check_remote(tag, sha)
    release = api(f"releases/{release_id}")
    if not release["draft"] or release["tag_name"] != tag:
        raise ValueError("Expected the original unpublished draft")
    return release


def files(folder, tag, number, target):
    expected = names(tag, number, target)
    paths = {name: folder / name for name in expected[:-1]}
    paths[expected[-1]] = folder / "SHA256SUMS"
    if set(folder.iterdir()) != set(paths.values()) or any(p.is_symlink() for p in paths.values()):
        raise ValueError("Unexpected candidate files")
    sums = "".join(f"{digest(paths[name])}  {name}\n" for name in sorted(expected[:-1]))
    if paths[expected[-1]].read_text(encoding="ascii") != sums:
        raise ValueError("Candidate checksums changed")
    return paths


def upload(release_id, tag, sha, paths):
    hashes = {}
    for name, path in paths.items():
        require_draft(release_id, tag, sha)
        with path.open("rb") as stream:
            result = api(f"releases/{release_id}/assets?name={quote(name)}",
                         method="POST", asset=stream)
        hashes[name] = digest(path)
        if (result["name"] != name or result["state"] != "uploaded"
                or result["digest"] != "sha256:" + hashes[name]):
            raise ValueError("Uploaded asset does not match the candidate")
    return hashes


def check_assets(assets, expected):
    if (sorted(a["name"] for a in assets) != sorted(expected)
            or any(a["state"] != "uploaded" or a["digest"] != "sha256:" + expected[a["name"]]
                   for a in assets)):
        raise ValueError("Incomplete or unexpected draft assets")


def finish(release_id, tag, sha, number, hashes):
    required = {name for target in proof.TARGETS for name in names(tag, number, target)}
    if set(hashes) != required | {proof.MANIFEST, proof.BUNDLE}:
        raise ValueError("Missing release files or attestation evidence")
    check_assets(require_draft(release_id, tag, sha)["assets"], hashes)
    # GitHub can assign an untagged-* placeholder if a draft update omits tag_name.
    updated = api(f"releases/{release_id}", method="PATCH", body={
        "tag_name": tag, "target_commitish": sha,
        "draft": True, "name": f"Mooseoft Encrypter {tag}",
        "body": f"Build {number} from `{sha}` passed all native package audits. "
                "Verified the downloaded ZIPs and installers against provenance.jsonl and rejected altered "
                "copies and an incorrect workflow identity. See release-manifest.json.\n\n"
                "Choose aarch64 for ARM64 or x86_64 for x86-64. macOS requires Apple Silicon.\n\n"
                "Install Desktop from the .dmg on macOS, Setup.exe on Windows or the .deb, "
                ".rpm or Arch Linux .pkg.tar.zst on Linux. Portable ZIPs include separate CLI "
                "and Desktop downloads. [Installation and verification]"
                f"(https://github.com/ricn/encrypter/blob/{sha}/docs/release-candidates.md).\n\n"
                "Both Linux architectures require glibc 2.39 or newer (Ubuntu 24.04 LTS). "
                "Desktop also needs X11 or Wayland and Vulkan.\n\n"
                "Keep a separate backup and test recovery. Publisher signing is pending.",
    })
    if not updated["draft"] or updated["tag_name"] != tag:
        raise ValueError("Expected the draft to retain its version tag")


def review(release_id, tag, sha, number, outputs):
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        hashes = proof.build_manifest(folder, tag, sha, number, outputs)
        native = {n: d for n, d in hashes.items() if n != proof.MANIFEST}
        assets = require_draft(release_id, tag, sha)["assets"]
        check_assets(assets, native)
        proof.verify(folder, assets, hashes, tag, sha, number)
        evidence = {n: folder / n for n in (proof.MANIFEST, proof.BUNDLE)}
        hashes.update(upload(release_id, tag, sha, evidence))
        finish(release_id, tag, sha, number, hashes)


def verify_published(release_id, tag, sha):
    check_remote(tag, sha)
    release = api(f"releases/{release_id}")
    if release["draft"] or release["tag_name"] != tag or not VERSION_TAG.fullmatch(tag):
        raise ValueError("Expected the published version tag")
    assets = release["assets"]
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        for name in (proof.MANIFEST, proof.BUNDLE):
            matches = [a for a in assets if a["name"] == name and a["state"] == "uploaded"]
            if len(matches) != 1:
                raise ValueError("Missing or duplicate release evidence")
            proof.download(folder, matches[0])
        manifest = json.loads((folder / proof.MANIFEST).read_bytes())
        number = manifest["build"]
        if not re.fullmatch(r"[0-9]+\.[0-9]+", number):
            raise ValueError("Invalid release build number")
        hashes = manifest["assets"]
        if (set(hashes) != {n for t in proof.TARGETS for n in names(tag, number, t)}
                or manifest != proof.manifest_data(tag, sha, number, hashes)):
            raise ValueError("Unexpected release manifest")
        native = [a for a in assets if a["name"] not in (proof.MANIFEST, proof.BUNDLE)]
        check_assets(native, hashes)
        proof.verify(folder, native, {**hashes, proof.MANIFEST: digest(folder / proof.MANIFEST)},
                     tag, sha, number)


def native_builds():
    # The Mac creates the draft. Only Linux and Windows run in the matrix.
    builds = json.loads(os.environ["BUILDS"])
    mac = "aarch64-apple-darwin"
    if not isinstance(builds, dict) or set(builds) != set(proof.TARGETS) - {mac}:
        raise ValueError("Unexpected package matrix outputs")
    builds[mac] = os.environ["MACOS_BUILD"]
    return builds


def main(command):
    tag = os.environ["GITHUB_REF_NAME"]
    sha = os.environ["GITHUB_SHA"]
    if command == "check":
        metadata = json.loads(subprocess.check_output([
            "cargo", "metadata", "--locked", "--format-version=1", "--no-deps",
        ]))
        check_tag(tag, sha, {p["name"]: p["version"] for p in metadata["packages"]
                             if p["name"] in ("mooseoft", DESKTOP)})
    elif command == "create":
        print(f"release_id={int(create(tag, sha))}")
    elif command == "verify-published":
        verify_published(int(os.environ["RELEASE_ID"]), tag, sha)
    elif command in ("upload", "subjects", "finish"):
        number = os.environ["MOOSEOFT_BUILD_NUMBER"]
        if command == "upload":
            target = native_target()
            folder = Path("target/candidates") / f"{target}-{number}"
            hashes = upload(int(os.environ["DRAFT_ID"]), tag, sha, files(folder, tag, number, target))
            with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as outputs:
                print(f"{target}={json.dumps(hashes)}", file=outputs)
        elif command == "subjects":
            folder = Path.cwd()
            hashes = proof.build_manifest(folder, tag, sha, number, native_builds())
            (folder / "subjects.sha256").write_text(
                "".join(f"{d}  {n}\n" for n, d in sorted(hashes.items())), encoding="ascii")
        else:
            review(int(os.environ["DRAFT_ID"]), tag, sha, number, native_builds())
    else:
        raise ValueError("Unknown draft operation")


if __name__ == "__main__":
    main(sys.argv[1])
