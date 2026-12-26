"""Run a bounded selection of security mutations and print only aggregate counts."""

import json
from pathlib import Path
import re
import subprocess
import tempfile

VERSION = "27.1.0"
# Match descriptions independently of line numbers. Check the exact set again after execution.
CASES = (
    "replace Audience::matches_card -> bool with true",
    "replace == with != in VerifiedPackage::role",
    "delete ! in Profile::encryption_audience",
    "replace Profile::check_current_policy -> Result<()> with Ok(())",
    "replace != with == in CheckedExport::save",
    "replace CheckedExport::save -> Result<()> with Ok(())",
)


def verified(report):
    baseline, *results = report["outcomes"]
    if baseline["scenario"] != "Baseline" or baseline["summary"] != "Success":
        return False
    if report["cargo_mutants_version"] != VERSION:
        return False
    if report["total_mutants"] != len(CASES) or report["caught"] != len(CASES):
        return False
    if any(report[key] for key in ("missed", "unviable", "timeout")):
        return False
    names = []
    for outcome in results:
        if outcome["summary"] != "CaughtMutant":
            return False
        name = outcome["scenario"]["Mutant"]["name"]
        names.append(name.split(": ", 1)[-1])
    return sorted(names) == sorted(CASES)


def main():
    pattern = r": (" + "|".join(re.escape(case) for case in CASES) + ")$"
    with tempfile.TemporaryDirectory() as work:
        # Use cargo-mutants' scratch copy. Never edit the user's checkout in place.
        command = [
            "cargo", "mutants", "--profile", "release", "--cargo-arg=--locked",
            "--cargo-test-arg=--no-fail-fast", "--baseline", "run", "--no-shuffle",
            "--jobs", "1", "--build-timeout", "600", "--timeout", "180",
            "--output", work, "--re", pattern,
            # cargo-mutants 27.1.0 bypasses --re for struct field deletions.
            # Limit mutation discovery to the files that own the six decisions.
            "--file", "crates/mooseoft-app/src/files.rs",
            "--file", "crates/mooseoft-app/src/profile.rs",
            "--file", "crates/mooseoft-file/src/package.rs",
        ]
        for package in ("mooseoft-app", "mooseoft-file"):
            command.extend(["-p", package, "--test-package", package])
        result = subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        report = json.loads((Path(work) / "mutants.out/outcomes.json").read_text())
        print("caught={caught:d} missed={missed:d} unviable={unviable:d} timed_out={timeout:d}".format(**report))
        return verified(report) and result.returncode == 0


if __name__ == "__main__":
    try:
        ok = main()
    except (OSError, KeyError, TypeError, ValueError):
        ok = False
    if not ok:
        raise SystemExit("Check the baseline, selection and results privately. See CONTRIBUTING.md.")
