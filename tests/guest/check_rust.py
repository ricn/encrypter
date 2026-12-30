"""Check fresh synthetic Rust output with the pinned independent guest reader."""
from base64 import b32encode
from hashlib import sha256
from io import BytesIO
import json
import sys

from tink import streaming_aead

import read_vectors as reader


# In the same order as python_reads_rust_copies. Derive the expected roles
# and source independently, including mandatory access with retention off.
CASES = [
    (reader.MAX_FILE, {"sender": 1, "company": 2}),
    (65537, {"company": 2}),
    (65536, {"sender": 3}),
    (65535, {"sender": 2}),
    (4029, {"sender": 1}),
    (4028, {}), (4027, {}), (1, {}), (0, {}),
]


def check_pair(source, length, roles, people):
    size = int.from_bytes(reader.take(source, 4, "length"), "big")
    assert size <= reader.MAX_WIRE
    text = reader.take(source, 73, "text")
    label = reader.take(source, 4, "reference")
    check_attachment(reader.take(source, size, "wire"), text, label, length, roles, people)


def check_attachment(wire, text, label, length, roles, people):
    key = reader.parse_text(text, qr=True)
    header, slots, stream = reader.read_header(wire)
    reader.require(label == b32encode(header[10:26])[:4], "reference")
    secret, proof = reader.open_guest(header, key)
    inner = reader.decrypt_stream(header, stream, secret)
    # This signature is randomized. Locate its record for the existing reader,
    # which independently checks the signature and the exact counting pattern.
    records = BytesIO(inner)
    records.seek(8)
    while reader.block(records):
        pass
    manifest = reader.block(records)
    expected = {
        "name": "sample.bin", "content_length": length,
        "content_sha256": sha256((bytes(range(256)) * ((length+255)//256))[:length]).hexdigest(),
        "fields": {"manifest_sha256": sha256(manifest).hexdigest()},
    }
    fields, sender = reader.verify_inner(inner, expected, people["sender"][0][1])
    assert fields[1:3] == [header[10:26].hex(), sha256(header+stream[:40]).hexdigest()]
    binding, entries = reader.audience(fields[6], sender, len(slots))
    assert binding == proof
    assert entries == sorted(([role, *people[name][0]] for name, role in roles.items()),
                             key=lambda entry: entry[1])
    for name, (card, keys) in people.items():
        for paper, credential in enumerate(keys):
            # Real client vaults keep daily keys private. Their public digests
            # were checked above. Exercise those opens in the clients themselves.
            if credential is None:
                continue
            if name in roles:
                opened, index = reader.open_native(header, slots, credential)
                assert opened == secret
                reader.check_native(entries, index, card, credential, bool(paper), name)
            else:
                reader.expect_refusal("unwrap", reader.open_native, header, slots, credential)


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable Python assertions for interop checks")
    streaming_aead.register()
    corpus = reader.ROOT / "testdata/packages/guest-v1"
    index = json.loads((corpus / "vectors.json").read_bytes())
    people = reader.credentials(corpus, index, bytes.fromhex(index["salt"]))
    for length, roles in CASES:
        check_pair(sys.stdin.buffer, length, roles, people)
    assert not sys.stdin.buffer.read(1)
