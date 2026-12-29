"""Enforce review decisions for the application and fuzz workspaces."""

import argparse
from datetime import date, datetime, timedelta, timezone
import hashlib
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

# Security-sensitive boundaries and build helpers from the inventory in #90–96.
# Discover build scripts and proc macros from Cargo, including newly added crates.
HIGH_RISK = CRITICAL | frozenset("""
    openssl-probe base16ct cbc ctr ff group hybrid-array inout module-lattice p256 p521
    shake sponge-cursor wnaf bitcoin_hashes cmov cpubits cpufeatures ctutils hex-conservative
    ppv-lite86 salsa20 foreign-types foreign-types-macros foreign-types-shared oo7
    zbus-lockstep zbus-lockstep-macros zbus_macros zbus_names zbus_utils zbus_xml
    zvariant_derive zvariant_utils arbitrary base64 byteorder ciborium ciborium-io ciborium-ll
    clap coset crunchy generic-array half libfuzzer-sys proptest serde serde-saphyr
    serde_bytes serde_core serde_derive serde_derive_internals serde_json serde_repr
    serde_spanned serde_tuple serde_tuple_macros serde_urlencoded tar ambient-authority
    cap-fs-ext cap-primitives cap-std caseless directories dirs-sys filetime fs-set-times
    fs_at io-extras io-lifetimes libc maybe-owned remove_dir_all rustix rustix-linux-procfs
    tempfile windows winx bindgen cargo-lock cc cmake find-msvc-tools glob pkg-config
    proc-macro2 quote shlex syn vcpkg
""".split())


def build_tools(packages):
    return {(pkg["name"], pkg["version"]) for pkg in packages for target in pkg["targets"]
            if {"custom-build", "proc-macro"}.intersection(target["kind"])}


def reviewer(record):
    name = record.get("reviewer")
    return isinstance(name, str) and bool(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9-]{0,38}", name))


def explained(record, *keys):
    return all(isinstance(record.get(k), str) and record[k].strip() for k in keys)


def review_method(record):
    method = record.get("method", "manual")
    if method == "ai-assisted":
        return explained(record, "model", "evidence")
    return method == "manual" and "model" not in record


def changed_exemptions(previous, current):
    return [(name, entry["version"]) for name, entries in current.items()
            for entry in entries if entry not in previous.get(name, [])]


def exemption_notes(entry):
    try:
        return tomllib.loads(entry.get("notes", ""))
    except tomllib.TOMLDecodeError:
        return {}


def check_exemptions(previous, current, today, tools=frozenset()):
    """Check exact records. An equal total can hide a replaced version or changed criteria."""
    errors = []
    allowed = {"reviewer", "reason", "mitigation", "expires", "method", "model", "evidence"}
    for name, entries in current.items():
        seen = set()
        for entry in entries:
            version = entry["version"]
            high_risk = name in HIGH_RISK or (name, version) in tools
            if version in seen:
                errors.append(f"{name} {version} has duplicate exemptions")
            seen.add(version)
            notes = entry.get("notes", "")
            if entry in previous.get(name, []) and (not notes or notes.startswith("Pre-existing at 2790bf6,")):
                continue
            fields = exemption_notes(entry)
            if not reviewer(fields) or not explained(fields, "reason"):
                errors.append(f"{name} {version} needs a reviewer and reason")
            if fields.keys() - allowed or not review_method(fields):
                errors.append(f"{name} {version} has invalid notes. AI assistance needs model and evidence")
            if high_risk and not explained(fields, "mitigation"):
                errors.append(f"{name} {version} needs a high-risk mitigation")
            if high_risk or "expires" in fields:
                expiry = fields.get("expires")
                if type(expiry) is not date or not today < expiry <= today + timedelta(days=90):
                    errors.append(f"{name} {version} needs an unexpired deadline within 90 days")
    return errors


def artifact(pkg):
    return pkg["name"], pkg["version"], pkg.get("checksum")


def bind_zbus_patch(lock, packages, root):
    """Cargo omits checksums for path dependencies. Check the actual patch on every review."""
    for pkg in lock["package"]:
        if pkg["name"] != "zbus" or "source" in pkg:
            continue
        directory = root / "compat/zbus"
        manifests = [Path(p["manifest_path"]) for p in packages
                     if p["name"] == "zbus" and p["version"] == pkg["version"] and p["source"] is None]
        if manifests != [directory / "Cargo.toml"] or directory.is_symlink():
            raise ValueError("Expected the local zbus package at compat/zbus")
        digest = hashlib.sha256()
        for path in sorted(directory.rglob("*")):
            if path.is_symlink():
                raise ValueError("Unexpected symlink in compat/zbus")
            if path.is_file():
                digest.update(path.relative_to(directory).as_posix().encode() + b"\0")
                digest.update(hashlib.sha256(path.read_bytes()).digest())
        pkg["checksum"] = digest.hexdigest()


def critical_uses(lock):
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


def critical_changes(previous, current):
    return {item for _, item in critical_uses(current) - critical_uses(previous)}


def check_critical(previous, current, records, today):
    approved = set()
    for entry in records:
        if (reviewer(entry) and review_method(entry) and explained(entry, "scope", "evidence")
                and type(entry.get("reviewed")) is date and entry["reviewed"] <= today
                and re.fullmatch("[0-9a-f]{64}", entry.get("checksum", ""))):
            approved.add(artifact(entry))
    added = critical_changes(previous, current)
    return [f"{name} {version} needs a targeted review matching its exact checksum"
            for name, version, _ in sorted(added - approved)]


def read_toml(path, revision=None):
    if revision is None:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    data = subprocess.check_output(["git", "show", f"{revision}:{path.as_posix()}"])
    return tomllib.loads(data.decode())


def summarize(message):
    print(message)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            print(message, end="\n\n", file=summary)


def expiring_exemptions(exemptions):
    for path, crates in exemptions.items():
        for name, entries in crates.items():
            for entry in entries:
                expiry = exemption_notes(entry).get("expires")
                if type(expiry) is date:
                    yield expiry, path, name, entry["version"], entry["criteria"]


def audit_link(peer, release):
    repo, path = audit_sources.SOURCES[peer]
    return f"[{peer} {release}](https://github.com/{repo}/blob/main/{path})"


def report_expiring(exemptions, pinned, latest):
    pending = sorted(expiring_exemptions(exemptions))
    matches = []
    for expiry, path, name, version, criterion in pending:
        chain = audit_sources.audit_path(latest, name, version, criterion)
        if not chain:
            continue
        available = audit_sources.audit_path(pinned, name, version, criterion)
        status = "At current pins" if available else "New upstream"
        evidence = " → ".join(audit_link(peer, release) for peer, release in chain)
        matches.append(f"- **{status}** · `{path}` · `{name} {version}` "
                       f"(`{criterion}`, expires {expiry}) · {evidence}")

    lines = ["### Time-limited cargo-vet exemptions", "",
             f"Found complete peer audit paths for {len(matches)} of {len(pending)} exemptions."]
    if pending:
        lines.append(f"Earliest expiry is {pending[0][0]} UTC.")
    if matches:
        lines.extend(["", *matches])
        lines.extend(["", "Review the evidence, refresh the pins as needed and verify removal "
                      "with frozen cargo-vet in both workspaces."])
        if os.environ.get("GITHUB_ACTIONS") == "true":
            print("::notice title=Dependency reviews::Peer audits may cover time-limited "
                  "exemptions. Review the candidates in the job summary.")
    summarize("\n".join(lines))


def policy(base, today, verify_pins, upstream):
    records = read_toml(Path("supply-chain/critical-reviews.toml"))["review"]
    prior_store = INITIAL_STORE if base == INITIAL_MAIN else base
    errors, stores, names = [], [], set()
    exemptions = {}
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
                    {"rpassword": {"audit-as-crates-io": False}})
        if config.get("policy") != expected:
            raise ValueError(f"{path} changed the trust policy for local crates")
        imports = read_toml(store / "imports.lock")
        audit_sources.check_publishers(store, imports, read_toml(store / "audits.toml"))
        stores.append(imports)
        previous = read_toml(path, prior_store).get("exemptions", {})
        current = config.get("exemptions", {})
        exemptions[path] = current
        for name, version in changed_exemptions(previous, current):
            print(f"{path} added or changed an exemption for {name!r} {version!r}")
        # Load all feature and platform targets once and prime the cache for frozen vet.
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--all-features"],
            cwd=workspace,
        )
        packages = json.loads(metadata)["packages"]
        tools = build_tools(packages)
        issues = check_exemptions(previous, current, today, tools)
        lockfile = workspace / "Cargo.lock"
        lock = read_toml(lockfile)
        bind_zbus_patch(lock, packages, workspace.resolve())
        names.update(pkg["name"] for pkg in lock["package"])
        issues.extend(check_critical(read_toml(lockfile, base), lock, records, today))
        errors.extend(f"{workspace}: {issue}" for issue in issues)
    if verify_pins or upstream:
        problems, pinned, latest = audit_sources.verify(revisions, stores, names, upstream)
        errors.extend(problems)
        if upstream and not problems:
            report_expiring(exemptions, pinned, latest)
    return errors


def report(workspace):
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
        f"**{workspace}/Cargo.lock** — {audited} fully audited, "
        f"{partial} partially audited and {exempt} exempted."
    )
    summarize(message)
    return True


def commit(ref):
    return subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", ref + "^{commit}"], text=True
    ).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="origin/main", help="trusted base ref for both lockfiles")
    parser.add_argument("--verify-pins", action="store_true", help="verify all pinned audit sources")
    parser.add_argument("--upstream", action="store_true",
                        help="check for changed reviews and coverage of time-limited exemptions")
    args = parser.parse_args()
    base = commit(args.base)
    errors = policy(base, datetime.now(timezone.utc).date(), args.verify_pins, args.upstream)
    for problem in errors:
        print(problem, file=sys.stderr)
    results = [report(Path(directory)) for directory in (".", "fuzz")]
    return 0 if all(results) and not errors else 1


if __name__ == "__main__":
    sys.exit(main())
