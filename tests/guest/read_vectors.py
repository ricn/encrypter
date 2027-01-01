"""Verify the synthetic guest-v1 corpus independently of its writer. Test use only."""
import argparse
from base64 import b32decode, b32encode
from hashlib import pbkdf2_hmac, sha256
import hmac
from io import BytesIO
import json
from pathlib import Path
import re
import sys

import cbor2
from cryptography.exceptions import InvalidSignature, InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec, mlkem
from cryptography.hazmat.primitives.asymmetric.mldsa import MLDSA87PrivateKey, MLDSA87PublicKey
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from tink import TinkError, streaming_aead

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from signature_interop import fingerprint, keys_from_seed, signed_keys, slot_cipher, stream_primitive


MAX_FILE = 32 * 1024 * 1024
MAX_WIRE = 33 * 1024 * 1024
MAX_BLOCK = 65_536
PROTECTED = bytes.fromhex("a1013831")
ROOT = Path(__file__).resolve().parents[2]


class Refusal(Exception):
    """Only explicit protocol decisions may satisfy negative cases."""


def require(accepted, phase):
    if not accepted:
        raise Refusal(phase)


def expect(matches, field):
    if not matches:
        raise AssertionError(field)


def expect_refusal(phase, fn, *args, **kwargs):
    try:
        fn(*args, **kwargs)
    except Refusal as error:
        expect(str(error) == phase, fn.__name__ + " phase")
    else:
        raise AssertionError(fn.__name__ + " refusal")


def seed(salt, label):
    return sha256(b"Mooseoft guest v1 public test fixture\0" + salt + label.encode("ascii")).digest()


def parse_text(value, *, qr=False):
    grouped = len(value) == 73
    require(grouped or (not qr and len(value) == 60), "text")
    pattern = rb"MG1-[A-Z2-7]{4}(?:-[A-Z2-7]{4}){13}" if grouped else rb"MG1-[A-Z2-7]{56}"
    require(re.fullmatch(pattern, value), "text")
    symbols = value[4:].replace(b"-", b"")
    decoded = b32decode(symbols)
    guest = decoded[:32]
    require(decoded[32:] == sha256(b"Mooseoft guest v1 text" + guest).digest()[:3]
            and b32encode(decoded) == symbols, "text")
    return guest


def guest_credential(guest, fields):
    symbols = b32encode(guest + sha256(b"Mooseoft guest v1 text" + guest).digest()[:3])
    grouped = b"MG1-" + b"-".join(symbols[i:i+4] for i in range(0, 56, 4))
    compact = b"MG1-" + symbols
    expect(sha256(grouped).hexdigest() == fields["text_sha256"], "text")
    expect(sha256(compact).hexdigest() == fields["compact_sha256"], "compact")
    parsed = parse_text(grouped)
    expect(parse_text(grouped, qr=True) == parse_text(compact) == parsed == guest, "QR")
    expect_refusal("text", parse_text, compact, qr=True)
    expect_refusal("text", parse_text, grouped + b"\n")
    expect_refusal("text", parse_text, grouped[:-1] + (b"A" if grouped[-1:] != b"A" else b"B"))
    return parsed


def read_header(wire):
    require(10 <= len(wire) <= MAX_WIRE and wire[:9] == b"MOOSEGT\x01\x01", "structure")
    count = wire[9]
    require(count in (0, 2, 4), "structure")
    end = 86 + count * 1713
    require(len(wire) > end + 40 + 16 and wire[end] == 40, "structure")
    slots = [wire[i:i + 1713] for i in range(86, end, 1713)]
    require(len(set(slots)) == count, "structure")
    for slot in slots:
        point(slot[1568:1665])
    return wire[:end], slots, wire[end:]


def guest_output(context, guest, purpose):
    info = b"Mooseoft guest v1 " + purpose + context
    return HKDF(hashes.SHA256(), 32, context[10:26], info).derive(guest)


def open_guest(header, guest):
    context = header[:26]
    try:
        key = guest_output(context, guest, b"wrap")
        secret = AESGCM(key).decrypt(header[26:38], header[38:86], context)
    except InvalidTag:
        raise Refusal("unwrap") from None
    return secret, guest_output(context, guest, b"role")


def open_native(header, slots, keys):
    pq, classic, public = keys
    openings = []
    for index, slot in enumerate(slots):
        info = b"Mooseoft guest v1 native" + header[:26] + bytes([index])
        ephemeral = slot[1568:1665]
        shared = classic.exchange(ec.ECDH(), point(ephemeral))
        cipher, nonce = slot_cipher(pq.decapsulate(slot[:1568]), shared, ephemeral, public, info=info)
        try:
            openings.append((cipher.decrypt(nonce, slot[1665:], b""), index))
        except InvalidTag:
            continue
    require(len(openings) == 1, "unwrap")
    return openings[0]


def decrypt_stream(header, stream, secret):
    require(len(secret) == 32, "unwrap")
    try:
        primitive = stream_primitive(secret)
        with primitive.new_decrypting_stream(BytesIO(stream), sha256(header).digest()) as reader:
            inner = reader.read(33_687_572 + 1)
            require(len(inner) <= 33_687_572 and not reader.read(1), "integrity")
    except TinkError:
        raise Refusal("integrity") from None
    segments = (len(inner) + 40 + 4079) // 4080
    require(0 < len(inner) and len(stream) == len(inner) + 40 + 16 * segments, "integrity")
    return inner


def take(reader, size, phase):
    data = reader.read(size)
    require(len(data) == size, phase)
    return data


def check_basename(name):
    require(isinstance(name, str) and 1 <= len(name.encode()) <= 255, "manifest")
    require(not name.endswith((" ", ".")), "manifest")
    require(not re.search(r'[\x00-\x1f\x7f-\x9f/\\:*?"<>|\u202a-\u202e\u2066-\u2069]', name), "manifest")
    stem = name.split(".", 1)[0].rstrip()
    reserved = r"CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³]"
    require(not re.fullmatch(reserved, stem, re.ASCII | re.IGNORECASE), "manifest")


def item(reader, depth=0):
    """Read the small definite-length payload subset. Bound nesting before descent."""
    major, count = divmod(take(reader, 1, "record")[0], 32)
    require(major in (0, 2, 3, 4) and count <= 27, "record")
    if count >= 24:
        count = int.from_bytes(take(reader, 1 << (count - 24), "record"), "big")
    if major == 0:
        return count
    if major == 4:
        require(depth < 3 and count <= 10, "record")
        return [item(reader, depth + 1) for _ in range(count)]
    require(count <= MAX_BLOCK, "record")
    value = take(reader, count, "record")
    try:
        return value.decode() if major == 3 else value
    except UnicodeDecodeError:
        raise Refusal("record") from None


def record(encoded, kind, arity):
    # COSE_Sign1 with attached payload, fixed protected bytes and empty unprotected map.
    reader = BytesIO(encoded)
    require(reader.read(7) == b"\x84\x44" + PROTECTED + b"\xa0", "record")
    payload, signature = item(reader), item(reader)
    require(isinstance(payload, bytes) and isinstance(signature, bytes) and len(signature) == 4627, "record")
    require(cbor2.dumps([PROTECTED, {}, payload, signature], canonical=True) == encoded, "record")
    reader = BytesIO(payload)
    require(reader.read(1) == bytes([0x80 + arity]) and item(reader, 1) == kind, "record")
    fields = [kind] + [item(reader, 1) for _ in range(arity - 1)]
    require(cbor2.dumps(fields, canonical=True) == payload, "record")
    message = cbor2.dumps(["Signature1", PROTECTED, b"", payload], canonical=True)
    return fields, message, signature


def verify(public, signature, message):
    try:
        MLDSA87PublicKey.from_public_bytes(public).verify(signature, message)
    except (ValueError, InvalidSignature):
        raise Refusal("signature") from None


def point(data):
    require(len(data) == 97 and data[0] == 4, "encoding")
    try:
        return ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP384R1(), data)
    except ValueError:
        raise Refusal("encoding") from None


def parse_member(evidence):
    require(len(evidence) <= MAX_BLOCK, "membership")
    fields, message, signature = record(evidence, "mooseoft.membership.mlkem1024.v2", 4)
    _, base, daily, paper = fields
    require(isinstance(base, list) and len(base) == 6, "membership")
    name, root, generation, signing, management, endpoint = base
    require(isinstance(name, str) and name == name.strip() and 1 <= len(name.encode()) <= 128
            and all(c.isalnum() or c in " -_.'" for c in name), "membership")
    require(isinstance(generation, str) and re.fullmatch("[0-9a-f]{32}", generation), "membership")
    keys = (root, signing, management, endpoint)
    require(all(isinstance(key, bytes) and len(key) == 2592 for key in keys) and len(set(keys)) == 4,
            "membership")
    verify(root, signature, message)
    for key in (management, endpoint):
        MLDSA87PublicKey.from_public_bytes(key)
    require(daily != paper, "membership")
    for key in (daily, paper):
        require(isinstance(key, bytes) and len(key) == 1665, "membership")
        point(key[1568:])
        try:
            pq = mlkem.MLKEM1024PublicKey.from_public_bytes(key[:1568])
            require(pq.public_bytes_raw() == key[:1568], "membership")
        except ValueError:
            raise Refusal("membership") from None
    identity = [fingerprint(root), sha256(evidence).hexdigest(),
                sha256(daily).hexdigest(), sha256(paper).hexdigest()]
    return identity, signing


def block(reader):
    size = int.from_bytes(take(reader, 4, "structure"), "big")
    require(size <= MAX_BLOCK, "structure")
    return take(reader, size, "structure")


def verify_inner(inner, case, sender_head):
    reader = BytesIO(inner)
    require(reader.read(8) == b"MOOSEGP\x01", "structure")
    digest, length = sha256(), 0
    while frame := block(reader):
        require(length % MAX_BLOCK == 0 and length + len(frame) <= MAX_FILE, "structure")
        # Compare the public counting pattern without materializing another output file.
        expect(frame == (bytes(range(256)) * 256)[:len(frame)], "source")
        digest.update(frame)
        length += len(frame)
    manifest, evidence = block(reader), block(reader)
    require(not reader.read(1), "structure")
    sender, signing = parse_member(evidence)
    fields, message, signature = record(manifest, "mooseoft.guest.file.v1", 10)
    verify(signing, signature, message)
    require(fields[3:6] == [sender[0], sha256(signing).hexdigest(), sender[1]], "membership")
    check_basename(fields[7])
    require(fields[8:] == [length, digest.hexdigest()], "integrity")
    expect(sender[1] == sender_head, "sender")
    expect(fields[7:] == [case["name"], case["content_length"], case["content_sha256"]], "original")
    expect(sha256(manifest).hexdigest() == case["fields"]["manifest_sha256"], "manifest")
    return fields, sender


def audience(entries, sender, count):
    require(isinstance(entries, list) and 1 <= len(entries) <= 3, "role")
    guest, *identities = entries
    require(isinstance(guest, list) and len(guest) == 2 and guest[0] == 0
            and isinstance(guest[1], bytes) and len(guest[1]) == 32, "role")
    require(count == 2 * len(identities), "role")
    previous, seen, digests = "", 0, set()
    for entry in identities:
        require(isinstance(entry, list) and len(entry) == 5, "role")
        code, root, _, daily, paper = entry
        require(code in (1, 2, 3) and not seen & code, "role")
        require(all(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value)
                    for value in entry[1:]), "role")
        require(root > previous and daily != paper and digests.isdisjoint([daily, paper]), "role")
        require(not code & 1 or root == sender[0], "role")
        require(root != sender[0] or entry[1:] == sender, "role")
        previous, seen = root, seen | code
        digests.update((daily, paper))
    return guest[1], identities


def authorize_native(entries, index, reader_root, keys, paper, local=None):
    pq, _, public = keys
    digest = sha256(pq.public_key().public_bytes_raw() + public).hexdigest()
    _, root, head, daily_digest, paper_digest = entries[index // 2]
    require(root == reader_root and index % 2 == int(paper), "role")
    if local is not None:
        require(local[0] == root, "role")
    if paper:
        require(digest == paper_digest, "role")
        if local and local[1] == head:
            require(local[2:] == [daily_digest, paper_digest], "role")
    else:
        require(digest == daily_digest and local == [root, head, daily_digest, paper_digest], "role")


def check_native(entries, index, card, keys, paper, name):
    # First decide the actual path. Paper uses only the independently derived
    # root and key. Then vary the local head to exercise the recovery rules.
    args = entries, index, card[0], keys, paper
    authorize_native(*args, None if paper else card)
    other_head = [card[0], sha256(bytes.fromhex(card[1])).hexdigest(), *card[2:]]
    if paper:
        authorize_native(*args, other_head)
        if name == "wrong-daily":
            expect_refusal("role", authorize_native, *args, card)
        else:
            authorize_native(*args, card)
    else:
        expect_refusal("role", authorize_native, *args, other_head)


def credentials(directory, manifest, salt):
    vector = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_bytes())
    words = {"sender": vector["mnemonic"].encode(), "company": b"zoo " * 23 + b"vote"}
    people = {}
    for name, phrase in words.items():
        evidence = (directory / f"{name}.cose").read_bytes()
        card, _ = parse_member(evidence)
        master = pbkdf2_hmac("sha512", phrase, b"mnemonic", 2048)
        prk = hmac.digest(b"Mooseoft Encrypter identity v1", master, "sha256")
        root = MLDSA87PrivateKey.from_seed_bytes(hmac.digest(prk, b"root-signing-ml-dsa-87\x01", "sha256"))
        keys = [keys_from_seed(seed(salt, name + "/daily")), signed_keys(prk)]
        digests = [sha256(pq.public_key().public_bytes_raw() + ec_public).hexdigest()
                   for pq, _, ec_public in keys]
        expect(card == [fingerprint(root.public_key().public_bytes_raw()), manifest["memberships"][name],
                        *digests], name)
        people[name] = card, keys
    return people


# Independent expectations for the stable case IDs. Additional trial cases can
# use the same format (for instance, with larger synthetic sources).
ROLES = {
    "guest-only": {}, "retained-sender": {"sender": 1}, "required-company": {"company": 2},
    "all-three": {"sender": 1, "company": 2}, "sender-as-company": {"sender": 2},
    "combined-roles": {"sender": 3}, "mismatched-binding": {"sender": 1}, "missing-guest": {},
    "wrong-daily": {"company": 2}, "wrong-paper": {"company": 2},
    "foreign-retained": {"company": 1}, "duplicate-key": {"company": 2},
    "wrong-package": {}, "changed-header": {},
}
PATHS = ("guest", "wrong-guest", "sender-daily", "sender-paper", "company-daily", "company-paper")


def outcomes(name):
    results = dict.fromkeys(PATHS, "unwrap")
    results["guest"] = "review"
    for person in ROLES.get(name, {}):
        results[person + "-daily"] = results[person + "-paper"] = "review"
    if name in ("wrong-package", "changed-header"):
        results["guest"] = "integrity"
    elif name in ("missing-guest", "mismatched-binding"):
        results["guest"] = "role"
    elif name in ("foreign-retained", "duplicate-key"):
        results["guest"] = results["company-daily"] = results["company-paper"] = "role"
    elif name in ("wrong-daily", "wrong-paper"):
        results["company-daily"] = "role"
        if name == "wrong-paper":
            results["company-paper"] = "role"
    return results


def check_path(path, case, wire, people, salt):
    name = case["id"]
    kat = case["fields"]
    header, slots, stream = read_header(wire)
    if path == "guest":
        guest = guest_credential(seed(salt, "guest/" + name), kat)
        secret, proof = open_guest(header, guest)
    elif path == "wrong-guest":
        secret, proof = open_guest(header, seed(salt, "wrong/" + name))
    else:
        person, kind = path.split("-")
        card, pair = people[person]
        paper = kind == "paper"
        keys = pair[int(paper)]
        secret, index = open_native(header, slots, keys)
    inner = decrypt_stream(header, stream, secret)
    package_id = header[10:26]
    commitment = sha256(header + stream[:40]).hexdigest()
    expect(b32encode(package_id)[:4].decode() == kat["reference"], "reference")
    expect(sha256(header).hexdigest() == kat["header_sha256"], "header")
    expect(commitment == kat["commitment"], "commitment")
    expect(len(inner) == kat["inner_length"] and sha256(inner).hexdigest() == kat["inner_sha256"], "inner")
    fields, sender = verify_inner(inner, case, people["sender"][0][1])
    expect((fields[1] != package_id.hex()) == (name == "wrong-package"), "signed package ID")
    expect((fields[2] != commitment) == (name == "changed-header"), "signed commitment")
    require(fields[1:3] == [package_id.hex(), commitment], "integrity")
    if name == "missing-guest":
        expect(fields[6] == [], "missing guest")
    if name in ("foreign-retained", "duplicate-key"):
        company = people["company"][0]
        role = [1, *company] if name == "foreign-retained" else [2, *company[:2], company[3], company[3]]
        expect(fields[6][1:] == [role], "invalid company role")
    binding, entries = audience(fields[6], sender, len(slots))
    if name in ROLES:
        expected = {people[p][0][0]: code for p, code in ROLES[name].items()}
        expect({entry[1]: entry[0] for entry in entries} == expected, "native roles")
    if name in ("wrong-daily", "wrong-paper"):
        signed = entries[0][1:]
        company = people["company"][0]
        differences = [i for i in range(4) if signed[i] != company[i]]
        expect(differences == ([2] if name == "wrong-daily" else [3]), "signed key digest")
    if name == "mismatched-binding":
        other = guest_output(header[:26], seed(salt, "wrong/" + name), b"role")
        expect(hmac.compare_digest(binding, other), "alternate binding")
    if path in ("guest", "wrong-guest"):
        require(hmac.compare_digest(binding, proof), "role")
    else:
        check_native(entries, index, card, keys, paper, name)
    # The test ends at eligibility for review. It has no export or trust store.
    return "review"


def check(directory):
    manifest = json.loads((directory / "vectors.json").read_bytes())
    expect(manifest["format"] == "mooseoft.guest-v1.vectors.1", "format")
    spec = (ROOT / "docs/formats/guest-v1.md").read_bytes()
    expect(manifest["spec_sha256"] == sha256(spec).hexdigest(), "specification")
    public = (directory / "public-inputs.bin").read_bytes()
    expect(manifest["public_inputs_sha256"] == sha256(public).hexdigest(), "public inputs")
    salt = bytes.fromhex(manifest["salt"])
    expect(len(salt) == 16, "salt")
    people = credentials(directory, manifest, salt)
    seen = set()
    collision = {}
    for case in manifest["cases"]:
        name = case["id"]
        expect(re.fullmatch("[a-z0-9-]{1,64}", name) and name not in seen, "case ID")
        seen.add(name)
        with (directory / f"{name}.mguest").open("rb") as source:
            wire = source.read(MAX_WIRE + 1)
        expect(len(wire) == case["length"] and sha256(wire).hexdigest() == case["sha256"], name + " wire")
        expect(case["expect"] == outcomes(name), name + " expectations")
        if name in ("guest-only", "retained-sender"):
            collision[name] = read_header(wire)[0]
        for path in PATHS:
            try:
                outcome = check_path(path, case, wire, people, salt)
            except Refusal as refusal:
                outcome = str(refusal)
            except AssertionError as error:
                raise AssertionError(f"{name} {path} {error}") from None
            expect(outcome == case["expect"][path], f"{name} {path} phase ({outcome})")
    expect(seen >= ROLES.keys(), "required cases")
    first, second = collision["guest-only"], collision["retained-sender"]
    expect(b32encode(first[10:26])[:4] == b32encode(second[10:26])[:4] and first[10:26] != second[10:26],
           "matching public reference")
    for header, other in [(first, "retained-sender"), (second, "guest-only")]:
        expect_refusal("unwrap", open_guest, header, seed(salt, "guest/" + other))
    print(f"Guest v1 passed for {len(seen)} cases and {len(seen) * len(PATHS)} access decisions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", nargs="?", type=Path, default=ROOT / "testdata/packages/guest-v1")
    streaming_aead.register()
    try:
        check(parser.parse_args().directory)
    except (AssertionError, Refusal) as error:
        raise SystemExit(f"Guest vector check failed at {error}") from None
