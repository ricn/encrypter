"""Report existing cargo-vet exemptions separately from uncovered versions."""

import json
import os
from pathlib import Path
import subprocess
import sys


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


if __name__ == "__main__":
    # Evaluate both, even if the application has outstanding reviews.
    results = [report(Path(directory)) for directory in (".", "fuzz")]
    sys.exit(0 if all(results) else 1)
