"""Constrain cargo-vet imports and compare public audit data without updating the stores."""

from collections import defaultdict, deque
import hashlib
from pathlib import Path
import re
import tomllib
from urllib.request import urlopen


SOURCES = {
    "bytecode-alliance": ("bytecodealliance/wasmtime", "supply-chain/audits.toml"),
    "google": ("google/rust-crate-audits", "audits.toml"),
    "mozilla": ("mozilla/supply-chain", "audits.toml"),
    "zcash": ("zcash/rust-ecosystem", "supply-chain/audits.toml"),
}

# Mozilla's audited publisher, publication window and the one release for which
# we accept each grant. See supply-chain/README.md for the individual decisions.
# A peer extending a date range must never widen an approval automatically.
APPROVED = {
    # crate                   user     start         end           version   published
    "core-foundation":       (5946, "2019-03-29", "2023-05-04", "0.9.3",  "2022-02-07"),
    "core-graphics":         (5946, "2020-12-08", "2023-05-04", "0.22.3", "2021-11-02"),
    "core-graphics-types":   (2396, "2020-07-20", "2023-05-04", "0.1.1",  "2020-09-15"),
    "core-text":             (5946, "2021-02-14", "2023-05-04", "19.2.0", "2021-02-14"),
    "encoding_rs":           (4484, "2019-02-26", "2027-09-07", "0.8.44", "2026-10-30"),
    "etagere":               (1281, "2020-11-12", "2027-04-23", "0.2.15", "2025-01-21"),
    "euclid":                (1281, "2019-03-14", "2027-01-15", "0.22.14","2026-03-18"),
    "multiversion_no_op":    (4484, "2026-07-30", "2027-08-06", "1.0.0",  "2026-07-30"),
    "unicode-normalization": (1139, "2019-11-06", "2027-04-23", "0.1.26", "2026-10-16"),
    "unicode-segmentation":  (1139, "2019-05-15", "2027-04-23", "1.13.3", "2026-06-01"),
    "utf8_iter":             (4484, "2022-04-19", "2027-10-30", "1.1.0",  "2026-10-29"),
    "utf_types":             (4484, "2026-09-24", "2027-10-30", "1.0.0",  "2026-10-29"),
}
FUZZ_GRANTS = {"core-foundation", "unicode-normalization", "utf8_iter", "utf_types"}


def pins(imports):
    if imports.keys() != SOURCES.keys():
        raise ValueError("Expected exactly the approved audit sources")
    result = {}
    for peer, (repo, path) in SOURCES.items():
        prefix = f"https://raw.githubusercontent.com/{repo}/"
        entry = imports[peer]
        match = re.fullmatch(re.escape(prefix) + r"([a-f0-9]{40})/" + re.escape(path), entry.get("url", ""))
        if not match or entry.keys() != {"url"}:
            raise ValueError(f"{peer} requires an exact commit and the standard criteria")
        result[peer] = match[1]
    return result


def check_publishers(store, lock, local):
    if local.get("trusted") or local.get("wildcard-audits"):
        raise ValueError("Local blanket trust or wildcard grants require a policy change")
    if lock["audits"].keys() != SOURCES.keys():
        raise ValueError("Unexpected peer in imports.lock")
    allowed = FUZZ_GRANTS if store == Path("fuzz/supply-chain") else APPROVED.keys()
    publishers = lock.get("publisher", {})
    for peer, data in lock["audits"].items():
        if data.get("trusted") or (peer != "mozilla" and data.get("wildcard-audits")):
            raise ValueError(f"Unapproved publisher trust from {peer}")
    grants = lock["audits"]["mozilla"].get("wildcard-audits", {})
    if publishers.keys() != grants.keys() or not grants.keys() <= allowed:
        raise ValueError("Review new publisher records before changing the allowlist")
    for name, entries in grants.items():
        grant, = entries
        release, = publishers[name]
        expected = (grant["user-id"], grant["start"], grant["end"], release["version"], release["when"])
        if (expected != APPROVED[name] or release["user-id"] != grant["user-id"]
                or grant["criteria"] != "safe-to-deploy"):
            raise ValueError(f"Unapproved publisher, grant or release for {name}")


def missing(used, source):
    """Match attributed evidence, allowing cargo-vet to discard unmapped peer criteria."""
    def matches(entry, candidate):
        criteria = candidate.get("criteria", [])
        if isinstance(criteria, str):
            criteria = [criteria]
        return (entry["criteria"] in criteria and
                {**candidate, "criteria": entry["criteria"]} == entry)

    return {name for kind in ("audits", "wildcard-audits")
            for name, entries in used.get(kind, {}).items()
            for entry in entries
            if not any(matches(entry, other) for other in source.get(kind, {}).get(name, []))}


def violations(source, names):
    return {(name, entry["violation"], str(entry["criteria"]))
            for name, records in source.get("audits", {}).items() if name in names
            for entry in records if "violation" in entry}


# Only registry versions can appear in the report. Peer notes, author names
# and arbitrary text in a delta must never reach Actions commands or Markdown.
RELEASE = r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?"


def audit_edge(entry, criterion):
    criteria = entry.get("criteria", [])
    if isinstance(criteria, str):
        criteria = [criteria]
    if entry.get("importable", True) is not True or not isinstance(criteria, list):
        return None
    if "safe-to-deploy" not in criteria and not (
            criterion == "safe-to-run" and "safe-to-run" in criteria):
        return None

    version, delta = entry.get("version"), entry.get("delta")
    if isinstance(version, str) and delta is None and re.fullmatch(RELEASE, version):
        return None, version
    if isinstance(delta, str) and version is None:
        match = re.fullmatch(rf"({RELEASE}) *-> *({RELEASE})", delta)
        if match:
            return match.groups()
    return None


def audit_path(sources, name, version, criterion):
    """Find explicit peer evidence only. Never start a chain at an exemption."""
    if criterion not in ("safe-to-deploy", "safe-to-run"):
        return []
    edges = defaultdict(list)
    for peer in SOURCES:
        for entry in sources.get(peer, {}).get("audits", {}).get(name, []):
            # Leave conflicting ranges to the maintainer and cargo-vet.
            if "violation" in entry:
                return []
            edge = audit_edge(entry, criterion)
            if edge:
                start, end = edge
                edges[start].append((end, peer))

    # None represents a full audit. Follow deltas in their declared direction.
    queue = deque([None])
    reached = {}
    while queue and version not in reached:
        start = queue.popleft()
        for end, peer in edges[start]:
            if end not in reached:
                reached[end] = start, peer
                queue.append(end)
    if version not in reached:
        return []
    path = []
    while version is not None:
        start, peer = reached[version]
        path.append((peer, version))
        version = start
    return path[::-1]


def fetch(peer, revision):
    repo, path = SOURCES[peer]
    url = f"https://raw.githubusercontent.com/{repo}/{revision}/{path}"
    limit = 8 * 1024 * 1024
    with urlopen(url, timeout=30) as response:
        data = response.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"Oversized audit set from {peer}")
    return hashlib.sha256(data).digest(), tomllib.loads(data.decode())


def verify(revisions, stores, names, upstream):
    """Read pinned data on CI. Only the scheduled/manual comparison reads moving heads."""
    errors = []
    snapshots, heads = {}, {}
    for peer, revision in revisions.items():
        digest, pinned = fetch(peer, revision)
        snapshots[peer] = pinned
        for store in stores:
            lost = missing(store["audits"][peer], pinned)
            if lost:
                errors.append(f"{peer} pinned evidence missing for {sorted(lost)}")
        if not upstream:
            continue
        latest_digest, latest = fetch(peer, "main")
        heads[peer] = latest
        if latest_digest != digest:
            print(f"{peer} audit data changed since {revision}. Review the upstream diff.")
        for store in stores:
            lost = missing(store["audits"][peer], latest)
            if lost:
                errors.append(f"{peer} withdrew or changed evidence for {sorted(lost)}")
        added = violations(latest, names) - violations(pinned, names)
        if added:
            errors.append(f"{peer} added violations for {sorted({row[0] for row in added})}")
    return errors, snapshots, heads
