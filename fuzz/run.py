"""Run each format in a private directory. Only print counts and the replay seed."""

import argparse
import os
from pathlib import Path
import re
import resource
import subprocess
import tempfile

FORMATS = ("envelope", "guest", "package", "collection", "contact", "policy", "profile")
# A header change, truncation, removal and insertion in the fixture edit language.
SEEDS = (b"\x00\x00\x01\x00", b"\xff\xff\x00\x01", b"\x08\x00\x00\x02", b"\x01\x00\x00\x03")


def run(binary, name, seed, nightly):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        for i, data in enumerate(SEEDS):
            (root / str(i)).write_bytes(data)
        # Keep new coverage inputs in memory. All runtime output stays in this directory.
        env = dict(os.environ, MOOSEOFT_FORMAT=name, TMPDIR=work)
        seconds = 180 if nightly else 90
        command = [
            binary, f"-seed={seed}", "-max_len=32", "-rss_limit_mb=2048", "-timeout=60",
            f"-max_total_time={seconds}", "-print_final_stats=1", "-verbosity=0",
            "-seed_inputs=" + ",".join(str(i) for i in range(len(SEEDS))),
        ]
        if not nightly:
            command.append("-runs=512")
        log = root / "stats"
        print(f"format={name} seed={seed}", flush=True)
        try:
            with log.open("wb") as stream:
                subprocess.run(command, cwd=root, env=env, stdout=stream, stderr=subprocess.STDOUT,
                               check=True, timeout=seconds + 90)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
            raise SystemExit(f"{name} failed or timed out. Reproduce privately.") from None
        match = re.search(rb"^stat::number_of_executed_units:\s+(\d+)$", log.read_bytes(), re.M)
        if not match or int(match[1]) <= len(SEEDS) + 1:
            raise SystemExit(f"{name} did not complete a mutation run")
        print(f"{name} passed {int(match[1])} executions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--format", choices=FORMATS)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--nightly", action="store_true")
    args = parser.parse_args()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_FSIZE, (8 << 20, 8 << 20))
    for target in (args.format,) if args.format else FORMATS:
        run(args.binary.resolve(strict=True), target, args.seed, args.nightly)
