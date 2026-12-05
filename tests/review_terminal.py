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
                assert b"Earlier signed v1 encryption (age)" in prompt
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


def run_prompted(command, replies, expected_status=0, *, redirect_stderr=False):
    master, slave = pty.openpty()
    with os.fdopen(master, "r+b", buffering=0) as terminal, os.fdopen(slave, "rb") as tty:
        with subprocess.Popen(command, stdin=tty, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL if redirect_stderr else tty,
                              preexec_fn=claim_terminal) as child:
            tty.close()
            try:
                for prompt, answer in replies:
                    output = read_terminal(terminal, prompt)
                    response = answer(output) if callable(answer) else answer
                    terminal.write(response + b"\n")
                output = read_terminal(terminal)
                assert child.wait(timeout=15) == expected_status, output
                return output
            finally:
                if child.poll() is None:
                    child.kill()


def check_collection(binary, folder, fixture):
    folder = Path(folder)
    words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].encode()
    paper = (b"24 English recovery words: ", words)
    cli = [binary, "--home", folder / "sender"]
    run_prompted(cli + ["identity", "recover", "--name", "Collection fixture", "--vault"], [
        paper, (b"Type yes to enroll a replacement: ", b"yes"),
        (b"Choose a vault passphrase: ", b"fixture pass"), (b"Repeat the vault passphrase: ", b"fixture pass"),
    ])
    report = folder / "Letter.txt"
    report.write_bytes(b"Hello!\n")
    photos = folder / "Photos"
    (photos / "Summer" / "Empty").mkdir(parents=True)
    (photos / "Summer" / "photo.bin").write_bytes(bytes(range(256)))
    cipher = folder / "parcel.moose.age"
    run_prompted(cli + ["encrypt", report, photos, "--out", cipher], [(b"Vault passphrase: ", b"fixture pass")])
    restored = folder / "opened"
    run_prompted([binary, "--home", folder / "fresh", "decrypt", cipher, "--out-dir", restored,
                  "--recovery", "--review"], [paper, (b"Type yes to proceed: ", b"yes")])
    assert (restored / "Letter.txt").read_bytes() == report.read_bytes()
    assert (restored / "Photos/Summer/photo.bin").read_bytes() == bytes(range(256))
    assert list((restored / "Photos/Summer/Empty").iterdir()) == []
    return cipher


def check_fixed_signed_recovery(binary, folder, fixture):
    words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].encode()
    expected = (fixture / "age/message.txt").read_bytes()

    def approve(report):
        assert b"File encryption  ML-KEM-1024 + P-384 / AES-256-GCM" in report
        return b"yes"

    for kind, option in [("signed", "--out"), ("collection", "--out-dir")]:
        home = Path(folder) / f"clean-{kind}"
        out = Path(folder) / f"fixed-{kind}"
        run_prompted([binary, "--home", home, "decrypt", fixture / f"packages/{kind}-v1.moose",
                      "--recovery", "--review", option, out],
                     [(b"24 English recovery words: ", words), (b"Type yes to proceed: ", approve)])
        if kind == "collection":
            assert list(out.iterdir()) == [out / "message.txt"]
            out = out / "message.txt"
        assert out.read_bytes() == expected


def check_trusted_legacy_archive(binary, folder, fixture):
    home = Path(folder) / "legacy-owner"
    home.mkdir()
    fingerprint = json.loads((fixture / "identity/recovery-v1.json").read_text())["fingerprint"]
    (home / f"{fingerprint}.profile").write_bytes((fixture / "identity/legacy-v1.profile").read_bytes())
    out = home / "restored.txt"
    cmd = [binary, "--home", home, "decrypt", fixture / "packages/trusted-sender-v1.moose.age", "--out", out]
    unlock = (b"Vault passphrase: ", b"public fixture")

    def check_report(report):
        assert b"Verified sender" in report and b"Earlier signed v1 encryption (age)" in report
        assert not out.exists()
        return b"yes"

    report = run_prompted(cmd, [unlock], expected_status=5)
    check_report(report)
    run_prompted([*cmd, "--review"], [unlock, (b"Type yes to proceed: ", check_report)])
    assert out.read_bytes() == (fixture / "age/message.txt").read_bytes()


def check_exposed_words(binary, directory, fixture):
    home = Path(directory) / "incident"
    cli = [binary, "--home", home]
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    old = vector["fingerprint"]
    words = vector["mnemonic"].encode()
    passphrase = b"disposable test vault"
    set_pass = [(b"Choose a vault passphrase: ", passphrase), (b"Repeat the vault passphrase: ", passphrase)]
    paper = (b"24 English recovery words: ", words)
    run_prompted(cli + ["identity", "recover", "--name", "Owner", "--vault"], [
        paper, (b"Type yes to enroll a replacement: ", b"yes"), *set_pass,
    ])

    old_cli = cli + ["--identity", old]
    old_device = cli_device_code(old_cli)
    old_card = home / "original.contact"
    run_prompted(old_cli + ["contact", "export", "--out", old_card], [(b"Vault passphrase: ", passphrase)])
    def confirm_exposure(prompt):
        assert b"Owner" in prompt and old.encode() in prompt and old_device in prompt, prompt
        return b"yes"

    # Capture only the throwaway backup generated in this test's private PTY.
    generated = {}
    def confirm_word(output):
        generated.update(re.findall(rb"(?m)^ *(\d+)\. ([a-z]+)\r?$", output))
        position = re.search(rb"Enter backup word (\d+): ", output)
        return generated[position[1]]

    run_prompted(cli + ["--identity", old, "identity", "exposed", "--vault"], [
        (b"create fresh recovery words? Type yes: ", confirm_exposure), (b"Type yes to show them: ", b"yes"),
        (b"Enter backup word ", confirm_word), (b"Enter backup word ", confirm_word), *set_pass,
    ], redirect_stderr=True)
    identities = [row.split()[0] for row in subprocess.check_output(cli + ["identity", "list"], text=True).splitlines()]
    fresh, = [fp for fp in identities if fp != old]
    archive = fixture / "packages/signed-v1.moose.age"
    protected = home / "personal.moose.age"
    run_prompted(cli + ["--identity", old, "decrypt", archive, "--recovery", "--review",
                        "--protect-for", fresh, "--out", protected], [
        paper, (b"Vault passphrase: ", passphrase), (b"Type yes to proceed: ", b"yes"),
    ])
    reopened = home / "reopened.txt"
    run_prompted(cli + ["--identity", fresh, "decrypt", protected, "--out", reopened], [(b"Vault passphrase: ", passphrase)])
    assert reopened.read_bytes() == (fixture / "age/message.txt").read_bytes()

    # Observe two identities using the same alias. The old retired alias now resolves to the replacement.
    observer = [binary, "--home", home / "observer"]
    run_prompted(observer + ["identity", "create", "--name", "Observer", "--vault"], [
        (b"Type yes to show them: ", b"yes"), (b"Enter backup word ", confirm_word),
        (b"Enter backup word ", confirm_word), *set_pass,
    ])
    subprocess.run(observer + ["contact", "import", old_card, "--as", "Client"], check=True, capture_output=True)
    retire = observer + ["contact", "retire", "Client"]
    root_prompt = b"Permanently retire this entire fingerprint? Type yes: "
    run_prompted(retire + ["--exposed-words"], [(root_prompt, b"yes")])
    fresh_cli = cli + ["--identity", fresh]
    new_card = home / "replacement.contact"
    run_prompted(fresh_cli + ["contact", "export", "--out", new_card], [(b"Vault passphrase: ", passphrase)])
    subprocess.run(observer + ["contact", "import", new_card, "--as", "Client"], check=True, capture_output=True)
    new_device = cli_device_code(fresh_cli)
    def decline_retirement(prompt):
        assert b"Client" in prompt and fresh.encode() in prompt and new_device in prompt, prompt
        assert old.encode() not in prompt and old_device not in prompt
        return b"no"
    for cmd, question in [(retire, b"Permanently retire this lost device? Type yes: "),
                          (retire + ["--exposed-words"], root_prompt)]:
        run_prompted(cmd, [(question, decline_retirement)], expected_status=1, redirect_stderr=True)


def cli_device_code(cli):
    details = subprocess.check_output(cli + ["identity", "show"])
    return re.search(rb"(?m)^Device code  ([0-9a-f]{64})$", details)[1]


def check_recovery_confirmation(binary, directory, fixture):
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    fingerprint = vector["fingerprint"]
    paper = (b"24 English recovery words: ", vector["mnemonic"].encode())
    home = Path(directory) / "upgrade"
    home.mkdir()
    cli = [binary, "--home", home]
    profile = home / f"{fingerprint}.profile"
    legacy = (fixture / "identity/legacy-v1.profile").read_bytes()
    profile.write_bytes(legacy)
    old_name = subprocess.check_output(cli + ["identity", "show"]).splitlines()[0]
    old_device = cli_device_code(cli)

    def check_target(prompt):
        compact = prompt.replace(b" ", b"")
        assert fingerprint.encode() in compact and old_device in compact and old_name in prompt, prompt
        return b"no"

    recover = cli + ["identity", "recover", "--name", "Upgraded device", "--vault"]
    question = b"Type yes to upgrade this installation: "
    run_prompted(recover, [paper, (question, check_target)], expected_status=1, redirect_stderr=True)
    assert profile.read_bytes() == legacy
    run_prompted(recover, [paper, (question, b"yes"), (b"Vault passphrase: ", b"public fixture")],
                 redirect_stderr=True)
    assert cli_device_code(cli) != old_device

    def check_paper(prompt):
        assert fingerprint.encode() in prompt.replace(b" ", b""), prompt
        return b"no"

    empty = Path(directory) / "fresh-enrollment"
    run_prompted([binary, "--home", empty, "identity", "recover", "--name", "Fresh", "--vault"],
                 [paper, (b"Type yes to enroll a replacement: ", check_paper)],
                 expected_status=1, redirect_stderr=True)
    assert not list(empty.glob("*.profile"))


def check_company_retirement_exit_status(binary, directory, fixture):
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    issuer = [binary, "--home", Path(directory) / "issuer"]
    custodian = [binary, "--home", Path(directory) / "custodian"]
    passphrase = b"disposable test vault"
    # Distinct public BIP39 fixtures keep the issuer and recovery-recipient branches independent.
    for cli, name, words in [(issuer, "Issuer", vector["mnemonic"].encode()),
                             (custodian, "Custodian", b"zoo " * 23 + b"vote")]:
        run_prompted(cli + ["identity", "recover", "--name", name, "--vault"], [
            (b"24 English recovery words: ", words), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", passphrase), (b"Repeat the vault passphrase: ", passphrase),
        ])
    card = Path(directory) / "custodian.contact"
    run_prompted(custodian + ["contact", "export", "--out", card], [(b"Vault passphrase: ", passphrase)])
    subprocess.run(issuer + ["contact", "import", card], check=True, capture_output=True)
    subprocess.run(issuer + ["contact", "verify", "Custodian", "--device-code", cli_device_code(custodian)],
                   check=True, capture_output=True)
    policy = Path(directory) / "company.policy"
    run_prompted(issuer + ["policy", "issue", "--recipient", "Custodian", "--revision", "1", "--out", policy],
                 [(b"24 English recovery words: ", vector["mnemonic"].encode())])
    for cli, guidance in [(issuer, b"new company policy authority"), (custodian, b"new recovery recipient")]:
        subprocess.run(cli + ["policy", "install", policy, "--authority", vector["fingerprint"]],
                       check=True, capture_output=True)
        command = cli + ["identity", "exposed"]
        question = b"before setting up a replacement company policy? Type yes: "
        run_prompted(command, [(question, b"no")], expected_status=1)
        assert b"Archive-only" not in subprocess.check_output(cli + ["identity", "show"])
        identities = subprocess.check_output(cli + ["identity", "list"])
        output = run_prompted(command, [(question, b"yes")])
        assert guidance in output, output
        assert b"Archive-only" in subprocess.check_output(cli + ["identity", "show"])
        assert subprocess.check_output(cli + ["identity", "list"]) == identities


def authority_copy(binary, fixture, home, target, issuer, out):
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    run_prompted([binary, "--home", home, "--identity", vector["fingerprint"], "decrypt",
                  fixture / "packages/signed-v1.moose", "--recovery", "--review", "--protect-for", target,
                  "--replacement-authority", issuer, "--out", out], [
        (b"24 English recovery words: ", vector["mnemonic"].encode()),
        (b"Vault passphrase: ", b"test vault"), (b"Type yes to proceed: ", b"yes"),
    ])


def company_exchange(binary, fixture, home, employee, desktop_archive, project, cli_archive):
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    paper = (b"24 English recovery words: ", vector["mnemonic"].encode())
    work = Path(cli_archive).parent
    restored = work / "restored-cli"
    run_prompted([binary, "--home", work / "clean-cli", "decrypt", desktop_archive,
                  "--recovery", "--review", "--out-dir", restored],
                 [paper, (b"Type yes to proceed: ", b"yes")])
    assert (restored / "design.txt").read_bytes() == (Path(project) / "design.txt").read_bytes()

    company = [binary, "--home", home, "--identity", vector["fingerprint"]]
    sender = [binary, "--home", home, "--identity", employee]
    policy = work / "revision-two.policy"
    run_prompted(company + ["policy", "issue", "--revision", "2", "--out", policy], [paper])
    subprocess.run(sender + ["policy", "install", policy, "--authority", vector["fingerprint"]], check=True)
    status = subprocess.check_output(sender + ["policy", "show"])
    assert b"Revision  2" in status and vector["fingerprint"].encode() in status
    run_prompted(sender + ["encrypt", project, "--out", cli_archive], [(b"Vault passphrase: ", b"test vault")])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft")
    fixture = Path(__file__).resolve().parents[1] / "testdata"
    parser.add_argument("--company-exchange", nargs=5, metavar=("HOME", "EMPLOYEE", "DESKTOP_ARCHIVE", "PROJECT", "CLI_ARCHIVE"))
    parser.add_argument("--authority-copy", nargs=4, metavar=("HOME", "TARGET", "ISSUER", "OUTPUT"))
    args = parser.parse_args()
    binary = args.mooseoft
    if args.company_exchange:
        company_exchange(binary, fixture, *args.company_exchange)
        raise SystemExit(0)
    if args.authority_copy:
        authority_copy(binary, fixture, *args.authority_copy)
        raise SystemExit(0)
    with tempfile.TemporaryDirectory() as home:
        for answer in (b"no", b"yes"):
            check_export(binary, home, fixture, answer)
        check_fixed_signed_recovery(binary, home, fixture)
        check_trusted_legacy_archive(binary, home, fixture)
        check_recovery_confirmation(binary, home, fixture)
        check_company_retirement_exit_status(binary, home, fixture)
        check_collection(binary, home, fixture)
        check_exposed_words(binary, home, fixture)
