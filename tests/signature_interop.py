"""Check v1 recovery, contact and archive signatures with Go age, CBOR2 and OpenSSL."""
import argparse
from hashlib import pbkdf2_hmac, sha256
import hmac
from io import BytesIO
import json
from pathlib import Path
import subprocess
import tempfile

import bech32
import cbor2
from cryptography.hazmat.primitives.asymmetric.mldsa import MLDSA87PrivateKey, MLDSA87PublicKey
from review_terminal import run_prompted


def fingerprint(public):
    return sha256(b"Mooseoft Encrypter identity fingerprint v1\0" + public).hexdigest()


def record(encoded):
    protected, unprotected, payload, signature = cbor2.loads(encoded)
    assert cbor2.dumps([protected, unprotected, payload, signature], canonical=True) == encoded
    assert protected == bytes.fromhex("a1013831") and unprotected == {}
    data = cbor2.loads(payload)
    assert cbor2.dumps(data, canonical=True) == payload
    message = cbor2.dumps(["Signature1", protected, b"", payload], canonical=True)
    return data, message, signature


def membership(encoded):
    state, message, signature = record(encoded)
    assert state[0] == "mooseoft.membership.v1"
    assert all(len(state[n]) == 2592 for n in (2, 6, 7, 9))
    MLDSA87PublicKey.from_public_bytes(state[2]).verify(signature, message)
    return state


def block(stream):
    size = stream.read(4)
    assert len(size) == 4
    length = int.from_bytes(size, "big")
    data = stream.read(length)
    assert len(data) == length
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft")
    binary = Path(parser.parse_args().mooseoft).resolve()
    fixtures = Path(__file__).resolve().parents[1] / "testdata"
    vector = json.loads((fixtures / "identity/recovery-v1.json").read_text())
    words = vector["mnemonic"].encode()
    master = pbkdf2_hmac("sha512", words, b"mnemonic", 2048)
    prk = hmac.digest(b"Mooseoft Encrypter identity v1", master, "sha256")
    root_seed = hmac.digest(prk, b"root-signing-ml-dsa-87\x01", "sha256")
    root = MLDSA87PrivateKey.from_seed_bytes(root_seed).public_key().public_bytes_raw()
    assert root.hex() == vector["root_public_hex"]
    assert fingerprint(root) == vector["fingerprint"]

    recovery_seed = hmac.digest(prk, b"recovery-age-mlkem768x25519\x01", "sha256")
    address = bech32.bech32_encode("age-secret-key-pq-", bech32.convertbits(recovery_seed, 8, 5))
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        identity = directory / "public-fixture-identity.txt"
        identity.write_text(address.upper() + "\n")
        recipient = subprocess.check_output(["age-keygen", "-y", identity]).decode().strip()
        assert recipient == vector["recovery_recipient"]

        cli = [binary, "--home", directory / "profile"]
        run_prompted(cli + ["identity", "recover", "--name", "Interop", "--vault"], [
            (b"24 English recovery words: ", words), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", b"test vault"), (b"Repeat the vault passphrase: ", b"test vault"),
        ])
        profile = json.loads((directory / "profile" / (fingerprint(root) + ".profile")).read_bytes())
        assert (profile["format"], profile["version"]) == ("mooseoft.profile", 1)
        assert membership(bytes.fromhex(profile["data"]["evidence"]))[2] == root
        card = directory / "card"
        run_prompted(cli + ["contact", "export", "--out", card], [(b"Vault passphrase: ", b"test vault")])
        intro, message, signature = record(card.read_bytes())
        state = membership(intro[3])
        assert intro[0] == "mooseoft.contact.v1" and state[2] == root
        MLDSA87PublicKey.from_public_bytes(state[6]).verify(signature, message)

        old_head = sha256(intro[3]).hexdigest()
        replacement = [binary, "--home", directory / "replacement"]
        run_prompted(replacement + ["identity", "recover", "--name", "Interop", "--vault", "--replaces", old_head], [
            (b"24 English recovery words: ", b"v1: " + words), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", b"test vault"), (b"Repeat the vault passphrase: ", b"test vault"),
        ])
        replacement_card = directory / "replacement.contact"
        run_prompted(replacement + ["contact", "export", "--out", replacement_card], [(b"Vault passphrase: ", b"test vault")])
        new, message, signature = record(replacement_card.read_bytes())
        branch = membership(new[3])
        assert new[0] == "mooseoft.contact.replacement.v1" and branch[2] == root
        MLDSA87PublicKey.from_public_bytes(branch[6]).verify(signature, message)
        notice, message, signature = record(new[4])
        assert notice == ["mooseoft.device-replacement.v1", old_head, sha256(new[3]).hexdigest()]
        MLDSA87PublicKey.from_public_bytes(root).verify(signature, message)

        for filename, kind in [("signed", "mooseoft.file.v1"), ("collection", "mooseoft.collection.tar.v1")]:
            archive = fixtures / "packages" / f"{filename}-v1.moose.age"
            inner = BytesIO(subprocess.check_output(["age", "-d", "-i", identity, archive]))
            assert inner.read(8) == b"MOOSEPK\x01"
            content = b"".join(iter(lambda: block(inner), b""))
            manifest, message, signature = record(block(inner))
            evidence = block(inner)
            state = membership(evidence)
            MLDSA87PublicKey.from_public_bytes(state[6]).verify(signature, message)
            assert manifest[0] == kind and manifest[2] == fingerprint(state[2])
            assert manifest[3] == sha256(state[6]).hexdigest()
            assert manifest[4] == sha256(evidence).hexdigest()
            assert any(a[0] == vector["fingerprint"] and not a[4] for a in manifest[5])
            assert manifest[7:] == [len(content), sha256(content).hexdigest()]
            assert not inner.read()
            if filename == "signed":
                assert content == (fixtures / "age/message.txt").read_bytes()


if __name__ == "__main__":
    main()
