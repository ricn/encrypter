"""Exchange binary stdin/stdout with reference age for both native hybrid and classic recipients."""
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
        recipients = []
        for kind, flags in [("classic", []), ("hybrid", ["-pq"])]:
            key = Path(directory) / f"{kind}.txt"
            run(["age-keygen", *flags, "-o", key])
            recipient = run(["age-keygen", "-y", key]).decode().strip()
            recipients.append(recipient)
            for length in [0, 1, 65535, 65536, 65537, 131072]:
                source = (bytes(range(256)) * ((length + 255) // 256))[:length]
                encrypted = run([binary, "raw", "encrypt", "-", "--out", "-", "--recipient", recipient], source)
                assert run(["age", "-d", "-i", key], encrypted) == source
                encrypted = run(["age", "-r", recipient], source)
                assert run([binary, "raw", "decrypt", "-", "--out", "-", "--identity-file", key], encrypted) == source
        mixed = subprocess.run([binary, "raw", "encrypt", "-", "--out", "-",
                                "--recipient", recipients[0], "--recipient", recipients[1]],
                               input=b"test", capture_output=True)
        assert mixed.returncode != 0 and not mixed.stdout


if __name__ == "__main__":
    main()
