"""Exercise both guest senders with real disk pressure on a disposable volume."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory, TemporaryFile

from limited_volume import low_space, volume
from test_share import COMMIT, REVEAL, VAULT, create, enroll, enroll_company, run_prompted


def run_test(binary, test, **env):
    result = subprocess.run([binary, "--ignored", "--exact", test], env={**os.environ, **env},
                            stdout=subprocess.PIPE, timeout=90, check=True)
    assert b"test result: ok. 1 passed;" in result.stdout, "expected exactly one test"
    print(test, "passed")


def check(binary, desktop, mount):
    with TemporaryDirectory() as folder, TemporaryDirectory(dir=mount) as output:
        root = Path(folder)
        cli = enroll(binary, root)
        company = enroll_company(cli, root)
        source = root / "note.txt"
        source.write_bytes(b"synthetic note")
        target = Path(output) / "attachment.mguest"
        extra = ["--no-sender-copy"]
        with low_space(mount):
            with TemporaryFile() as stdout, TemporaryFile() as stderr:
                feedback = run_prompted(cli + ["encrypt", source, "--guest", "--out", target, *extra],
                                        [(COMMIT, b"yes"), VAULT], 1, private=True,
                                        stdout=stdout, stderr=stderr)
                stderr.seek(0)
                diagnostic = stderr.read()
                assert b"Not enough space on the destination drive" in diagnostic
                assert not stdout.tell() and b"MG1-" not in diagnostic + feedback
                assert REVEAL not in feedback and b"Public reference" not in feedback
            assert not list(Path(output).iterdir())
            assert source.read_bytes() == b"synthetic note"
            run_test(desktop, "tests::guest_publication_on_a_small_volume",
                     MOOSEOFT_TEST_GUEST_DISK=str(mount))
        create(cli, source, target, extra=extra, company=company)
        assert target.is_file()
        print("Guest CLI refused the full destination without a key or output and retried successfully")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="opt-in guest CLI")
    parser.add_argument("desktop", type=Path, help="opt-in Desktop test executable")
    parser.add_argument("--tmpfs", type=Path, help="empty 8 MiB tmpfs on an isolated Linux runner")
    parser.add_argument("--platform", type=Path, help="Linux platform test executable")
    args = parser.parse_args()
    with volume(args.tmpfs) as mount:
        if sys.platform == "linux":
            if not args.platform:
                parser.error("--platform is required on Linux")
            run_test(args.platform, "publication_tests::isolated_tmpfs_runs_out_of_space_before_publication",
                     TMPDIR=str(mount))
        check(args.binary.resolve(), args.desktop.resolve(), mount)
