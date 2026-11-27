"""Exchange binary stdin/stdout with reference age and one ephemeral X25519 key."""
import argparse
from pathlib import Path
import subprocess
import tempfile


def run(args, data=b""):
    return subprocess.run(args, input=data, check=True, capture_output=True).stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft")
    binary = parser.parse_args().mooseoft
    with tempfile.TemporaryDirectory() as directory:
        key = Path(directory) / "identity.txt"
        run(["age-keygen", "-o", key])
        recipient = run(["age-keygen", "-y", key]).decode().strip()
        for length in [0, 1, 65535, 65536, 65537, 131072]:
            source = (bytes(range(256)) * ((length + 255) // 256))[:length]
            encrypted = run([binary, "raw", "encrypt", "-", "--out", "-", "--recipient", recipient], source)
            assert run(["age", "-d", "-i", key], encrypted) == source
            encrypted = run(["age", "-r", recipient], source)
            assert run([binary, "raw", "decrypt", "-", "--out", "-", "--identity-file", key], encrypted) == source


if __name__ == "__main__":
    main()
