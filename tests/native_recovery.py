"""Run one native enrollment test on a disposable hosted account without logging its output."""

from contextlib import contextmanager, nullcontext
import json
import os
from pathlib import Path
import platform
import re
import secrets
import shlex
import subprocess
import sys
import tempfile


def keychain(*args):
    return subprocess.run(
        ["/usr/bin/security", *args], check=True, capture_output=True, text=True, timeout=30
    ).stdout


@contextmanager
def temporary_keychain(directory):
    previous = shlex.split(keychain("default-keychain", "-d", "user"))
    search = shlex.split(keychain("list-keychains", "-d", "user"))
    if len(previous) != 1 or not search:
        raise RuntimeError("Cannot restore the initial Keychain settings")
    path = str(directory / "enrollment.keychain-db")
    password = secrets.token_hex(32)
    keychain("create-keychain", "-p", password, path)
    try:
        keychain("list-keychains", "-d", "user", "-s", path)
        keychain("default-keychain", "-d", "user", "-s", path)
        keychain("unlock-keychain", "-p", password, path)
        selected = shlex.split(keychain("default-keychain", "-d", "user"))
        if len(selected) != 1 or not Path(selected[0]).samefile(path):
            raise RuntimeError("Disposable Keychain is not selected")
        yield
    finally:
        try:
            keychain("list-keychains", "-d", "user", "-s", *search)
            keychain("default-keychain", "-d", "user", "-s", previous[0])
        finally:
            keychain("delete-keychain", path)


def verify(result):
    summary = re.findall(rb"^test result: ok\. 1 passed; 0 failed; 0 ignored;", result.stdout, re.M)
    if result.returncode or len(summary) != 1:
        raise RuntimeError("Native test failed or did not run exactly once")


def main():
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("A disposable hosted runner is required")
    tests = {
        "darwin": "profile::native_tests::unpublished_native_enrollments_are_reconciled",
        "win32": "profile::dpapi_tests::interrupted_dpapi_enrollment_reopens_and_retries",
    }
    test = tests[sys.platform]
    print("Building the native test binary", flush=True)
    build = subprocess.run(
        ["cargo", "test", "--locked", "--release", "-p", "mooseoft-app", "--lib",
         "--no-run", "--message-format=json"], capture_output=True, check=True, timeout=1200,
    )
    print("Selecting the test executable", flush=True)
    (binary,) = [
        item["executable"] for item in map(json.loads, build.stdout.splitlines())
        if item.get("executable") and item["target"]["name"] == "mooseoft_app"
        and item["profile"]["test"]
    ]
    with tempfile.TemporaryDirectory() as folder:
        store = temporary_keychain(Path(folder)) if sys.platform == "darwin" else nullcontext()
        print("Preparing the disposable account", flush=True)
        with store:
            print("Running the isolated test", flush=True)
            result = subprocess.run(
                [binary, "--ignored", "--exact", test, "--nocapture"], capture_output=True, timeout=180,
                env={**os.environ, "TEMP": folder, "TMP": folder, "TMPDIR": folder},
            )
            if result.returncode:
                # Match only constant stage names. Never forward test diagnostics.
                for stage in ("interrupt", "retry", "conflict", "encrypt", "damaged",
                              "relocate", "decrypt", "cleanup"):
                    if f"stage={stage}".encode() in result.stderr.splitlines():
                        print(f"Reached {stage}")
            verify(result)
            print("Verified one native test, cleaning up", flush=True)
    sha = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as output:
        print(f"{platform.system()} {platform.release()} {platform.machine()} at {sha}: 1 test passed.", file=output)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        # Even command exceptions may contain a Keychain password or account data.
        sys.exit("Native enrollment build, verification or cleanup failed. Reproduce in a disposable account.")
