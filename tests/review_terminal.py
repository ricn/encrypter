"""Exercise signed export approval with stdout and stderr redirected on Unix."""
import argparse
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import subprocess
import tempfile
import termios
import time


def read_terminal(terminal, suffix=None):
    data = bytearray()
    deadline = time.monotonic() + 15
    while suffix is None or suffix not in data:
        ready, _, _ = select.select([terminal], [], [], max(0, deadline - time.monotonic()))
        if not ready:
            raise TimeoutError(f"waiting for {suffix!r}")
        try:
            block = os.read(terminal.fileno(), 4096)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            block = b""  # Linux PTYs report EIO when the last slave closes.
        if not block:
            if suffix is None:
                break
            raise EOFError(f"terminal closed before {suffix!r}")
        data.extend(block)
    return bytes(data)


def claim_terminal():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


def check_export(binary, home, fixture, answer):
    archive = fixture / "packages/signed-v1.moose.age"
    phrase = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"]
    command = [binary, "--home", home, "decrypt", archive, "--recovery", "--review", "--out", "-"]
    master_fd, slave_fd = pty.openpty()
    with os.fdopen(master_fd, "r+b", buffering=0) as terminal, os.fdopen(slave_fd, "rb") as slave, \
            tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as log:
        with subprocess.Popen(command, stdin=slave, stdout=out, stderr=log, preexec_fn=claim_terminal) as child:
            slave.close()
            try:
                read_terminal(terminal, b"24 English recovery words: ")
                os.write(terminal.fileno(), phrase.encode() + b"\n")
                prompt = read_terminal(terminal, b"Type yes to proceed: ")
                assert b"Valid signature from an unverified identity" in prompt
                assert b"historical device status uncertain" in prompt
                sender = re.search(rb"Sender fingerprint  [0-9a-f]{4}(?: [0-9a-f]{4}){15}\b", prompt)
                assert sender and sender.group() in os.pread(log.fileno(), 8192, 0)
                assert os.fstat(out.fileno()).st_size == 0
                os.write(terminal.fileno(), answer + b"\n")
                read_terminal(terminal)
                status = child.wait(timeout=15)
            finally:
                if child.poll() is None:
                    terminal.close()
                    child.kill()
        out.seek(0)
        if answer == b"yes":
            assert status == 0 and out.read() == (fixture / "age/message.txt").read_bytes()
        else:
            assert status != 0 and out.read() == b""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft")
    fixture = Path(__file__).resolve().parents[1] / "testdata"
    binary = parser.parse_args().mooseoft
    with tempfile.TemporaryDirectory() as home:
        for answer in (b"no", b"yes"):
            check_export(binary, home, fixture, answer)
