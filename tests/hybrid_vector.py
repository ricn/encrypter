"""Check the Python reader against the HPKE working group's pinned draft-04 example."""
from hashlib import sha256
import json
from pathlib import Path
import sys

from cryptography.hazmat.primitives.asymmetric import ec
from signature_interop import keys_from_seed, slot_cipher


def check(path):
    data = path.read_bytes()
    if sha256(data).hexdigest() != "ba1f90672903e0df25610a1eef84b5f157e44d34849c0a72a2f9b164f3213888":
        raise ValueError("Unexpected draft-04 vector digest")
    (case,) = [row for row in json.loads(data)
               if (row["mode"], row["kem_id"], row["kdf_id"], row["aead_id"]) == (0, 81, 2, 2)]
    pq, classic, public = keys_from_seed(bytes.fromhex(case["skRm"]))
    assert pq.public_key().public_bytes_raw() + public == bytes.fromhex(case["pkRm"])
    enc = bytes.fromhex(case["enc"])
    peer = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP384R1(), enc[1568:])
    cipher, base = slot_cipher(pq.decapsulate(enc[:1568]), classic.exchange(ec.ECDH(), peer),
                               enc[1568:], public, info=bytes.fromhex(case["info"]))
    assert base == bytes.fromhex(case["base_nonce"])
    assert len(case["encryptions"]) == 10
    for sequence, item in enumerate(case["encryptions"]):
        nonce = (int.from_bytes(base, "big") ^ sequence).to_bytes(12, "big")
        assert nonce == bytes.fromhex(item["nonce"])
        assert cipher.decrypt(nonce, bytes.fromhex(item["ct"]), bytes.fromhex(item["aad"])) == bytes.fromhex(item["pt"])


if __name__ == "__main__":
    check(Path(sys.argv[1]))
