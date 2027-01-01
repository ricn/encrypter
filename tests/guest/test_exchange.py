"""Private, offline helper for the integrated_guest_exchange GPUI test."""
from base64 import b32encode
from hashlib import sha256
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

from tink import streaming_aead

import read_vectors as reader
import write_vectors as writer
from check_rust import check_attachment
from test_share import VAULT, COMPANY_PAPER, create, enroll
from test_vectors import CORPUS, INDEX_SHA256, check_legacy
from review_terminal import run_prompted
from signature_interop import record
from write_v1 import wrap

# Expected signed roles, independent of the UI actions and emitted metadata.
SAMPLES = {
    0: {}, 1: {"sender": 1}, 4027: {"sender": 1}, 65535: {},
    4028: {"sender": 1, "company": 2}, 4029: {"company": 2},
    65536: {"sender": 1, "company": 2}, 65537: {"company": 2},
    reader.MAX_FILE: {"sender": 1, "company": 2},
}
SENDER_PAPER = (COMPANY_PAPER[0], b"abandon " * 23 + b"art")
APPROVE = b"Type yes to proceed: "


def credential(raw):
    symbols = b32encode(raw + sha256(b"Mooseoft guest v1 text" + raw).digest()[:3])
    return b"MG1-" + b"-".join(symbols[i:i+4] for i in range(0, 56, 4))


def evidence(home):
    profile, = home.glob("*.profile")
    return bytes.fromhex(json.loads(profile.read_bytes())["data"]["evidence"])


def people(home, vault, fixtures):
    result = {}
    for who, folder in (("sender", home), ("company", vault)):
        card, _ = reader.parse_member(evidence(folder))
        public, (_, paper) = fixtures[who]
        assert (card[0], card[3]) == (public[0], public[3])
        result[who] = card, (None, paper)
    return result


def exchange(binary, root, fixtures):
    vault = root / "custodian"
    pairs = []
    for length, roles in SAMPLES.items():
        folder = root / str(length)
        source = folder / "sample.bin"
        company = "company" in roles
        home = root / ("employee" if company else "sender")
        members = people(home, vault, fixtures)
        personal = "sender" in roles
        out = folder / "cli.mguest"
        desktop_key = reader.take(sys.stdin.buffer, 73, "receipt")
        desktop_ref = reader.take(sys.stdin.buffer, 4, "reference")
        cli_key, cli_ref = create([binary, "--home", home], source, out, with_reference=True,
                                  extra=[] if personal else ["--no-sender-copy"])
        for path, key, label in [(out, cli_key, cli_ref), (folder / "desktop.mguest", desktop_key, desktop_ref)]:
            wire = path.read_bytes()
            check_attachment(wire, key, label, length, roles, members)
            wrong = label[:3] + (b"A" if label[-1:] != b"A" else b"B")
            reader.expect_refusal("reference", check_attachment, wire, key, wrong, length, roles, members)
            pairs.append((path, key, length))
    if sys.platform == "darwin" and (engine := os.getenv("MOOSEOFT_GUEST_BROWSER")):
        from test_camera import scan_desktop
        png = sys.stdin.buffer.read(65536)
        assert png.startswith(b"\x89PNG\r\n\x1a\n")
        scan_desktop(engine, folder, png)
    assert not sys.stdin.buffer.read(1)
    assert len({key for _, key, _ in pairs}) == len(pairs)
    folder = root / str(reader.MAX_FILE + 1)
    for option in (["--preview"], ["--out", folder / "cli.mguest"]):
        result = subprocess.run([binary, "--home", root / "sender", "encrypt", folder / "sample.bin",
                                 "--guest", *option], capture_output=True, timeout=10,
                                start_new_session=True, stdin=subprocess.DEVNULL)
        assert result.returncode == 1 and b"32 MiB" in result.stderr and not result.stdout
        assert not list(folder.glob("*.mguest"))
    return pairs


class ClientInputs(writer.Inputs):
    """Use a real test profile's public recipients and the reviewed writer's framing."""

    def wrap(self, recipient, info, secret):
        return wrap(recipient, secret, info=info)

    def sign(self, key, fields):
        if self.case == "bad-name":
            fields[7] = "../sample.bin"
        if self.case == "wrong-root":
            fields[6][1][1] = "0" * 64
        result = super().sign(key, fields)
        if self.case == "bad-signature":
            return result[:-1] + bytes([result[-1] ^ 1])
        return result


class PublicRecipient:
    def __init__(self, card):
        self.evidence = card
        identity, _ = reader.parse_member(card)
        self.root, _, *self.digests = identity
        self.keys = record(card)[0][2:]


def independent(root):
    # Every malformed inner package has a fresh, correctly authenticated outer
    # stream. Native refusals reach the signed records with the real daily key.
    inputs = ClientInputs(replay=False)
    inputs.case = None
    sender = writer.Device(inputs, "sender", SENDER_PAPER[1])
    devices = {"sender": sender, "company": PublicRecipient(evidence(root / "custodian"))}
    keys = {}
    original = sender.evidence
    for case in ("independent", "bad-name", "bad-signature", "bad-membership", "missing-guest",
                 "wrong-paper", "wrong-root", "oversize-content"):
        inputs.case = case
        sender.evidence = original
        if case == "bad-membership":
            sender.evidence = original[:-1] + bytes([original[-1] ^ 1])
        length = reader.MAX_FILE + 1 if case == "oversize-content" else 65537
        writer.write_case(root, inputs, devices, case, length, {"company": 2})
        keys[case] = credential(reader.seed(inputs.salt, "guest/" + case))
    data = (root / "independent.mguest").read_bytes()
    for case, value in {
        "truncated": data[:-1], "appended": data + b"x",
        "altered": data[:-1] + bytes([data[-1] ^ 1]),
        "unsupported": data[:8] + b"\x02" + data[9:],
        "version": data[:7] + b"\x02" + data[8:],
        "oversize-wire": data.ljust(reader.MAX_WIRE + 1, b"\0"),
    }.items():
        (root / (case + ".mguest")).write_bytes(value)
        keys[case] = keys["independent"]
    return keys


def decrypt(binary, home, path, *, paper=None, review=None, content=None, status=0, archive=False):
    target = home.parent / "export"
    assert not target.exists()
    replies = [paper or VAULT]
    args = [binary, "--home", home, "decrypt", path, "--review"]
    if paper:
        args.append("--recovery")
    if archive:
        args.append("--archive")
        replies.append(VAULT)
    if review:
        replies.append((APPROVE, review))
    for destination in ([target, "-"] if status and not archive else [target]):
        with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
            try:
                feedback = run_prompted([*args, "--out", destination], replies, status,
                                        stdout=output, stderr=errors, private=True)
            except (AssertionError, TimeoutError, EOFError):
                raise AssertionError(f"{path.name} {home.name} expected status {status}") from None
            assert not output.tell() and b"MG1-" not in feedback
            errors.seek(0)
            diagnostics = errors.read()
            assert b"MG1-" not in diagnostics
            if archive:
                assert b"cannot rewrap a guest attachment" in diagnostics
        if status:
            assert not target.exists()
        else:
            assert target.read_bytes() == content
            target.unlink()


def native_checks(binary, root, keys):
    vault = root / "custodian"
    contacts, = vault.glob("*.contacts")
    before = contacts.read_bytes()
    for case in keys:
        if case == "independent":
            continue
        status = 4 if case in ("missing-guest", "wrong-paper", "wrong-root") else 1
        decrypt(binary, vault, root / (case + ".mguest"), status=status)
        assert contacts.read_bytes() == before, "refusal changed contact evidence"
    for client in ("cli.mguest", "desktop.mguest"):
        for length in (0, 1, 4029, reader.MAX_FILE):
            path = root / str(length) / client
            source = (path.parent / "sample.bin").read_bytes()
            home = root / ("employee" if "company" in SAMPLES[length] else "sender")
            if "sender" in SAMPLES[length]:
                decrypt(binary, home, path, content=source)
            else:
                decrypt(binary, home, path, status=3)
            if "company" in SAMPLES[length]:
                decrypt(binary, vault, path, content=source)
                decrypt(binary, root / "fresh", path, paper=COMPANY_PAPER, review=b"yes", content=source)
    assert contacts.read_bytes() == before
    # Paper access needs no saved profile. Refusing review must not create
    # either kind of output. Replacing the input cannot change a checked export.
    fresh = root / "fresh"
    path = root / "switched.moose"
    path.write_bytes((CORPUS / "required-company.mguest").read_bytes())
    decrypt(binary, fresh, path, paper=COMPANY_PAPER, review=b"no", status=1)

    def switch(report):
        assert b"Guest attachment" in report
        path.write_bytes((CORPUS / "retained-sender.mguest").read_bytes())
        return b"yes"

    content = (root / "65537/sample.bin").read_bytes()
    decrypt(binary, fresh, path, paper=COMPANY_PAPER, review=switch, content=content)
    decrypt(binary, fresh, root / "independent.mguest", paper=COMPANY_PAPER, review=b"yes", content=content)
    path = root / "signed.mguest"
    path.write_bytes((CORPUS.parent / "signed-v1.moose").read_bytes())

    def signed(report):
        assert b"Guest attachment" not in report and b"ML-KEM-1024" in report
        return b"yes"

    decrypt(binary, fresh, path, paper=SENDER_PAPER, review=signed,
            content=(CORPUS.parent / "message.txt").read_bytes())
    assert not list(fresh.glob("*.contacts"))
    for length, client, paper in [(1, "desktop", SENDER_PAPER), (65537, "cli", COMPANY_PAPER)]:
        replacement = enroll(binary, root / f"replacement-{length}", words=paper[1])[-1]
        path = root / str(length) / (client + ".mguest")
        decrypt(binary, replacement, path, status=3)
        decrypt(binary, replacement, path, paper=paper, review=b"yes",
                content=(path.parent / "sample.bin").read_bytes())
        decrypt(binary, replacement, path, paper=paper, archive=True, status=1)


def browser_cases(root, pairs, keys, index):
    failed = "couldn’t verify"
    cases = list(pairs)
    salt = bytes.fromhex(index["salt"])
    for case in index["cases"]:
        path = CORPUS / (case["id"] + ".mguest")
        assert sha256(path.read_bytes()).hexdigest() == case["sha256"]
        key = credential(reader.seed(salt, "guest/" + case["id"]))
        expected = case["content_length"] if case["expect"]["guest"] == "review" else failed
        cases.append((path, key, expected))

    # The first two public labels deliberately collide. Neither label grants access.
    first, second = index["cases"][:2]
    assert first["fields"]["reference"] == second["fields"]["reference"]
    cases.append((CORPUS / "guest-only.mguest",
                  credential(reader.seed(salt, "guest/retained-sender")), "Check the guest key"))
    cases.append((pairs[0][0], pairs[1][1], "Check the guest key"))
    cases.append((root / "signed.mguest", None, "regular archive"))
    for name, key in keys.items():
        path = root / (name + ".mguest")
        if name in ("oversize-wire", "version", "unsupported"):
            cases.append((path, None, "33 MiB" if name == "oversize-wire" else "supported Mooseoft"))
        else:
            # A different native digest invalidates that role only.
            expected = 65537 if name in ("independent", "wrong-paper", "wrong-root") else failed
            cases.append((path, key, expected))
    return cases


def main(binary, root):
    streaming_aead.register()
    raw = (CORPUS / "vectors.json").read_bytes()
    assert sha256(raw).hexdigest() == INDEX_SHA256
    index = json.loads(raw)
    fixtures = reader.credentials(CORPUS, index, bytes.fromhex(index["salt"]))
    pairs = exchange(binary, root, fixtures)
    print("Both clients passed independent byte, label and signed audience checks", flush=True)
    keys = independent(root)
    native_checks(binary, root, keys)
    print("Native recovery and refusal checks passed", flush=True)
    if legacy := os.getenv("MOOSEOFT_LEGACY_CLI"):
        check_legacy(Path(legacy), root)
        print("Older CLI refused the renamed guest fixture without output", flush=True)
    if engine := os.getenv("MOOSEOFT_GUEST_BROWSER"):
        from test_reader import exchange_in_browser
        exchange_in_browser(engine, browser_cases(root, pairs, keys, index))


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable assertions for interoperability tests")
    def timeout(*_):
        raise TimeoutError("guest exchange exceeded five minutes")

    signal.signal(signal.SIGALRM, timeout)
    signal.alarm(300)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
