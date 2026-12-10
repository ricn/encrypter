"""Verify the Gitleaks rules using the published recovery vector and a dummy token."""

import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def main(scanner):
    vector = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_text())
    words = vector["mnemonic"].split()
    with tempfile.TemporaryDirectory() as temp:
        samples = Path(temp) / "samples"
        samples.mkdir()
        (samples / "versioned.txt").write_text("v1:\n" + "\n".join(words))
        (samples / "plain.txt").write_text(" ".join(words))
        (samples / "numbered.txt").write_text(
            "".join(f"{i:2}. {word}\r\n" for i, word in enumerate(words, 1))
        )
        dummy = hashlib.sha256(b"local scanner fixture").hexdigest()[:36]
        (samples / "token.txt").write_text("ghp_" + dummy)
        (samples / "short.txt").write_text("v1: " + " ".join(words[:-1]))

        report = Path(temp) / "findings.json"
        result = subprocess.run([
            scanner, "dir", "--config", str(ROOT / ".gitleaks.toml"), "--redact=100",
            "--no-banner", "--log-level", "error", "--report-path", str(report), str(samples),
        ])
        assert result.returncode == 1, f"Expected a detection, got exit code {result.returncode}"
        findings = json.loads(report.read_text())
        assert all(row["Secret"] == "REDACTED" for row in findings)
        detected = {(Path(row["File"]).name, row["RuleID"]) for row in findings}
        assert detected == {
            ("versioned.txt", "mooseoft-versioned-recovery"),
            ("plain.txt", "mooseoft-plain-recovery"),
            ("numbered.txt", "mooseoft-numbered-recovery"),
            ("token.txt", "github-pat"),
        }, detected


if __name__ == "__main__":
    main(sys.argv[1])
