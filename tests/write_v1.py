"""Write disposable signed v1 archives entirely in Python and read them with the CLI."""
import argparse
from hashlib import pbkdf2_hmac, sha256
import hmac
import json
import os
from pathlib import Path
from secrets import token_bytes, token_hex
import tarfile
import tempfile

import cbor2
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ec, mlkem
from cryptography.hazmat.primitives.asymmetric.mldsa import MLDSA87PrivateKey
from tink import streaming_aead

from review_terminal import run_prompted
from signature_interop import fingerprint, record, signed_keys, slot_cipher, stream_primitive


def digest(data):
    return sha256(data).hexdigest()


def sign(key, fields):
    protected = bytes.fromhex("a1013831")
    payload = cbor2.dumps(fields, canonical=True)
    message = cbor2.dumps(["Signature1", protected, b"", payload], canonical=True)
    return cbor2.dumps([protected, {}, payload, key.sign(message)], canonical=True)


def point(key):
    return key.public_key().public_bytes(serialization.Encoding.X962,
                                         serialization.PublicFormat.UncompressedPoint)


class Recipient:
    def __init__(self, evidence):
        self.evidence = evidence
        _, identity, self.daily, self.paper = record(evidence)[0]
        self.role = [fingerprint(identity[1]), digest(evidence), digest(self.daily), digest(self.paper), False]


class Device(Recipient):
    def __init__(self, words, *, membership_signer=None):
        master = pbkdf2_hmac("sha512", words, b"mnemonic", 2048)
        prk = hmac.digest(b"Mooseoft Encrypter identity v1", master, "sha256")
        root = MLDSA87PrivateKey.from_seed_bytes(hmac.digest(prk, b"root-signing-ml-dsa-87\x01", "sha256"))
        pq, _, classic = signed_keys(prk)
        paper = pq.public_key().public_bytes_raw() + classic
        daily = (mlkem.MLKEM1024PrivateKey.generate().public_key().public_bytes_raw()
                 + point(ec.generate_private_key(ec.SECP384R1())))
        self.signer = MLDSA87PrivateKey.generate()
        keys = [key.public_key().public_bytes_raw() for key in
                (self.signer, MLDSA87PrivateKey.generate(), MLDSA87PrivateKey.generate())]
        public = root.public_key().public_bytes_raw()
        evidence = sign(membership_signer or root, [
            "mooseoft.membership.mlkem1024.v2", ["Writer", public, token_hex(16), *keys],
            daily, paper,
        ])
        super().__init__(evidence)


def wrap(recipient, secret, *, info=b"Mooseoft signed envelope v1 file key"):
    pq, ciphertext = mlkem.MLKEM1024PublicKey.from_public_bytes(recipient[:1568]).encapsulate()
    ephemeral = ec.generate_private_key(ec.SECP384R1())
    peer = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP384R1(), recipient[1568:])
    cipher, nonce = slot_cipher(pq, ephemeral.exchange(ec.ECDH(), peer), point(ephemeral), recipient[1568:], info=info)
    return ciphertext + point(ephemeral) + cipher.encrypt(nonce, secret, b"")


def block(data):
    return len(data).to_bytes(4, "big") + data


def package(sender, recipients, content, *, manifest_signer=None, collection=False, retain_sender=False):
    kind = "mooseoft.collection.tar.mlkem1024.v1" if collection else "mooseoft.file.mlkem1024.v1"
    roles = [device.role[:4] + [retain_sender and device is sender] for device in recipients]
    manifest = sign(manifest_signer or sender.signer, [
        kind, token_hex(16), sender.role[0],
        digest(sender.signer.public_key().public_bytes_raw()), digest(sender.evidence),
        sorted(roles), "sample.bin", len(content), digest(content),
    ])
    frames = b"".join(block(content[i:i + 65536]) for i in range(0, len(content), 65536))
    return b"MOOSEPK\x01" + frames + block(b"") + block(manifest) + block(sender.evidence)


def write_archive(path, recipients, inner):
    secret = token_bytes(32)
    slots = [wrap(key, secret) for device in recipients for key in (device.daily, device.paper)]
    header = b"MOOSECT\x01\x01" + bytes([len(slots)]) + b"".join(slots)
    with path.open("wb") as target:
        target.write(header)
        with stream_primitive(secret).new_encrypting_stream(target, sha256(header).digest()) as stream:
            stream.write(inner)


def vault_reader(binary, directory, paper):
    # Use only the exported contact card to address a disposable CLI device.
    device = [binary, "--home", directory / "device"]
    vault = b"fixture vault"
    unlock = (b"Vault passphrase: ", vault)
    run_prompted(device + ["identity", "recover", "--name", "Reader", "--vault"], [
        paper, (b"Type yes to enroll a replacement: ", b"yes"),
        (b"Choose a vault passphrase: ", vault), (b"Repeat the vault passphrase: ", vault),
    ])
    card = directory / "reader.contact"
    run_prompted(device + ["contact", "export", "--out", card], [unlock])
    introduction, _, _ = record(card.read_bytes())
    return device, unlock, Recipient(introduction[3])


def check_collection_reader(archive, directory, sender, recipient, device, unlock, recovery, paper, sender_paper):
    # Build exactly two end blocks instead of tarfile's default record padding.
    def entry(name, data=None):
        header = tarfile.TarInfo(name)
        header.type = tarfile.DIRTYPE if data is None else tarfile.REGTYPE
        header.mode = 0o700 if data is None else 0o600
        body = data or b""
        header.size = len(body)
        # v1 directory names omit the trailing slash added by TarInfo.get_info.
        fields = dict(header.get_info(), name=name)
        return header.create_gnu_header(fields, "utf-8", "strict") + body + bytes(-len(body) % 512)

    data = bytes(range(256)) * 257
    tar = entry("nested") + entry("nested/sample", data) + entry("empty", b"") + bytes(1024)
    members = [recipient, sender]

    def emit(body):
        inner = package(sender, members, body, collection=True, retain_sender=True)
        write_archive(archive, members, inner)

    emit(tar)
    for name, cli, credential in (("paper", recovery, paper), ("retained", recovery, sender_paper),
                                  ("daily", device + ["decrypt", archive], unlock)):
        dest = directory / name

        def approve(report):
            assert not dest.exists()
            assert sender.role[0].encode() in report.replace(b" ", b"")
            return b"yes"

        with tempfile.TemporaryFile() as output:
            run_prompted(cli + ["--review", "--out-dir", dest],
                         [credential, (b"Type yes to proceed: ", approve)], stdout=output)
            assert os.fstat(output.fileno()).st_size == 0
        assert {item.relative_to(dest).as_posix() for item in dest.rglob("*")} == {
            "nested", "nested/sample", "empty",
        }
        assert (dest / "nested/sample").read_bytes() == data
        assert (dest / "empty").read_bytes() == b""

    dest = directory / "rejected"

    def reject_collection():
        for flag, target in (("--out-dir", dest), ("--out", "-")):
            with tempfile.TemporaryFile() as output:
                run_prompted(recovery + ["--review", flag, target], [paper], 1, stdout=output)
                assert os.fstat(output.fileno()).st_size == 0
            assert not dest.exists()

    archive.write_bytes(archive.read_bytes()[:-1])
    reject_collection()
    # Valid signatures and outer stream, invalid tar termination or duplicate name.
    for body in (tar[:-512], tar + bytes(512), tar[:-1024] + entry("empty", b"x") + bytes(1024)):
        emit(body)
        reject_collection()


def check(binary, directory, vector):
    words = vector["mnemonic"].encode()
    other_words = b"zoo " * 23 + b"vote"
    reader, sender = Device(words), Device(other_words)
    assert reader.role[0] == vector["fingerprint"]
    assert digest(reader.paper) == vector["signed_recovery_recipient_sha256"]
    archive = directory / "python.moose"
    out = directory / "recovered"
    recovery = [binary, "--home", directory / "empty", "decrypt", archive, "--recovery"]
    paper = (b"24 English recovery words: ", words)
    other_paper = (b"24 English recovery words: ", other_words)

    def read(credential, expected, *, cli=recovery, dest=out, status=0, review=b"yes"):
        with tempfile.TemporaryFile() as stdout:
            def answer(report):
                assert not out.exists() and os.fstat(stdout.fileno()).st_size == 0
                assert sender.role[0].encode() in report.replace(b" ", b"")
                assert sender.role[1].encode() in report
                return review

            prompts = [credential]
            if review is not None:
                prompts.append((b"Type yes to proceed: ", answer))
            run_prompted(cli + ["--review", "--out", dest], prompts, status, stdout=stdout)
            stdout.seek(0)
            assert stdout.read() == (expected if dest == "-" and status == 0 else b"")
        if status or dest == "-":
            assert not out.exists()
        else:
            assert out.read_bytes() == expected
            out.unlink()

    def reject(*, status=1, review=None):
        for dest in (out, "-"):
            read(paper, None, dest=dest, status=status, review=review)

    write_archive(archive, [reader], package(sender, [reader], b""))
    read(paper, b"")

    # Fill the final Tink segment exactly. Keep the content length in CBOR's u16 range.
    recipients = [reader, sender]
    sample = package(sender, recipients, bytes(1024))
    boundary = 1024 + (4040 - len(sample)) % 4080
    for length in (boundary - 1, boundary, boundary + 1, 65537):
        content = (bytes(range(256)) * 257)[:length]
        inner = package(sender, recipients, content)
        if length == boundary:
            assert (len(inner) - 4040) % 4080 == 0
        write_archive(archive, recipients, inner)
        read(paper, content)
        read(other_paper, content)

    read(paper, content, dest="-")
    reject(review=b"no")
    archive.write_bytes(archive.read_bytes()[:-1])
    reject()

    # Sign with the wrong key one record at a time. Keep every digest and the outer stream valid.
    bad_sender = Device(other_words, membership_signer=reader.signer)
    write_archive(archive, [reader], package(bad_sender, [reader], content))
    reject()
    write_archive(archive, recipients, package(sender, recipients, content, manifest_signer=reader.signer))
    reject()
    # The reader can unwrap the file key but has no signed role.
    write_archive(archive, recipients, package(sender, [sender], content))
    reject(status=4)

    # Read the same independently wrapped archive with each credential.
    device, unlock, recipient = vault_reader(binary, directory, paper)
    assert recipient.paper == reader.paper and recipient.daily != reader.daily
    write_archive(archive, [recipient], package(sender, [recipient], content))
    read(paper, content)
    read(unlock, content, cli=device + ["decrypt", archive])
    check_collection_reader(archive, directory, sender, recipient, device, unlock, recovery, paper, other_paper)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft", type=Path)
    binary = parser.parse_args().mooseoft.resolve()
    streaming_aead.register()
    fixture = Path(__file__).resolve().parents[1] / "testdata/identity/recovery-v1.json"
    with tempfile.TemporaryDirectory() as temp:
        check(binary, Path(temp), json.loads(fixture.read_text()))
