"""Stage versioned packages on a new GitHub draft. Never publish or replace assets."""

from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import quote

from release_candidate import digest, DESKTOP


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def check_tag(tag, sha, versions):
    if (not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?", tag)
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
        "body": f"Waiting for all three platform audits of `{sha}`. Do not publish.",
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


def names(tag, number, target):
    return [f"{client}-{tag[1:]}-{number}-{target}.{ext}"
            for client in ("mooseoft", DESKTOP) for ext in ("cdx.json", "zip")] + [
                f"SHA256SUMS-{target}"]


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
    for name, path in paths.items():
        require_draft(release_id, tag, sha)
        with path.open("rb") as stream:
            result = api(f"releases/{release_id}/assets?name={quote(name)}",
                         method="POST", asset=stream)
        if (result["name"] != name or result["state"] != "uploaded"
                or result["digest"] != "sha256:" + digest(path)):
            raise ValueError("Uploaded asset does not match the candidate")


def finish(release_id, tag, sha, number):
    release = require_draft(release_id, tag, sha)
    assets = release["assets"]
    targets = [a["name"][len("SHA256SUMS-"):] for a in assets if a["name"].startswith("SHA256SUMS-")]
    platforms = ("-apple-darwin", "-unknown-linux-gnu", "-pc-windows-msvc")
    expected = [name for target in targets for name in names(tag, number, target)]
    if (len(targets) != 3 or not all(any(t.endswith(p) for t in targets) for p in platforms)
            or sorted(a["name"] for a in assets) != sorted(expected)
            or any(a["state"] != "uploaded" for a in assets)):
        raise ValueError("Incomplete or unexpected draft assets")
    # GitHub can assign an untagged-* placeholder if a draft update omits tag_name.
    updated = api(f"releases/{release_id}", method="PATCH", body={
        "tag_name": tag, "target_commitish": sha,
        "draft": True, "name": f"Mooseoft Encrypter {tag}",
        "body": f"Build {number} from `{sha}` passed all three package audits. "
                "For evaluation with disposable data only. Publisher signing is pending.",
    })
    if not updated["draft"] or updated["tag_name"] != tag:
        raise ValueError("Expected the draft to retain its version tag")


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
    elif command in ("upload", "finish"):
        release_id = int(os.environ["DRAFT_ID"])
        number = os.environ["MOOSEOFT_BUILD_NUMBER"]
        if command == "upload":
            target = subprocess.check_output(["rustc", "--print", "host-tuple"], text=True).strip()
            folder = Path("target/candidates") / f"{target}-{number}"
            upload(release_id, tag, sha, files(folder, tag, number, target))
        else:
            finish(release_id, tag, sha, number)
    else:
        raise ValueError("Unknown draft operation")


if __name__ == "__main__":
    main(sys.argv[1])
