"""Prepare the artifact inventory for an AI-assisted review without checking out or running PR code."""

import argparse
import json
from pathlib import Path

from dependency_reviews import artifact, commit, critical_changes, read_toml


def changes(previous, current, crate=None):
    def describe(artifacts):
        return [{"name": name, "version": version, "checksum": checksum}
                for name, version, checksum in sorted(artifacts, key=lambda a: (a[0], a[1], a[2] or ""))
                if not crate or name == crate]

    before = {artifact(pkg) for pkg in previous["package"]}
    after = {artifact(pkg) for pkg in current["package"]}
    result = {
        "added": describe(after - before),
        "removed": describe(before - after),
        "critical_reviews": describe(critical_changes(previous, current)),
    }
    if crate:
        result["locked"] = describe(after)
    return result


def inventory(base, head, crate):
    workspaces = {}
    for lock in (Path("Cargo.lock"), Path("fuzz/Cargo.lock")):
        workspaces[lock.as_posix()] = changes(read_toml(lock, base), read_toml(lock, head), crate)
    return {"base": base, "head": head, "workspaces": workspaces}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="origin/main")
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--crate", help="focus on this crate, including unchanged versions")
    args = parser.parse_args()
    print(json.dumps(inventory(commit(args.base), commit(args.head), args.crate), indent=2))


if __name__ == "__main__":
    main()
