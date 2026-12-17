"""Enforce review decisions for the application and fuzz workspaces."""

import argparse
from datetime import date, datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

import audit_sources

# The first PR adds both stores. Compare that PR against its reviewed exemption
# snapshot, never against its own proposed config. Subsequent PRs use their base.
INITIAL_MAIN = "6c8a8187a20dea83b5aa352a9f72b3d2779a67c7"
INITIAL_STORE = "d0f195ce0cfa36fbb2b4645945ab23165df2067e"
CRITICAL = frozenset("""
    aws-lc-rs aws-lc-sys ring openssl openssl-src openssl-sys openssl-macros
    aead aes aes-gcm chacha20 cipher crypto-bigint crypto-common digest ghash hkdf
    hmac hpke keccak kem ml-kem p384 polyval sha1 sha2 sha3 subtle universal-hash
    curve25519-dalek curve25519-dalek-derive elliptic-curve fiat-crypto primefield
    primeorder sec1 x25519-dalek bip39 pbkdf2 scrypt getrandom rand rand_core rand_chacha
    keyring dbus dbus-secret-service libdbus-sys secret-service security-framework
    security-framework-sys windows-sys zbus zvariant block-buffer block-padding
    der spki const-oid rpassword rtoolbox secrecy zeroize zeroize_derive unicode-normalization
""".split())


def reviewer(record):
    name = record.get("reviewer")
    return isinstance(name, str) and bool(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9-]{0,38}", name))


def explained(record, *keys):
    return all(isinstance(record.get(k), str) and record[k].strip() for k in keys)


def changed_exemptions(previous, current):
    return [(name, entry["version"]) for name, entries in current.items()
            for entry in entries if entry not in previous.get(name, [])]


def check_exemptions(previous, current, today):
    """Check exact records. An equal total can hide a replaced version or changed criteria."""
    errors = []
    for name, entries in current.items():
        seen = set()
        for entry in entries:
            version = entry["version"]
            if version in seen:
                errors.append(f"{name} {version} has duplicate exemptions")
            seen.add(version)
            notes = entry.get("notes", "")
            if entry in previous.get(name, []) and (not notes or notes.startswith("Pre-existing at 2790bf6,")):
                continue
            try:
                fields = tomllib.loads(notes)
            except tomllib.TOMLDecodeError:
                fields = {}
            expiry = fields.get("expires")
            if not reviewer(fields) or not explained(fields, "reason", "mitigation"):
                errors.append(f"{name} {version} needs a reviewer, reason and mitigation")
            if type(expiry) is not date or not today < expiry <= today + timedelta(days=90):
                errors.append(f"{name} {version} needs an unexpired deadline within 90 days")
    return errors


def check_critical(previous, current, records, today):
    def artifact(pkg):
        return pkg["name"], pkg["version"], pkg.get("checksum")

    def critical(lock):
        # Cargo can resolve multiple versions of a crate. A first-party edge
        # can move to an existing version without adding a package to the lock.
        uses = set()
        for pkg in lock["package"]:
            if pkg["name"] in CRITICAL and not (pkg["name"] == "rpassword" and "source" not in pkg):
                uses.add((None, artifact(pkg)))
        packages = [item for _, item in uses]
        for pkg in lock["package"]:
            if "source" in pkg:
                continue
            for dependency in pkg.get("dependencies", []):
                name, *rest = dependency.split()
                for item in packages:
                    if name == item[0] and (not rest or rest[0] == item[1]):
                        uses.add((pkg["name"], item))
        return uses

    approved = set()
    for entry in records:
        if (reviewer(entry) and explained(entry, "scope", "evidence")
                and type(entry.get("reviewed")) is date and entry["reviewed"] <= today
                and re.fullmatch("[0-9a-f]{64}", entry.get("checksum", ""))):
            approved.add(artifact(entry))
    added = {item for _, item in critical(current) - critical(previous)}
    return [f"{name} {version} needs a targeted review matching its exact checksum"
            for name, version, _ in sorted(added - approved)]


def read_toml(path, revision=None):
    if revision is None:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    data = subprocess.check_output(["git", "show", f"{revision}:{path.as_posix()}"])
    return tomllib.loads(data.decode())


def policy(base, today, verify_pins, upstream):
    records = read_toml(Path("supply-chain/critical-reviews.toml"))["review"]
    prior_store = INITIAL_STORE if base == INITIAL_MAIN else base
    errors, stores, names = [], [], set()
    revisions = None
    for workspace in (Path("."), Path("fuzz")):
        store = workspace / "supply-chain"
        path = store / "config.toml"
        config = read_toml(path)
        pins = audit_sources.pins(config["imports"])
        if revisions is not None and revisions != pins:
            raise ValueError("Both workspaces must pin the same peer snapshots")
        revisions = pins
        expected = ({"mooseoft-fuzz": {"criteria": "safe-to-run"}} if workspace == Path("fuzz") else
                    {name: {"audit-as-crates-io": False} for name in ("gpui-pre", "rpassword")})
        if config.get("policy") != expected:
            raise ValueError(f"{path} changed the trust policy for local crates")
        imports = read_toml(store / "imports.lock")
        audit_sources.check_publishers(store, imports, read_toml(store / "audits.toml"))
        stores.append(imports)
        previous = read_toml(path, prior_store).get("exemptions", {})
        current = config.get("exemptions", {})
        for name, version in changed_exemptions(previous, current):
            print(f"{path} added or changed an exemption for {name!r} {version!r}")
        issues = check_exemptions(previous, current, today)
        lockfile = workspace / "Cargo.lock"
        lock = read_toml(lockfile)
        names.update(pkg["name"] for pkg in lock["package"])
        issues.extend(check_critical(read_toml(lockfile, base), lock, records, today))
        errors.extend(f"{workspace}: {issue}" for issue in issues)
    if verify_pins or upstream:
        errors.extend(audit_sources.verify(revisions, stores, names, upstream))
    return errors


def report(workspace):
    # Populate the all-features cache without allowing lockfile updates.
    subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--all-features"],
        cwd=workspace, stdout=subprocess.DEVNULL, check=True,
    )
    result = subprocess.run(
        ["cargo", "vet", "--locked", "--frozen", "--output-format=json"],
        cwd=workspace, stdout=subprocess.PIPE, check=False,
    )
    review = json.loads(result.stdout)
    if result.returncode or review["conclusion"] != "success":
        print(f"{workspace} dependency reviews failed", file=sys.stderr)
        for failure in review.get("failures", []):
            missing = ", ".join(failure["missing_criteria"])
            print(f"  {failure['name']} {failure['version']} needs {missing}", file=sys.stderr)
        print(f"Run cargo vet --locked in {workspace} to inspect the failure.", file=sys.stderr)
        return False

    audited = len(review["vetted_fully"])
    partial = len(review["vetted_partially"])
    exempt = len(review["vetted_with_exemptions"])
    message = (
        f"**{workspace}/Cargo.lock** — {audited} fully audited. "
        f"Review backlog — {partial} partially audited and {exempt} exempted."
    )
    print(message)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            print(message, end="\n\n", file=summary)
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="origin/main", help="trusted base ref for both lockfiles")
    parser.add_argument("--verify-pins", action="store_true", help="verify both pinned audit sources")
    parser.add_argument("--upstream", action="store_true", help="also check for changes and withdrawn reviews")
    args = parser.parse_args()
    base = subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", args.base + "^{commit}"], text=True
    ).strip()
    errors = policy(base, datetime.now(timezone.utc).date(), args.verify_pins, args.upstream)
    for problem in errors:
        print(problem, file=sys.stderr)
    results = [report(Path(directory)) for directory in (".", "fuzz")]
    return 0 if all(results) and not errors else 1


if __name__ == "__main__":
    sys.exit(main())
