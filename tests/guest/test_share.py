"""Unix terminal checks. The disposable key stays in memory and off test logs."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
from review_terminal import cli_device_code, run_prompted

VAULT = (b"Vault passphrase: ", b"test vault")
COMPANY_PAPER = (b"24 English recovery words: ", b"zoo " * 23 + b"vote")
COMMIT = b"Type yes to create this guest attachment: "
REVEAL = b"Type yes to show the guest key: "
KEY = rb"MG1-[A-Z2-7]{4}(?:-[A-Z2-7]{4}){13}"


def enroll(binary, folder, *, words=None):
    if words is None:
        words = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_text())["mnemonic"].encode()
    cli = [binary, "--home", folder / "sender"]
    run_prompted(cli + ["identity", "recover", "--name", "Local sender", "--vault"], [
        (b"24 English recovery words: ", words),
        (b"Type yes to enroll a replacement: ", b"yes"),
        (b"Choose a vault passphrase: ", VAULT[1]), (b"Repeat the vault passphrase: ", VAULT[1]),
    ])
    return cli


def enroll_company(cli, folder):
    vector = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_text())
    custodian = [cli[0], "--home", folder / "custodian"]
    run_prompted(custodian + ["identity", "recover", "--name", "Custodian", "--vault"], [
        COMPANY_PAPER, (b"Type yes to enroll a replacement: ", b"yes"),
        (b"Choose a vault passphrase: ", VAULT[1]), (b"Repeat the vault passphrase: ", VAULT[1]),
    ])
    card = folder / "custodian.contact"
    run_prompted(custodian + ["contact", "export", "--out", card], [VAULT])
    subprocess.run(cli + ["contact", "import", card], check=True, capture_output=True)
    head = cli_device_code(custodian)
    subprocess.run(cli + ["contact", "verify", "Custodian", "--device-code", head],
                   check=True, capture_output=True)
    fingerprint = subprocess.check_output(cli + ["contact", "list", "--ready"]).split()[1]
    policy = folder / "company.policy"
    run_prompted(cli + ["policy", "issue", "--recipient", "Custodian", "--revision", "1", "--out", policy],
                 [(b"24 English recovery words: ", vector["mnemonic"].encode())])
    for profile in (cli, custodian):
        subprocess.run(profile + ["policy", "install", policy, "--authority", vector["fingerprint"]],
                       check=True, capture_output=True)
    return (b"Required company recovery  Custodian", fingerprint, head)


def create(cli, source, out, *, extra=(), cancel=False, collision=False, reveal=True,
           company=(), change=None, with_reference=False):
    reference = None

    def commit(report):
        assert b"Anyone with" in report and not out.exists() and b"MG1-" not in report
        assert b"Beta" in report and b"https://open.mooseoft.com/" in report
        assert b"local testing" not in report
        assert (b"Include me  yes" in report) == ("--no-sender-copy" not in extra)
        assert all(value in report for value in company)
        return b"no" if cancel else b"yes"

    def unlock(prompt):
        assert not out.exists() and b"MG1-" not in prompt
        if change:
            change()
        if collision:
            out.write_bytes(b"occupied")
        return VAULT[1]

    def show(prompt):
        nonlocal reference
        reference = re.search(rb"Public reference  ([A-Z2-7]{4})  ", prompt)[1]
        assert b"Public reference" in prompt and b"https://open.mooseoft.com/" in prompt
        assert b"MG1-" not in prompt and out.is_file()
        return b"yes" if reveal else b"no"

    replies = [(COMMIT, commit)]
    if not cancel:
        replies.append((VAULT[0], unlock))
        if not collision and not change:
            replies.append((REVEAL, show))
    failed = cancel or collision or not reveal or change is not None
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        feedback = run_prompted(cli + ["encrypt", source, "--guest", "--out", out, *extra],
                                replies, int(failed), stdout=stdout, stderr=stderr, private=True)
        stdout.seek(0)
        stderr.seek(0)
        assert not stdout.read() and b"MG1-" not in stderr.read()
    if failed:
        assert b"MG1-" not in feedback
        assert out.exists() == (not cancel and not change)
        if collision:
            assert out.read_bytes() == b"occupied"
        return
    match = re.search(KEY, feedback)
    assert match and len(re.findall(KEY, feedback)) == 1
    assert b"Send the key separately " in feedback and reference in feedback
    assert b"https://open.mooseoft.com/" in feedback
    if with_reference:
        return match[0], reference
    return match[0].decode("ascii")


def check_custodian(binary, folder, share, source):
    custodian = [binary, "--home", folder / "custodian"]
    approve = (b"Type yes to proceed: ", b"yes")
    daily = folder / "custodian-daily"
    run_prompted(custodian + ["decrypt", share, "--review", "--out", daily], [VAULT, approve])
    restored = folder / "custodian-paper"
    run_prompted([binary, "--home", folder / "fresh", "decrypt", share, "--recovery",
                  "--review", "--out", restored], [COMPANY_PAPER, approve])
    assert daily.read_bytes() == restored.read_bytes() == source.read_bytes()


def interrupted_handoff(cli, source, folder):
    """Stop the disposable process on either side of publication, before key reveal."""
    class StopAtPrompt(Exception):
        pass

    target = folder / "interrupted.mguest"
    command = cli + ["encrypt", source, "--guest", "--out", target]
    for published in (False, True):
        def stop(prompt):
            assert b"MG1-" not in prompt and target.exists() == published
            assert (b"Public reference" in prompt) == published
            # run_prompted kills and reaps its child if a reply callback exits.
            raise StopAtPrompt

        replies = [(COMMIT, b"yes")]
        replies.extend([VAULT, (REVEAL, stop)] if published else [(VAULT[0], stop)])
        with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
            try:
                run_prompted(command, replies, stdout=stdout, stderr=stderr, private=True)
            except StopAtPrompt:
                pass
            else:
                raise AssertionError("missed the interruption point")
            stderr.seek(0)
            assert not stdout.tell() and b"MG1-" not in stderr.read()
        assert target.exists() == published
    recovered = folder / "interrupted-retained"
    run_prompted(cli + ["decrypt", target, "--out", recovered], [VAULT], private=True)
    assert recovered.read_bytes() == source.read_bytes()


def check(binary, folder):
    cli = enroll(binary, folder)
    source = folder / "sample.txt"
    source.write_bytes(b"small synthetic sample")
    out = folder / "share.mguest"
    guest = cli + ["encrypt", "--guest"]
    preview = subprocess.check_output(guest + [source, "--preview"])
    assert b"Anyone with" in preview and b"Include me  yes" in preview and b"MG1-" not in preview
    assert b"Beta" in preview and b"https://open.mooseoft.com/" in preview
    assert b"local testing" not in preview
    for args in ([source, "--out", out], [source, "--preview", "--to", "A"],
                 ["-", "--preview"], [source, "--out", "-"], [folder, "--preview"],
                 [source, source, "--preview"], [source, "--preview", "--out", out]):
        result = subprocess.run(guest + args, start_new_session=True, capture_output=True,
                                stdin=subprocess.DEVNULL, timeout=10)
        assert result.returncode and not out.exists() and not result.stdout and b"MG1-" not in result.stderr
    fifo = folder / "fifo"
    os.mkfifo(fifo)
    result = subprocess.run(guest + [fifo, "--preview"], capture_output=True, timeout=5)
    assert result.returncode and not result.stdout
    create(cli, source, out, cancel=True)
    create(cli, source, folder / "collision", collision=True)
    create(cli, source, folder / "unrevealed", reveal=False)
    interrupted_handoff(cli, source, folder)
    first = create(cli, source, out)
    second = create(cli, source, folder / "no-copy", extra=["--no-sender-copy"])
    assert first != second
    assert not any(first.encode() in p.read_bytes() or second.encode() in p.read_bytes()
                   for p in folder.rglob("*") if p.is_file())
    with tempfile.TemporaryFile() as output:
        feedback = run_prompted(cli + ["decrypt", folder / "no-copy", "--out", "-"],
                                [VAULT], 3, stdout=output)
        assert not output.tell() and b"MG1-" not in feedback and b"--archive" not in feedback
    words = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_text())["mnemonic"]
    recovered = folder / "paper"
    run_prompted([binary, "--home", folder / "empty", "decrypt", out, "--out", recovered,
                  "--recovery", "--review"],
                 [(b"24 English recovery words: ", words.encode()), (b"Type yes to proceed: ", b"yes")])
    assert recovered.read_bytes() == source.read_bytes()
    restored = folder / "restored"
    run_prompted(cli + ["decrypt", out, "--out", restored], [VAULT])
    assert restored.read_bytes() == source.read_bytes()

    company = enroll_company(cli, folder)
    extra = ["--no-sender-copy"]
    preview = subprocess.check_output(guest + [source, "--preview", *extra])
    assert b"Include me  no" in preview and b"MG1-" not in preview
    assert all(value in preview for value in company)
    share = folder / "company.mguest"
    create(cli, source, share, company=company, extra=extra)
    check_custodian(binary, folder, share, source)
    self_preview = subprocess.check_output([binary, "--home", folder / "custodian", "encrypt",
                                           source, "--guest", "--preview", *extra])
    assert b"still have access" in self_preview and b"no access" not in self_preview
    assert all(value in self_preview for value in company)
    with tempfile.TemporaryFile() as output:
        run_prompted(cli + ["decrypt", share, "--out", "-"], [VAULT], 3, stdout=output)
        assert not output.tell()
    # Invalidate the verified recovery contact between review and unlocking.
    contacts = next((folder / "sender").glob("*.contacts"))
    create(cli, source, folder / "paused", extra=extra, company=company, change=contacts.unlink)
    refused = subprocess.run(guest + [source, "--preview"], capture_output=True)
    assert refused.returncode and not refused.stdout and b"MG1-" not in refused.stderr


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", type=Path, help="Disposable managed Desktop exchange directory")
    args = parser.parse_args()
    if args.desktop:
        check_custodian(args.binary.resolve(), args.desktop, args.desktop / "share.mguest",
                        args.desktop / "note.txt")
    else:
        with tempfile.TemporaryDirectory() as temp:
            check(args.binary.resolve(), Path(temp))
        print("Guest preview, refusal, terminal-only delivery, retained export and company recovery passed")
