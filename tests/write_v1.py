"""Write disposable signed v1 archives entirely in Python and read them with the CLI."""
import argparse
from hashlib import pbkdf2_hmac, sha256
import hmac
import json
from pathlib import Path
from secrets import token_bytes, token_hex
import tempfile

import cbor2
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ec, mlkem
from cryptography.hazmat.primitives.asymmetric.mldsa import MLDSA87PrivateKey
from tink import streaming_aead

from review_terminal import run_prompted
from signature_interop import fingerprint, signed_keys, slot_cipher, stream_primitive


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


class Device:
    def __init__(self, words):
        master = pbkdf2_hmac("sha512", words, b"mnemonic", 2048)
        prk = hmac.digest(b"Mooseoft Encrypter identity v1", master, "sha256")
        root = MLDSA87PrivateKey.from_seed_bytes(hmac.digest(prk, b"root-signing-ml-dsa-87\x01", "sha256"))
        pq, _, classic = signed_keys(prk)
        self.paper = pq.public_key().public_bytes_raw() + classic
        self.daily = (mlkem.MLKEM1024PrivateKey.generate().public_key().public_bytes_raw()
                      + point(ec.generate_private_key(ec.SECP384R1())))
        self.signer = MLDSA87PrivateKey.generate()
        keys = [key.public_key().public_bytes_raw() for key in
                (self.signer, MLDSA87PrivateKey.generate(), MLDSA87PrivateKey.generate())]
        public = root.public_key().public_bytes_raw()
        self.evidence = sign(root, [
            "mooseoft.membership.mlkem1024.v2", ["Writer", public, token_hex(16), *keys],
            self.daily, self.paper,
        ])
        self.role = [fingerprint(public), digest(self.evidence), digest(self.daily), digest(self.paper), False]


def wrap(recipient, secret):
    pq, ciphertext = mlkem.MLKEM1024PublicKey.from_public_bytes(recipient[:1568]).encapsulate()
    ephemeral = ec.generate_private_key(ec.SECP384R1())
    peer = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP384R1(), recipient[1568:])
    cipher, nonce = slot_cipher(pq, ephemeral.exchange(ec.ECDH(), peer), point(ephemeral), recipient[1568:])
    return ciphertext + point(ephemeral) + cipher.encrypt(nonce, secret, b"")


def block(data):
    return len(data).to_bytes(4, "big") + data


def package(sender, recipients, content):
    manifest = sign(sender.signer, [
        "mooseoft.file.mlkem1024.v1", token_hex(16), sender.role[0],
        digest(sender.signer.public_key().public_bytes_raw()), digest(sender.evidence),
        sorted(device.role for device in recipients), "sample.bin", len(content), digest(content),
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


def check(binary, directory, vector):
    words = vector["mnemonic"].encode()
    other_words = b"zoo " * 23 + b"vote"
    reader, sender = Device(words), Device(other_words)
    assert reader.role[0] == vector["fingerprint"]
    assert digest(reader.paper) == vector["signed_recovery_recipient_sha256"]
    archive = directory / "python.moose"
    out = directory / "recovered"
    cli = [binary, "--home", directory / "empty", "decrypt", archive, "--recovery", "--review", "--out", out]

    def read(phrase, expected, status=0, review=b"yes"):
        prompts = [(b"24 English recovery words: ", phrase)]
        if review is not None:
            prompts.append((b"Type yes to proceed: ", review))
        with tempfile.TemporaryFile() as stdout:
            run_prompted(cli, prompts, status, stdout=stdout)
            assert stdout.tell() == 0
        if status:
            assert not out.exists()
        else:
            assert out.read_bytes() == expected
            out.unlink()

    write_archive(archive, [reader], package(sender, [reader], b""))
    read(words, b"")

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
        read(words, content)
        read(other_words, content)

    read(words, None, 1, b"no")
    archive.write_bytes(archive.read_bytes()[:-1])
    read(words, None, 1, None)
    # Valid outer authentication cannot repair a bad membership signature or a missing role.
    write_archive(archive, recipients, inner[:-1] + bytes([inner[-1] ^ 1]))
    read(words, None, 1, None)
    write_archive(archive, recipients, package(sender, [sender], content))
    read(words, None, 4, None)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft", type=Path)
    binary = parser.parse_args().mooseoft.resolve()
    streaming_aead.register()
    fixture = Path(__file__).resolve().parents[1] / "testdata/identity/recovery-v1.json"
    with tempfile.TemporaryDirectory() as temp:
        check(binary, Path(temp), json.loads(fixture.read_text()))
