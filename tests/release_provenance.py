"""Attest native build digests and independently check the final GitHub downloads."""

import json
import re
import shutil
import subprocess
import time
from zipfile import ZipFile

from release_candidate import DESKTOP, TARGETS, check_architecture, digest, executable_name

REPO = "ricn/encrypter"
WORKFLOW = f"{REPO}/.github/workflows/release-candidate.yml"
MANIFEST = "release-manifest.json"
BUNDLE = "provenance.jsonl"


def names(tag, number, target):
    return [f"{client}-{tag[1:]}-{number}-{target}.{ext}"
            for client in ("mooseoft", DESKTOP) for ext in ("cdx.json", "zip")] + [
                f"SHA256SUMS-{target}"]


def manifest_data(tag, sha, number, hashes):
    return {"repository": REPO, "workflow": WORKFLOW, "tag": tag, "commit": sha,
            "build": number, "assets": hashes}


def build_manifest(folder, tag, sha, number, outputs):
    # Both jobs reproduce the same bytes from native job outputs, never from
    # mutable release assets. Only fixed filenames may enter subject-checksums.
    if set(outputs) != set(TARGETS):
        raise ValueError("Missing or unexpected native build")
    hashes = {}
    for target in TARGETS:
        native = json.loads(outputs[target])
        if (set(native) != set(names(tag, number, target))
                or not all(re.fullmatch("[0-9a-f]{64}", d) for d in native.values())):
            raise ValueError("Unexpected build assets or digest")
        hashes.update(native)
    manifest = manifest_data(tag, sha, number, hashes)
    path = folder / MANIFEST
    path.write_bytes((json.dumps(manifest, sort_keys=True, indent=2) + "\n").encode())
    return {**hashes, MANIFEST: digest(path)}


def download(folder, asset):
    # The caller has already checked the complete name and digest allowlist.
    limit = 268435456 if asset["name"].endswith(".zip") else 16777216
    if not 0 < asset["size"] <= limit:
        raise ValueError("Unexpected release asset size")
    path = folder / asset["name"]
    with path.open("xb") as out:
        subprocess.run(["gh", "api", f"repos/{REPO}/releases/assets/{int(asset['id'])}",
                        "-H", "Accept: application/octet-stream", "--allow-escape-sequences"],
                       stdout=out, check=True, timeout=180)
    if path.stat().st_size != asset["size"] or "sha256:" + digest(path) != asset["digest"]:
        raise ValueError("Downloaded asset digest mismatch")


def check_downloads(folder, tag, sha, number):
    for target in TARGETS:
        files = names(tag, number, target)
        for client, sbom, archive in zip(("mooseoft", DESKTOP), files[:4:2], files[1:4:2]):
            component = json.loads((folder / sbom).read_bytes())["metadata"]["component"]
            properties = {p["name"]: p["value"] for p in component["properties"]}
            if (component["name"] != archive or component["version"] != tag[1:]
                    or component["hashes"] != [{"alg": "SHA-256", "content": digest(folder / archive)}]
                    or properties.get("mooseoft:target") != target
                    or properties.get("mooseoft:revision") != sha):
                raise ValueError("SBOM does not describe the released ZIP")
            name = executable_name(client, target)
            with ZipFile(folder / archive) as package:
                if package.namelist().count(name) != 1:
                    raise ValueError("Missing or duplicate packaged executable")
                with package.open(name) as stream:
                    check_architecture(stream, target)
        expected = "".join(f"{digest(folder / n)}  {n}\n" for n in sorted(files[:-1]))
        if (folder / files[-1]).read_text(encoding="ascii") != expected:
            raise ValueError("Downloaded checksums differ from the final assets")


def command(path, tag, sha, workflow):
    return ["gh", "attestation", "verify", str(path), "--repo", REPO,
            "--signer-workflow", workflow, "--source-ref", f"refs/tags/{tag}",
            "--source-digest", sha, "--deny-self-hosted-runners"]


def verified_bundle(folder, hashes, tag, sha):
    # Fetch through GitHub first so repository identity is resolved online.
    # A new attestation may take a few seconds to become visible.
    args = command(folder / MANIFEST, tag, sha, WORKFLOW) + ["--format", "json"]
    for attempt in range(4):
        try:
            records = json.loads(subprocess.check_output(args, timeout=90))
            break
        except subprocess.CalledProcessError:
            if attempt == 3:
                raise
            time.sleep(5 * (attempt + 1))
    for record in records:
        subjects = record["verificationResult"]["statement"]["subject"]
        if (len(subjects) == len(hashes)
                and {s["name"]: s["digest"]["sha256"] for s in subjects} == hashes):
            return record["attestation"]["bundle"]
    raise ValueError("Verified provenance does not cover the exact release asset set")


def verify_zip(archive, tag, sha):
    # Use the same signed evidence and trusted root for both controls and the
    # genuine file. Run the positive check last so an outage cannot pass the job.
    options = ["--bundle", str(archive.parent / BUNDLE),
               "--custom-trusted-root", str(archive.parent / "trusted-root.jsonl")]
    changed = archive.with_suffix(".altered.zip")
    shutil.copyfile(archive, changed)
    with changed.open("ab") as stream:
        stream.write(b"altered")
    wrong = f"{REPO}/.github/workflows/rust.yml"
    for path, workflow, expected in ((changed, WORKFLOW, 1), (archive, wrong, 1), (archive, WORKFLOW, 0)):
        result = subprocess.run(command(path, tag, sha, workflow) + options,
                                stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=60)
        if result.returncode != expected:
            raise ValueError(f"Unexpected provenance verification result for {path.name} with {workflow}")
    changed.unlink()
    print(f"Verified {archive.name} and rejected both an altered ZIP and the wrong workflow")


def verify(folder, assets, hashes, tag, sha, number):
    for asset in assets:
        download(folder, asset)
    check_downloads(folder, tag, sha, number)
    bundle = verified_bundle(folder, hashes, tag, sha)
    retained = folder / BUNDLE
    if retained.exists():
        if json.loads(retained.read_bytes()) != bundle:
            raise ValueError("Published evidence differs from the verified attestation")
    else:
        retained.write_bytes((json.dumps(bundle) + "\n").encode())
    with (folder / "trusted-root.jsonl").open("xb") as root:
        subprocess.run(["gh", "attestation", "trusted-root"], stdout=root, check=True, timeout=90)
    for name in hashes:
        if name.endswith(".zip"):
            verify_zip(folder / name, tag, sha)
