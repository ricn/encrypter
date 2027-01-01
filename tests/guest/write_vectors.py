"""Write public, synthetic guest-v1 fixtures. Never use these inputs for real data."""
import argparse
from base64 import b32encode
from hashlib import pbkdf2_hmac, sha256
import hmac
from io import BytesIO
import json
from pathlib import Path
from secrets import token_bytes
import sys

import cbor2
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.mldsa import MLDSA87PrivateKey
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
from signature_interop import fingerprint, keys_from_seed, signed_keys, slot_cipher
from write_v1 import block, digest, point


def public(key):
    return key.public_key().public_bytes_raw()


def derive(secret, salt, info):
    return HKDF(hashes.SHA256(), 32, salt, info).derive(secret)


class Inputs:
    """Replay only the public outputs of randomized operations, or make new ones."""
    def __init__(self, replay):
        self.replay = replay
        self.data = BytesIO()
        if replay:
            corpus = ROOT / "testdata/packages/guest-v1"
            index = json.loads((corpus / "vectors.json").read_bytes())
            self.salt = bytes.fromhex(index["salt"])
            data = (corpus / "public-inputs.bin").read_bytes()
            assert digest(data) == index["public_inputs_sha256"]
            self.data = BytesIO(data)
        else:
            self.salt = token_bytes(16)

    def seed(self, label):
        return sha256(b"Mooseoft guest v1 public test fixture\0" + self.salt + label.encode("ascii")).digest()

    def sign(self, key, fields):
        protected = bytes.fromhex("a1013831")
        payload = cbor2.dumps(fields, canonical=True)
        message = cbor2.dumps(["Signature1", protected, b"", payload], canonical=True)
        if self.replay:
            signature = self.data.read(4627)
        else:
            signature = key.sign(message)
            self.data.write(signature)
        key.public_key().verify(signature, message)
        return cbor2.dumps([protected, {}, payload, signature], canonical=True)

    def wrap(self, recipient, info, secret):
        pq, classic, raw = recipient
        if self.replay:
            ciphertext, ephemeral = self.data.read(1568), self.data.read(97)
            pq_secret = pq.decapsulate(ciphertext)
            peer = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP384R1(), ephemeral)
            dh_secret = classic.exchange(ec.ECDH(), peer)
        else:
            pq_secret, ciphertext = pq.public_key().encapsulate()
            private = ec.generate_private_key(ec.SECP384R1())
            ephemeral = point(private)
            dh_secret = private.exchange(ec.ECDH(), classic.public_key())
            self.data.write(ciphertext + ephemeral)
        cipher, nonce = slot_cipher(pq_secret, dh_secret, ephemeral, raw, info=info)
        return ciphertext + ephemeral + cipher.encrypt(nonce, secret, b"")


class Device:
    def __init__(self, inputs, name, words):
        master = pbkdf2_hmac("sha512", words, b"mnemonic", 2048)
        prk = hmac.digest(b"Mooseoft Encrypter identity v1", master, "sha256")
        root = MLDSA87PrivateKey.from_seed_bytes(hmac.digest(prk, b"root-signing-ml-dsa-87\x01", "sha256"))
        self.root = fingerprint(public(root))
        self.keys = (keys_from_seed(inputs.seed(name + "/daily")), signed_keys(prk))
        recipients = [public(pq) + raw for pq, _, raw in self.keys]
        self.digests = [digest(key) for key in recipients]
        self.signer, management, endpoint = [
            MLDSA87PrivateKey.from_seed_bytes(inputs.seed(name + "/" + purpose))
            for purpose in ("signing", "management", "endpoint")
        ]
        generation = inputs.seed(name + "/generation")[:16].hex()
        self.evidence = inputs.sign(root, [
            "mooseoft.membership.mlkem1024.v2",
            [name, public(root), generation, public(self.signer), public(management), public(endpoint)],
            *recipients,
        ])


def encrypt_stream(secret, header, stream_header, inner):
    # The COSE signature commits to the stream header before encryption starts.
    key = derive(secret, stream_header[1:33], sha256(header).digest())
    cipher = AESGCM(key)
    segments = []
    offset = 0
    while offset < len(inner):
        chunk = inner[offset:offset + (4080 if segments else 4040)]
        offset += len(chunk)
        nonce = stream_header[33:] + len(segments).to_bytes(4, "big") + bytes([offset == len(inner)])
        segments.append(cipher.encrypt(nonce, chunk, b""))
    return b"".join(segments)


def write_case(target, inputs, devices, case, length, roles):
    def seed(label):
        return inputs.seed(label + "/" + case)

    content = (bytes(range(256)) * ((length + 255) // 256))[:length]
    guest, secret = seed("guest"), seed("file")
    package = seed("package")[:16]
    if case == "retained-sender":
        # Deliberately collide with guest-only's public reference.
        package = inputs.seed("package/guest-only")[:3] + package[3:]
    context = b"MOOSEGT\x01\x01" + bytes([2 * len(roles)]) + package
    nonce = seed("nonce")[:12]
    key = derive(guest, package, b"Mooseoft guest v1 wrap" + context)
    wrap = AESGCM(key).encrypt(nonce, secret, context)
    binding_key = seed("wrong") if case == "mismatched-binding" else guest
    binding = derive(binding_key, package, b"Mooseoft guest v1 role" + context)
    audience = [] if case == "missing-guest" else [[0, binding]]
    slots = []
    for name in sorted(roles, key=lambda n: devices[n].root):
        device = devices[name]
        daily, paper = device.digests
        if case == "wrong-daily":
            daily = digest(b"other daily")
        if case == "wrong-paper":
            paper = digest(b"other paper")
        if case == "duplicate-key":
            daily = paper
        audience.append([roles[name], device.root, digest(device.evidence), daily, paper])
        for recipient in device.keys:
            info = b"Mooseoft guest v1 native" + context + bytes([len(slots)])
            slots.append(inputs.wrap(recipient, info, secret))

    header = context + nonce + wrap + b"".join(slots)
    stream_header = b"\x28" + seed("salt") + seed("prefix")[:7]
    signed_header = header + stream_header
    if case == "changed-header":
        # Valid signature over a different T. Authenticate the actual stream in full.
        signed_header = signed_header[:-1] + bytes([signed_header[-1] ^ 1])
    signed_id = seed("other")[:16] if case == "wrong-package" else package
    sender = devices["sender"]
    manifest = inputs.sign(sender.signer, [
        "mooseoft.guest.file.v1", signed_id.hex(), digest(signed_header),
        sender.root, digest(public(sender.signer)), digest(sender.evidence), audience,
        "sample.bin", length, digest(content),
    ])
    frames = b"".join(block(content[i:i + 65536]) for i in range(0, length, 65536))
    inner = b"MOOSEGP\x01" + frames + block(b"") + block(manifest) + block(sender.evidence)
    wire = header + stream_header + encrypt_stream(secret, header, stream_header, inner)
    (target / (case + ".mguest")).write_bytes(wire)

    expect = {"guest": "review", "wrong-guest": "unwrap"}
    for name in devices:
        for path in ("daily", "paper"):
            expect[f"{name}-{path}"] = "review" if name in roles else "unwrap"
    if case in ("mismatched-binding", "missing-guest"):
        expect["guest"] = "role"
    if case in ("wrong-package", "changed-header"):
        expect["guest"] = "integrity"
    if case in ("foreign-retained", "duplicate-key"):
        expect["guest"] = expect["company-daily"] = expect["company-paper"] = "role"
    if case in ("wrong-daily", "wrong-paper"):
        expect["company-daily"] = "role"
    if case == "wrong-paper":
        expect["company-paper"] = "role"

    symbols = b32encode(guest + sha256(b"Mooseoft guest v1 text" + guest).digest()[:3])
    grouped = b"MG1-" + b"-".join(symbols[i:i + 4] for i in range(0, 56, 4))
    return {
        "id": case, "name": "sample.bin", "content_length": length, "content_sha256": digest(content),
        "length": len(wire), "sha256": digest(wire), "expect": expect,
        "fields": {
            "reference": b32encode(package)[:4].decode("ascii"),
            "text_sha256": digest(grouped), "compact_sha256": digest(b"MG1-" + symbols),
            "header_sha256": digest(header), "commitment": digest(header + stream_header),
            "inner_length": len(inner), "inner_sha256": digest(inner), "manifest_sha256": digest(manifest),
        },
    }


def write(target, replay, boundaries):
    target.mkdir()
    inputs = Inputs(replay)
    recovery = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_bytes())
    devices = {
        "sender": Device(inputs, "sender", recovery["mnemonic"].encode()),
        "company": Device(inputs, "company", b"zoo " * 23 + b"vote"),
    }
    for name, device in devices.items():
        (target / (name + ".cose")).write_bytes(device.evidence)

    cases = []

    def add(case, length, **roles):
        cases.append(write_case(target, inputs, devices, case, length, roles))

    add("guest-only", 0)
    add("retained-sender", 1, sender=1)
    add("required-company", 65537, company=2)
    add("all-three", 4028, sender=1, company=2)
    add("sender-as-company", 4027, sender=2)
    add("combined-roles", 4029, sender=3)
    add("mismatched-binding", 33, sender=1)
    add("missing-guest", 34)
    add("wrong-daily", 35, company=2)
    add("wrong-paper", 36, company=2)
    add("wrong-package", 37)
    add("changed-header", 38)
    add("foreign-retained", 39, company=1)
    add("duplicate-key", 40, company=2)
    if boundaries:
        for size in (65535, 65536, 4194304, 33554432, 4027):
            add(f"size-{size}", size)
        # One frame and a two-byte CBOR length throughout this range.
        full = 4027 + (-(cases[-1]["fields"]["inner_length"] + 40)) % 4080
        for offset in (-1, 0, 1):
            add(f"final-{full + offset}", full + offset)
            assert (cases[-1]["fields"]["inner_length"] + 40) % 4080 == offset % 4080

    assert not inputs.data.read(1)
    (target / "public-inputs.bin").write_bytes(inputs.data.getvalue())
    index = {
        "format": "mooseoft.guest-v1.vectors.1",
        "spec_sha256": digest((ROOT / "docs/formats/guest-v1.md").read_bytes()),
        "salt": inputs.salt.hex(), "public_inputs_sha256": digest(inputs.data.getvalue()),
        "memberships": {name: digest(device.evidence) for name, device in devices.items()},
        "cases": cases,
    }
    (target / "vectors.json").write_bytes((json.dumps(index, indent=2) + "\n").encode())


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable Python assertions for interop checks")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="new directory for generated files")
    options = parser.add_mutually_exclusive_group()
    options.add_argument("--replay", action="store_true", help="use the published public inputs")
    options.add_argument("--boundaries", action="store_true", help="include large and exact segment cases")
    args = parser.parse_args()
    write(args.directory, args.replay, args.boundaries)
