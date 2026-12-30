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
import stat
import subprocess
import sys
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


def claim_terminal(fd=0):
    os.setsid()
    fcntl.ioctl(fd, termios.TIOCSCTTY, 0)


def check_export(binary, home, fixture, answer):
    archive = Path(home) / "under-review.moose"
    archive.write_bytes((fixture / "packages/signed-v1.moose").read_bytes())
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
                assert b"ML-KEM-1024 + P-384 / AES-256-GCM" in prompt
                assert b"historical device status uncertain" in prompt
                assert re.search(rb"Sender fingerprint  [0-9a-f]{4}(?: [0-9a-f]{4}){15}\b", prompt)
                sender_details = []
                for label in (b"Sender fingerprint", b"Signing device", b"Membership head", b"Known identity"):
                    value = re.search(label + rb"  ([^\r\n]+)", prompt)
                    assert value, label
                    sender_details.append(value[1].replace(b" ", b""))
                assert os.fstat(out.fileno()).st_size == 0
                # Approval belongs to the staged file even if the input changes.
                archive.write_bytes((fixture / "packages/collection-v1.moose").read_bytes())
                os.write(terminal.fileno(), answer + b"\n")
                read_terminal(terminal)
                status = child.wait(timeout=15)
            finally:
                if child.poll() is None:
                    terminal.close()
                    child.kill()
        out.seek(0)
        log.seek(0)
        feedback = log.read()
        assert all(value not in feedback.replace(b" ", b"") for value in sender_details)
        assert b"historical device status uncertain" in feedback
        assert b"Checking the encrypted file" not in feedback and b"\x1b" not in feedback
        if answer == b"yes":
            assert status == 0 and out.read() == (fixture / "packages/message.txt").read_bytes()
            assert b"Decrypted file written to standard output" in feedback
        else:
            assert status != 0 and out.read() == b""
            assert b"written to standard output" not in feedback


def run_prompted(command, replies, expected_status=0, *, stderr=None,
                 stdout=subprocess.DEVNULL, stdin=None, private=False):
    master, slave = pty.openpty()
    with os.fdopen(master, "r+b", buffering=0) as terminal, os.fdopen(slave, "rb") as tty:
        with subprocess.Popen(command, stdin=tty if stdin is None else stdin, stdout=stdout,
                              stderr=tty if stderr is None else stderr,
                              pass_fds=(tty.fileno(),), preexec_fn=lambda: claim_terminal(tty.fileno())) as child:
            tty.close()
            try:
                for prompt, answer in replies:
                    output = read_terminal(terminal, prompt)
                    response = answer(output) if callable(answer) else answer
                    terminal.write(response + b"\n")
                output = read_terminal(terminal)
                assert child.wait(timeout=15) == expected_status, "private terminal command failed" if private else output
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
    for i in range(26):
        (photos / f"Album {i}").mkdir()
    cipher = folder / "parcel.moose"
    draft = subprocess.check_output(cli + ["encrypt", report, photos, "--preview", "--out", cipher])
    assert b"2 files" in draft and b"Collection fixture (you)" in draft and not cipher.exists()
    feedback = run_prompted(cli + ["encrypt", report, photos, "--out", cipher], [(b"Vault passphrase: ", b"fixture pass")])
    assert b"Encrypted copy saved to " + os.fsencode(cipher) in feedback
    assert b"Collection fixture (you)" in feedback
    with tempfile.TemporaryFile() as output, cipher.open("rb") as source:
        run_prompted(cli + ["inspect", "-"], [(b"Vault passphrase: ", b"fixture pass")],
                     stdin=source, stdout=output)
        output.seek(0)
        listing = output.read()
        assert b"Verified sender  Collection fixture" in listing and b"2 files" in listing
        assert b"Photos/Summer/Empty/" in listing and b"Photos/Summer/photo.bin" in listing
        assert b"Hello!" not in listing
    restored = folder / "öppnad\tfolder"
    entries = [line for line in listing.splitlines() if line.startswith(b"  ")]
    def next_page(preview):
        assert b"historical device status uncertain" in preview and b":more" in preview
        assert entries[:25] == [line for line in preview.splitlines() if line.startswith(b"  ")]
        return b":more"

    def try_existing_path(preview):
        assert entries[25:] == [line for line in preview.splitlines() if line.startswith(b"  ")]
        assert not restored.exists()
        return os.fsencode(photos)

    def choose_path(message):
        assert b"already exists" in message
        return os.fsencode(restored)

    prompt = b"New decrypted folder path (Enter to cancel): "
    with subprocess.Popen(["cat", cipher], stdout=subprocess.PIPE) as source:
        feedback = run_prompted([binary, "--home", folder / "fresh", "decrypt", "-", "--recovery", "--review"],
                                [paper, (prompt, next_page), (prompt, try_existing_path), (prompt, choose_path),
                                 (b"Type yes to proceed: ", b"yes")], stdin=source.stdout)
        assert source.wait(timeout=15) == 0
    assert b"Decrypted folder saved to " in feedback and b"\\tfolder" in feedback
    assert (restored / "Letter.txt").read_bytes() == report.read_bytes()
    assert (restored / "Photos/Summer/photo.bin").read_bytes() == bytes(range(256))
    assert list((restored / "Photos/Summer/Empty").iterdir()) == []
    return cipher


def check_inspection_limits(binary, folder, fixture):
    profile = Path(folder) / "inspect-with-paper"
    archive = fixture / "packages/signed-v1.moose"
    words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].upper().encode()
    paper = (b"24 English recovery words: ", words)
    cli = [binary, "--home", profile]
    invalid = words.split()
    invalid[2] = b"misspelled"
    feedback = run_prompted(cli + ["inspect", archive, "--recovery"],
                            [(paper[0], b" ".join(invalid))], expected_status=1)
    assert b"spelling of recovery word 3" in feedback and b"misspelled" not in feedback
    with tempfile.TemporaryFile() as report:
        run_prompted(cli + ["inspect", archive, "--recovery"], [paper], expected_status=5, stdout=report)
        report.seek(0)
        text = report.read()
        assert b"Signed name  message.txt" in text and b"historical device status uncertain" in text
        assert (fixture / "packages/message.txt").read_bytes() not in text
    with tempfile.TemporaryFile() as plain, tempfile.TemporaryFile() as log:
        run_prompted(cli + ["decrypt", archive, "--recovery", "--out", "-"], [paper],
                     expected_status=5, stdout=plain, stderr=log)
        assert plain.tell() == 0
        log.seek(0)
        feedback = log.read()
        assert b"historical device status uncertain" in feedback
        assert b"Sender fingerprint" not in feedback and b"Your recovered identity" not in feedback
    with tempfile.TemporaryFile() as report:
        run_prompted(cli + ["inspect", archive, "--recovery", "--max-staging-bytes", "1"],
                     [paper], expected_status=1, stdout=report)
        run_prompted(cli + ["inspect", archive, "--recovery"],
                     [(paper[0], b"zoo " * 23 + b"vote")], expected_status=3, stdout=report)
        damaged = Path(folder) / "incomplete.moose"
        damaged.write_bytes(archive.read_bytes()[:-1])
        run_prompted(cli + ["inspect", damaged, "--recovery"], [paper], expected_status=1, stdout=report)
        assert report.tell() == 0
    run_prompted(cli + ["decrypt", archive, "--recovery", "--review"],
                 [paper, (b"New decrypted file path (Enter to cancel): ", b"")], expected_status=1)


def check_private_prompt_cancellation(binary, folder, fixture):
    # Keep the terminal session alive after Ctrl-C, just as a user's shell does.
    supervisor = """
import signal, subprocess, sys, termios
original = termios.tcgetattr(0)
assert original[3] & termios.ECHO
assert subprocess.call(sys.argv[1:]) == -signal.SIGINT
restored = termios.tcgetattr(0)
# Darwin sets PENDIN when pending input returns to canonical mode.
for state in (original, restored):
    state[3] &= ~getattr(termios, "PENDIN", 0)
assert restored == original
"""
    command = [binary, "--home", folder, "inspect", fixture / "packages/signed-v1.moose", "--recovery"]
    run_prompted([sys.executable, "-c", supervisor, *command], [(b"24 English recovery words: ", b"\x03")])


def check_existing_destinations(binary, folder):
    home = Path(folder) / "unused-reader"
    directory = Path(folder) / "existing"
    directory.mkdir()
    existing = directory / "keep"
    existing.write_bytes(b"original")
    link = Path(folder) / "dangling"
    link.symlink_to("missing")

    def reject(args, reason=b"destination already exists"):
        # A known conflict needs neither a terminal prompt nor a single byte of stdin.
        reader, writer = os.pipe()
        with os.fdopen(reader, "rb") as stream:
            with os.fdopen(writer, "wb") as producer:
                producer.write(b"only copy")
            result = subprocess.run([binary, "--home", home, *args], stdin=stream,
                                    capture_output=True, start_new_session=True, timeout=15)
            assert result.returncode == 1 and reason in result.stderr, result.stderr
            assert not result.stdout and stream.read() == b"only copy"

    decrypt = ["decrypt", "-", "--recovery"]
    for review in ([], ["--review"]):
        reject(decrypt + review + ["--out", existing])
        reject(decrypt + review + ["--out-dir", directory])
    reject(decrypt + ["--out", link])
    # A trailing slash makes lstat follow the link, but publication uses the entry itself.
    reject(decrypt + ["--out-dir", f"{link}/"])
    reject(decrypt + ["--out-dir", f"{link}/."])
    reject(decrypt + ["--out", folder / "missing" / "file"], b"existing folder")
    reject(["identity", "recover", "--name", "Owner", "--vault", "--file", "-", "--out", existing])
    assert not home.exists() and link.is_symlink()
    assert list(directory.iterdir()) == [existing] and existing.read_bytes() == b"original"


def check_piped_reprotection(binary, folder, fixture):
    cli = [binary, "--home", Path(folder) / "piped-reprotection"]
    archive = fixture / "packages/signed-v1.moose"
    source_words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].encode()
    vault = b"fixture pass"

    def enroll(name, words):
        run_prompted(cli + ["identity", "recover", "--name", name, "--vault"], [
            (b"24 English recovery words: ", words), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", vault), (b"Repeat the vault passphrase: ", vault),
        ])

    enroll("Target", b"zoo " * 23 + b"vote")
    target = subprocess.check_output(cli + ["identity", "list"], text=True).split()[0]
    with archive.open("rb") as stream:
        rejected = subprocess.run(cli + ["decrypt", "-", "--review"], stdin=stream, capture_output=True,
                                  start_new_session=True)
        assert rejected.returncode and b"controlling terminal" in rejected.stderr and stream.tell() == 0

    output = Path(folder) / "new-personal.moose"
    def update_profile(first_review):
        assert b"Your recovered identity" in first_review
        enroll("Restored owner", source_words)
        return b"yes"

    def approve_again(updated_review):
        assert b"Known identity  Restored owner" in updated_review and not output.exists()
        return b"yes"

    question = b"Type yes to proceed: "
    with subprocess.Popen(["cat", archive], stdout=subprocess.PIPE) as pipe:
        run_prompted(cli + ["decrypt", "-", "--review", "--recovery", "--protect-for", target], [
            (b"24 English recovery words: ", source_words),
            (b"New encrypted archive path (Enter to cancel): ", os.fsencode(output)),
            (b"Vault passphrase: ", vault), (question, update_profile), (question, approve_again),
        ], stdin=pipe.stdout)
        assert pipe.wait(timeout=15) == 0
    with tempfile.TemporaryFile() as restored, tempfile.TemporaryFile() as log:
        run_prompted(cli + ["--identity", target, "decrypt", output, "--out", "-"],
                     [(b"Vault passphrase: ", vault)], stdout=restored, stderr=log)
        restored.seek(0)
        assert restored.read() == (fixture / "packages/message.txt").read_bytes()
        log.seek(0)
        feedback = log.read()
        assert b"Target" not in feedback and target.encode() not in feedback.replace(b" ", b"")
        assert b"Decrypted file written to standard output" in feedback


def check_fixed_signed_recovery(binary, folder, fixture):
    words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].encode()
    expected = (fixture / "packages/message.txt").read_bytes()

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


def backup_confirmation(generated):
    # Capture only the throwaway backup generated in this test's private PTY.
    def confirm_word(output):
        generated.update(re.findall(rb"(?m)^ *(\d+)\. ([a-z]+)\r?$", output))
        position = re.search(rb"Enter backup word (\d+): ", output)
        return generated[position[1]]

    return confirm_word


def desktop_identity(binary, home):
    # The GPUI test captures this pipe in memory. Never print a backup to a terminal or file.
    if not stat.S_ISFIFO(os.fstat(sys.stdout.fileno()).st_mode):
        raise RuntimeError("expected a pipe to the Desktop test")
    words = {}
    confirm = backup_confirmation(words)
    run_prompted([binary, "--home", home, "identity", "create", "--name", "Sender", "--vault"], [
        (b"Type yes to show them: ", b"yes"),
        (b"Enter backup word ", confirm), (b"Enter backup word ", confirm),
        (b"Choose a vault passphrase: ", b"test vault"), (b"Repeat the vault passphrase: ", b"test vault"),
    ], stderr=subprocess.DEVNULL)
    sys.stdout.buffer.write(b" ".join(words[str(i).encode()] for i in range(1, 25)))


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

    confirm_word = backup_confirmation({})
    run_prompted(cli + ["--identity", old, "identity", "exposed", "--vault"], [
        (b"create fresh recovery words? Type yes: ", confirm_exposure), (b"Type yes to show them: ", b"yes"),
        (b"Enter backup word ", confirm_word), (b"Enter backup word ", confirm_word), *set_pass,
    ], stderr=subprocess.DEVNULL)
    identities = [row.split()[0] for row in subprocess.check_output(cli + ["identity", "list"], text=True).splitlines()]
    fresh, = [fp for fp in identities if fp != old]
    archive = fixture / "packages/signed-v1.moose"
    protected = home / "personal.moose"
    run_prompted(cli + ["--identity", old, "decrypt", archive, "--recovery", "--review",
                        "--protect-for", fresh, "--out", protected], [
        paper, (b"Vault passphrase: ", passphrase), (b"Type yes to proceed: ", b"yes"),
    ])
    reopened = home / "reopened.txt"
    run_prompted(cli + ["--identity", fresh, "decrypt", protected, "--out", reopened], [(b"Vault passphrase: ", passphrase)])
    assert reopened.read_bytes() == (fixture / "packages/message.txt").read_bytes()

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
    assert b"retired identity" in subprocess.check_output(observer + ["contact", "list", "Client"])
    assert not subprocess.check_output(observer + ["contact", "list", "Client", "--ready"])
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
        run_prompted(cmd, [(question, decline_retirement)], expected_status=1, stderr=subprocess.DEVNULL)

    # A restored contact book may contain two active identities with the same name.
    book_path, = (home / "observer").glob("*.contacts")
    book = json.loads(book_path.read_bytes())
    book["data"]["device-confirmations.v1"][old]["retired"] = False
    book_path.write_text(json.dumps(book))
    preview = observer + ["encrypt", fixture / "packages/message.txt", "--preview", "--to"]
    ambiguous = subprocess.run(preview + ["Client"], capture_output=True)
    assert ambiguous.returncode == 1 and not ambiguous.stdout and b"use the full fingerprint" in ambiguous.stderr
    grouped = " ".join(fresh[i:i + 4].upper() for i in range(0, len(fresh), 4))
    blocked = subprocess.run(preview + [grouped], capture_output=True)
    assert blocked.returncode == 1 and not blocked.stdout
    assert f'mooseoft contact verify -- "{fresh}"'.encode() in blocked.stderr, blocked.stderr
    run_prompted(observer + ["contact", "verify", "--", fresh],
                 [(b"device code from the owner over an independent channel: ", new_device)])
    assert fresh.encode() in subprocess.check_output(preview + [fresh])


def cli_device_code(cli):
    details = subprocess.check_output(cli + ["identity", "show"])
    return re.search(rb"(?m)^Device code  ([0-9a-f]{64})$", details)[1]


def check_device_guidance(binary, directory, fixture):
    archive = fixture / "packages/signed-v1.moose"
    words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].encode()
    other = b"zoo " * 23 + b"vote"
    unlock = (b"Vault passphrase: ", b"fixture pass")
    prompt = b"24 English recovery words: "
    for name, phrase in [("Replacement", words), ("Unrelated", other)]:
        cli = [binary, "--home", Path(directory) / name]
        run_prompted(cli + ["identity", "recover", "--name", name, "--vault"], [
            (prompt, phrase), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", unlock[1]), (b"Repeat the vault passphrase: ", unlock[1]),
        ])
        with tempfile.TemporaryFile() as output:
            failure = run_prompted(cli + ["decrypt", archive, "--out", "-"], [unlock],
                                   expected_status=3, stdout=output)
            assert output.tell() == 0
            assert b"this device" in failure.lower() and b"if you replaced" in failure.lower()
            assert b"--recovery --review" in failure and b"--archive" in failure
            assert b"this identity cannot" not in failure

    # A paper mismatch and a damaged archive must not suggest replacing credentials.
    with tempfile.TemporaryFile() as output:
        wrong = run_prompted(cli + ["decrypt", archive, "--recovery", "--out", "-"],
                             [(prompt, other)], expected_status=3, stdout=output)
        local = Path(directory) / "damaged-daily.moose"
        run_prompted(cli + ["encrypt", fixture / "packages/message.txt", "--out", local], [unlock])
        local.write_bytes(local.read_bytes()[:-1])
        damaged = run_prompted(cli + ["decrypt", local, "--out", "-"], [unlock],
                               expected_status=1, stdout=output)
        assert b"--recovery" not in wrong + damaged and output.tell() == 0


def check_restored_signing(binary, directory, fixture):
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    home = [binary, "--home", Path(directory) / "restored-signing"]
    root = vector["fingerprint"]
    paper = (b"24 English recovery words: ", vector["mnemonic"].encode())

    def enroll(name, words):
        run_prompted(home + ["identity", "recover", "--name", name, "--vault"], [
            words, (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", b"fixture pass"), (b"Repeat the vault passphrase: ", b"fixture pass"),
        ])

    enroll("Owner", paper)
    cli = home + ["--identity", root]
    current = cli_device_code(cli)
    # Checking a historical signature records the conflict even when export is declined.
    output = Path(directory) / "declined-file"
    run_prompted(cli + ["decrypt", fixture / "packages/signed-v1.moose", "--recovery",
                        "--review", "--out", output], [paper, (b"Type yes to proceed: ", b"no")], 1)
    assert not output.exists()
    signed = Path(directory) / "resumed.moose"
    encrypt = cli + ["encrypt", fixture / "packages/message.txt", "--out", signed]
    unlock = [(b"Vault passphrase: ", b"fixture pass")]
    verify = cli + ["contact", "verify", root]
    prompt = b"device code from the owner over an independent channel: "
    run_prompted(verify, [(prompt, b"")], 1)
    paused = run_prompted(encrypt, unlock, 1)
    assert b"device conflict" in paused and b"identity show" in paused and b"contact verify" in paused
    assert not signed.exists()

    # A different profile reads the input. All three commands must select the signer.
    enroll("Reader", (b"24 English recovery words: ", b"zoo " * 23 + b"vote"))
    identities = subprocess.check_output(home + ["identity", "list"], text=True).splitlines()
    reader, = [row.split()[0] for row in identities if row.split()[0] != root]
    source = home + ["--identity", reader]
    original = Path(directory) / "reader.moose"
    run_prompted(source + ["encrypt", fixture / "packages/message.txt", "--out", original], unlock)
    copy = Path(directory) / "personal-copy.moose"
    protect = source + ["decrypt", original, "--protect-for", root, "--out", copy]
    blocked = run_prompted(protect, unlock * 2, 1)
    assert not copy.exists()
    for command in ["identity show", f"contact list {root}", f"contact verify {root}"]:
        assert f"--identity {root} {command}".encode() in blocked
    assert b"list may be incomplete" in blocked and b"cannot explain the conflict" in blocked
    assert current not in blocked and f"--identity {reader}".encode() not in blocked
    run_prompted(verify, [(prompt, current)])
    run_prompted(protect, unlock * 2)
    assert copy.is_file()
    run_prompted(encrypt, unlock)
    assert signed.is_file()
    signed.unlink()
    run_prompted(cli + ["contact", "retire", root], [(b"retire this lost device? Type yes: ", b"yes")])
    run_prompted(verify, [(prompt, current)], 1)
    retired = run_prompted(encrypt, unlock, 1)
    assert b"permanently retired" in retired and b"contact verify" not in retired
    assert not signed.exists()


def check_policy_preview(binary, directory, issuer, policy, authority):
    standalone = [binary, "--home", Path(directory) / "unused", "policy", "inspect"]
    signed = policy.read_bytes()
    result = subprocess.run(standalone + ["-", "--authority", authority], input=signed,
                            check=True, capture_output=True)
    assert b"Verified policy" in result.stdout and b"Company recovery  Custodian" in result.stdout
    assert authority.encode() in result.stdout and b"Revision  1" in result.stdout
    for data, fingerprint in [(signed, "0" * 64), (signed[:-1], authority)]:
        rejected = subprocess.run(standalone + ["-", "--authority", fingerprint], input=data, capture_output=True)
        assert rejected.returncode and not rejected.stdout
    assert not (Path(directory) / "unused").exists()
    show = issuer + ["policy", "show"]
    before = subprocess.check_output(show)
    install = issuer + ["policy", "install", policy, "--authority", authority, "--review"]
    question = b"Install this recovery policy? Type yes to proceed: "
    run_prompted(install, [(question, b"no")], expected_status=1, stderr=subprocess.DEVNULL)
    assert subprocess.check_output(show) == before

    def approve(preview):
        assert b"Install for Issuer" in preview and b"Custodian" in preview
        assert authority.encode() in preview and b"Revision  1" in preview
        policy.write_bytes(b"replaced after preview")
        return b"yes"

    run_prompted(install, [(question, approve)], stderr=subprocess.DEVNULL)
    assert b"Company recovery  Custodian" in subprocess.check_output(show)
    policy.write_bytes(signed)
    assert subprocess.check_output(issuer + ["policy", "preview", policy]) == result.stdout


def check_archive_retry(binary, directory, fixture):
    folder = Path(directory) / "archive-retry"
    cli = [binary, "--home", folder]
    archive = fixture / "packages/signed-v1.moose"
    missing = folder / "missing.moose"
    copy = folder / "replacement.moose"
    words = json.loads((fixture / "identity/recovery-v1.json").read_text())["mnemonic"].encode()
    paper = (b"24 English recovery words: ", words)
    password = b"fixture pass"
    recover = ["identity", "recover", "--name", "Replacement", "--vault", "--review"]
    enroll = cli + recover + ["--file", missing, "--out", copy]
    folder.mkdir()
    confirm = b"Type yes to enroll a replacement: "
    declined = run_prompted(enroll, [paper, (confirm, b"no")], expected_status=1)
    assert b"identity restored" not in declined.lower() and not list(folder.glob("*.profile"))
    credentials = [
        paper, (confirm, b"yes"), (b"Choose a vault passphrase: ", password),
        (b"Repeat the vault passphrase: ", password),
    ]
    failure = run_prompted(enroll, credentials, expected_status=1)
    assert not copy.exists() and b"open " + os.fsencode(missing) in failure
    assert words not in failure and password not in failure
    assert b"identity restored" in failure.lower() and b"decrypt" in failure
    assert b"--recovery --archive --review" in failure and b"--home" in failure
    device = cli_device_code(cli)
    unlock = (b"Vault passphrase: ", password)
    approve = (b"Type yes to proceed: ", b"yes")
    run_prompted(cli + ["decrypt", archive, "--recovery", "--archive", "--review", "--out", copy],
                 [paper, unlock, approve])
    assert cli_device_code(cli) == device
    plain = folder / "plain.txt"
    run_prompted(cli + ["decrypt", copy, "--review", "--out", plain], [unlock, approve])
    assert plain.read_bytes() == (fixture / "packages/message.txt").read_bytes()

    # A readable input reaches review in the same command that enrolls the device.
    for answer, status in [(b"no", 1), (b"yes", 0)]:
        home = Path(directory) / f"combined-{status}"
        saved = Path(directory) / f"combined-{status}.moose"
        result = run_prompted([binary, "--home", home] + recover + ["--file", archive, "--out", saved],
                              credentials + [(approve[0], answer)], expected_status=status)
        assert saved.exists() == (status == 0)
        assert (b"--recovery --archive --review" in result) == (status != 0)


def check_recovery_confirmation(binary, directory, fixture):
    vector = json.loads((fixture / "identity/recovery-v1.json").read_text())
    fingerprint = vector["fingerprint"]
    paper = (b"24 English recovery words: ", vector["mnemonic"].encode())
    home = Path(directory) / "occupied"
    home.mkdir()
    cli = [binary, "--home", home]
    profile = home / f"{fingerprint}.profile"
    original = json.dumps({"format": "mooseoft.profile", "version": 1,
                           "data": {"evidence": "00", "credentials": {"Vault": []}}}).encode()
    profile.write_bytes(original)
    output = run_prompted(cli + ["identity", "recover", "--name", "Replacement", "--vault"],
                          [paper], expected_status=1)
    assert b"new profile folder" in output
    check_export(binary, home, fixture, b"yes")
    assert profile.read_bytes() == original

    damaged = json.loads(original)
    damaged["data"]["credentials"] = {"Aes256VaultV1": "disposable-marker"}
    profile.write_text(json.dumps(damaged))
    with tempfile.TemporaryFile() as plain:
        result = run_prompted(cli + ["decrypt", fixture / "packages/signed-v1.moose",
                                     "--recovery", "--review", "--out", "-"],
                              [paper], expected_status=1, stdout=plain)
        assert b"invalid device credential record" in result and b"disposable-marker" not in result
        assert os.fstat(plain.fileno()).st_size == 0

    def check_paper(prompt):
        assert fingerprint.encode() in prompt.replace(b" ", b""), prompt
        return b"no"

    empty = Path(directory) / "fresh-enrollment"
    run_prompted([binary, "--home", empty, "identity", "recover", "--name", "Fresh", "--vault"],
                 [paper, (b"Type yes to enroll a replacement: ", check_paper)],
                 expected_status=1, stderr=subprocess.DEVNULL)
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
    assert b"Custodian" in subprocess.check_output(issuer + ["contact", "list", "STOD"])
    assert not subprocess.check_output(issuer + ["contact", "list", "cust", "--ready"])
    shared = Path(directory) / "shared.moose"
    share = issuer + ["encrypt", fixture / "packages/message.txt", "--to", "Custodian", "--out", shared]
    unlock = [(b"Vault passphrase: ", passphrase)]
    blocked = run_prompted(share, unlock, expected_status=1)
    assert b'mooseoft contact verify -- "Custodian"' in blocked
    assert b"Encrypted copy saved" not in blocked and not shared.exists()
    draft = subprocess.run(share + ["--preview"], capture_output=True)
    assert draft.returncode == 1 and not draft.stdout and b"contact verify" in draft.stderr
    subprocess.run(issuer + ["contact", "verify", "Custodian", "--device-code", cli_device_code(custodian)],
                   check=True, capture_output=True)
    ready = subprocess.check_output(issuer + ["contact", "list", "--ready"])
    fingerprint = ready.split()[1].decode()
    assert ready == subprocess.check_output(issuer + ["contact", "list", fingerprint[:4] + " " + fingerprint[4:8]])
    streamed = Path(directory) / "streamed.moose"
    original = fixture / "packages/message.txt"
    with streamed.open("xb") as out:
        feedback = run_prompted(issuer + ["encrypt", original, "--to", "Custodian", "--out", "-"],
                                unlock, stdout=out)
    assert b"Encrypted copy written to standard output" in feedback
    assert b"Issuer (you)" in feedback and b"  Custodian  " + fingerprint.encode() in feedback.splitlines()
    reopened = Path(directory) / "reopened.txt"
    run_prompted(issuer + ["decrypt", streamed, "--out", reopened], unlock)
    assert reopened.read_bytes() == original.read_bytes()
    policy = Path(directory) / "company.policy"
    run_prompted(issuer + ["policy", "issue", "--recipient", "Custodian", "--revision", "1", "--out", policy],
                 [(b"24 English recovery words: ", vector["mnemonic"].encode())])
    check_policy_preview(binary, directory, issuer, policy, vector["fingerprint"])
    for cli, guidance in [(issuer, b"new company policy authority"), (custodian, b"new recovery recipient")]:
        subprocess.run(cli + ["policy", "install", policy, "--authority", vector["fingerprint"]],
                       check=True, capture_output=True)
        if cli == issuer:
            draft = subprocess.check_output(share + ["--preview", "--no-sender-copy", "--to", fingerprint])
            assert draft.count(b"Custodian (company recovery)") == 1 and b"Issuer (you)" not in draft
            assert not shared.exists()
            feedback = run_prompted(share + ["--no-sender-copy", "--to", fingerprint], unlock)
            assert b"Encrypted copy saved to " + os.fsencode(shared) in feedback
            assert feedback.split(b"Can open\r\n")[1].splitlines() == draft.split(b"Can open\n")[1].splitlines()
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
    parser.add_argument("--desktop-identity", metavar="HOME")
    parser.add_argument("--company-exchange", nargs=5, metavar=("HOME", "EMPLOYEE", "DESKTOP_ARCHIVE", "PROJECT", "CLI_ARCHIVE"))
    parser.add_argument("--authority-copy", nargs=4, metavar=("HOME", "TARGET", "ISSUER", "OUTPUT"))
    args = parser.parse_args()
    binary = args.mooseoft
    if args.desktop_identity:
        desktop_identity(binary, args.desktop_identity)
        raise SystemExit(0)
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
        check_inspection_limits(binary, home, fixture)
        check_private_prompt_cancellation(binary, home, fixture)
        check_existing_destinations(binary, Path(home))
        check_piped_reprotection(binary, home, fixture)
        check_archive_retry(binary, home, fixture)
        check_recovery_confirmation(binary, home, fixture)
        check_company_retirement_exit_status(binary, home, fixture)
        check_collection(binary, home, fixture)
        check_exposed_words(binary, home, fixture)
        check_device_guidance(binary, home, fixture)
        check_restored_signing(binary, home, fixture)
