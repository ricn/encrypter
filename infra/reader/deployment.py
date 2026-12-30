"""Prepare and verify an unrouted static site. This module has no network operations."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SITE = {"index.html", "_headers"}
PRIVATE = {"provenance.json", "wrangler.json"}


def inventory(files):
    return "".join(f"{sha256(files[name]).hexdigest()}  {name}\n" for name in sorted(files)).encode()


def read_exact(root, names, *, directories=()):
    if (root.is_symlink() or not root.is_dir()
            or {p.name for p in root.iterdir()} != set(names) | set(directories)):
        raise ValueError("Unexpected reader directory. Rebuild before testing.")
    result = {}
    for name in names:
        path = root / name
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 5 * 1024 * 1024:
            raise ValueError("Unexpected reader file. Rebuild before testing.")
        result[name] = path.read_bytes()
    return result


def verify(root, expected):
    """Compare the entire retained bundle with an externally recorded digest."""
    try:
        private = read_exact(root, PRIVATE | {"SHA256SUMS"}, directories={"site"})
        site = read_exact(root / "site", SITE)
    except OSError as error:
        raise ValueError("Cannot read staged files") from error
    saved = private.pop("SHA256SUMS")
    current = inventory({**private, **{"site/" + name: data for name, data in site.items()}})
    if saved != current or sha256(current).hexdigest() != expected:
        raise ValueError("Staged reader differs from the recorded inventory")
    return site


def encoded(record):
    return (json.dumps(record, sort_keys=True, indent=2) + "\n").encode()


def provenance(hold):
    def command(*args):
        return subprocess.check_output(args, cwd=ROOT, text=True).strip()

    sources = {"infra/reader/build.py", "infra/reader/deployment.py"}
    record = {"kind": "hold" if hold else "guest-candidate", "python": sys.version.split()[0],
              "base_commit": command("git", "rev-parse", "HEAD")}
    if not hold:
        from decoder import REVISION, DIGEST
        record.update(rust=command("rustc", "-V"), emscripten=command("emcc", "-dumpversion"),
                      cmake=command("cmake", "--version").splitlines()[0],
                      zxing_commit=REVISION, zxing_archive_sha256=DIGEST,
                      cargo_lock_sha256=sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest())
        sources.update({"Cargo.toml", "Cargo.lock", "rust-toolchain.toml"})
        names = subprocess.check_output(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
             "--", ".cargo", "apps", "crates", "compat", "infra/reader"], cwd=ROOT)
        sources.update(name.decode() for name in names.split(b"\0") if name and not name.endswith(b".md"))
        if not {"infra/reader/index.html", "crates/mooseoft-app/examples/guest_candidate.rs"} <= sources:
            raise ValueError("Missing reader sources in checkout")
    # Include working edits and local additions. Never put source paths, host
    # details or the private provenance file in the public directory.
    digest = sha256()
    for name in sorted(sources):
        digest.update(name.encode() + b"\0")
        digest.update(sha256((ROOT / name).read_bytes()).digest())
    record["source_sha256"] = digest.hexdigest()
    return encoded(record)


def stage(root, assets, hold, check):
    # The only publishable directory is site/. No script, domain, account,
    # credentials, bindings, automatic deployments or developer preview.
    config = {"name": "mooseoft-guest-reader", "compatibility_date": "2026-11-21",
              "workers_dev": False, "preview_urls": False, "observability": {"enabled": False},
              "assets": {"directory": "./site", "not_found_handling": "none"}}
    headers = "/*\n" + "".join(f"  {line}\n" for line in assets["headers.txt"].decode().splitlines())
    files = {"site/index.html": assets["index.html"], "site/_headers": headers.encode(),
             "wrangler.json": encoded(config), "provenance.json": provenance(hold)}
    files["SHA256SUMS"] = inventory(files)
    digest = sha256(files["SHA256SUMS"]).hexdigest()
    if not check:
        root.mkdir(parents=True, exist_ok=False)
        (root / "site").mkdir()
        for name, data in files.items():
            (root / name).write_bytes(data)
    verify(root, digest)
    return digest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("sha256", help="Expected SHA-256 of SHA256SUMS from the review record")
    args = parser.parse_args()
    verify(args.bundle, args.sha256)
    print("Verified staged files and inventory")
