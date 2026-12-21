"""Check signed archives and company recovery with OpenSSL and Tink."""
import argparse
from hashlib import pbkdf2_hmac, sha256, sha3_256, shake_256
import hmac
from io import BytesIO
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile

import cbor2
from tink import proto_keyset_format, secret_key_access, streaming_aead
from tink.proto import aes_gcm_hkdf_streaming_pb2, common_pb2, tink_pb2
from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ec, mlkem
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.asymmetric.mldsa import MLDSA87PrivateKey, MLDSA87PublicKey
from review_terminal import cli_device_code, run_prompted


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
    kind, base, daily, paper = state
    assert len(daily) == len(paper) == 1665 and daily != paper
    assert kind == "mooseoft.membership.mlkem1024.v2"
    name, root, generation, signing, management, endpoint = base
    assert all(len(key) == 2592 for key in (root, signing, management, endpoint))
    MLDSA87PublicKey.from_public_bytes(root).verify(signature, message)
    return root, signing


def block(stream):
    size = stream.read(4)
    assert len(size) == 4
    length = int.from_bytes(size, "big")
    data = stream.read(length)
    assert len(data) == length
    return data


def signed_keys(prk):
    seed = hmac.digest(prk, b"recovery-mlkem1024-p384\x01", "sha256")
    return keys_from_seed(seed)


def keys_from_seed(seed):
    expanded = shake_256(seed).digest(112)
    pq = mlkem.MLKEM1024PrivateKey.from_seed_bytes(expanded[:64])
    classic = ec.derive_private_key(int.from_bytes(expanded[64:], "big"), ec.SECP384R1())
    public = classic.public_key().public_bytes(serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint)
    return pq, classic, public


def unwrap(slot, pq, classic, public):
    # HPKE Base suite (0x0051, HKDF-SHA384, AES-256-GCM), sequence zero.
    ephemeral = slot[1568:1665]
    classical_ss = classic.exchange(ec.ECDH(), ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP384R1(), ephemeral))
    cipher, nonce = slot_cipher(pq.decapsulate(slot[:1568]), classical_ss, ephemeral, public)
    return cipher.decrypt(nonce, slot[1665:], b"")


def slot_cipher(pq_ss, classical_ss, ephemeral, public, *, info=b"Mooseoft signed envelope v1 file key"):
    shared = sha3_256(pq_ss + classical_ss + ephemeral + public + b"MLKEM1024-P384").digest()
    suite = b"HPKE-v1HPKE" + bytes.fromhex("0051 0002 0002")
    def extract(salt, label, ikm):
        return hmac.digest(salt, suite + label + ikm, "sha384")
    ctx = b"\0" + extract(b"", b"psk_id_hash", b"") + extract(b"", b"info_hash", info)
    secret = extract(shared, b"secret", b"")
    def expand(label, length):
        info = length.to_bytes(2, "big") + suite + label + ctx
        return hmac.digest(secret, info + b"\x01", "sha384")[:length]
    return AESGCM(expand(b"key", 32)), expand(b"base_nonce", 12)


def signed_stream(data, keys):
    assert data[:9] == b"MOOSECT\x01\x01" and 1 <= data[9] <= 64
    header_end = 10 + data[9] * 1713
    for start in range(10, header_end, 1713):
        try:
            secret = unwrap(data[start:start+1713], *keys)
            break
        except InvalidTag:
            continue
    else:
        raise AssertionError("no matching signed recipient")
    return stream_primitive(secret), data[:header_end], data[header_end:]


def stream_primitive(secret):
    assert len(secret) == 32
    params = aes_gcm_hkdf_streaming_pb2.AesGcmHkdfStreamingParams(
        ciphertext_segment_size=4096, derived_key_size=32, hkdf_hash_type=common_pb2.SHA256)
    key = aes_gcm_hkdf_streaming_pb2.AesGcmHkdfStreamingKey(params=params, key_value=secret)
    key_data = tink_pb2.KeyData(type_url="type.googleapis.com/google.crypto.tink.AesGcmHkdfStreamingKey",
                                value=key.SerializeToString(), key_material_type=tink_pb2.KeyData.SYMMETRIC)
    keyset = tink_pb2.Keyset(primary_key_id=1)
    keyset.key.add(key_data=key_data, status=tink_pb2.ENABLED, key_id=1, output_prefix_type=tink_pb2.RAW)
    handle = proto_keyset_format.parse(keyset.SerializeToString(), secret_key_access.TOKEN)
    return handle.primitive(streaming_aead.StreamingAead)


def open_signed(data, keys):
    primitive, header, ciphertext = signed_stream(data, keys)
    with primitive.new_decrypting_stream(BytesIO(ciphertext), sha256(header).digest()) as reader:
        return BytesIO(reader.read())


def check_written_collection(archive, keys, source, expected_roles, sender):
    stream = open_signed(archive.read_bytes(), keys)
    assert stream.read(8) == b"MOOSEPK\x01"
    content = b"".join(iter(lambda: block(stream), b""))
    manifest, message, signature = record(block(stream))
    evidence = block(stream)
    assert not stream.read() and evidence == sender
    root, signer = membership(evidence)
    MLDSA87PublicKey.from_public_bytes(signer).verify(signature, message)
    assert manifest[0] == "mooseoft.collection.tar.mlkem1024.v1"
    assert len(bytes.fromhex(manifest[1])) == 16
    assert manifest[2:5] == [fingerprint(root), sha256(signer).hexdigest(), sha256(evidence).hexdigest()]
    assert manifest[5] == sorted(expected_roles)
    assert manifest[6:] == [source.name, len(content), sha256(content).hexdigest()]
    with tarfile.open(fileobj=BytesIO(content), mode="r:") as tree:
        members = tree.getmembers()
        assert len(members) == 3
        assert {m.name for m in members} == {"nested", "nested/sample", "empty"}
        assert tree.getmember("nested").isdir()
        for name in ("nested/sample", "empty"):
            assert tree.getmember(name).isreg()
            assert tree.extractfile(name).read() == (source / name).read_bytes()
        assert content[tree.offset:] == bytes(1024)


def signed_role(evidence, retained):
    root, _ = membership(evidence)
    daily, paper = record(evidence)[0][2:]
    return [fingerprint(root), sha256(evidence).hexdigest(), sha256(daily).hexdigest(),
            sha256(paper).hexdigest(), retained]


def check_company_recovery(binary, directory, card, vector, recovery_keys, source):
    # Separate policy signer, custodian (the public paper vector), and employee.
    authority = MLDSA87PrivateKey.generate()
    issuer = authority.public_key().public_bytes_raw()
    payload = cbor2.dumps([
        "mooseoft.company-recovery.v1", issuer, 1, vector["fingerprint"],
        vector["signed_recovery_recipient_sha256"], "Interop",
    ], canonical=True)
    headers = cbor2.dumps({1: -50}, canonical=True)
    signature = authority.sign(cbor2.dumps(["Signature1", headers, b"", payload], canonical=True))
    policy = directory / "independent.policy"
    policy.write_bytes(cbor2.dumps([headers, {}, payload, signature], canonical=True))

    employee = [binary, "--home", directory / "employee"]
    run_prompted(employee + ["identity", "recover", "--name", "Employee", "--vault"], [
        (b"24 English recovery words: ", b"zoo " * 23 + b"vote"),
        (b"Type yes to enroll a replacement: ", b"yes"),
        (b"Choose a vault passphrase: ", b"test vault"), (b"Repeat the vault passphrase: ", b"test vault"),
    ])
    employee_id = subprocess.check_output(employee + ["identity", "list"], text=True).split()[0]
    evidence = record(card.read_bytes())[0][3]
    company_head = sha256(evidence).hexdigest()
    daily_key, paper_key = record(evidence)[0][2:]
    assert len({fingerprint(issuer), employee_id, vector["fingerprint"]}) == 3
    # Exercise issuance with the third fixture as a dedicated IT signer before enrollment.
    kit = directory / "managed"
    kit.mkdir()
    (kit / "company.policy").write_bytes(policy.read_bytes())
    (kit / "company.contact").write_bytes(card.read_bytes())
    signer = cli_device_code(employee).decode()
    approve = employee + ["provision", "approve", kit, "--organization", "Interop",
                          "--authority", fingerprint(issuer), "--signer", signer, "--sequence", "1"]
    unlock = [(b"Vault passphrase: ", b"test vault")]
    run_prompted(approve + ["--device", signer], unlock, expected_status=1)
    assert not (kit / "company.renewal").exists()
    run_prompted(approve + ["--device", company_head], unlock)
    approval, message, signature = record((kit / "company.renewal").read_bytes())
    assert sha256(approval[1]).hexdigest() == signer
    signer_root, signing_key = membership(approval[1])
    assert fingerprint(signer_root) == employee_id
    MLDSA87PublicKey.from_public_bytes(signing_key).verify(signature, message)
    assert approval[2:9] == ["Interop", fingerprint(issuer), sha256(policy.read_bytes()).hexdigest(),
                             vector["fingerprint"], company_head, sha256(card.read_bytes()).hexdigest(), 1]
    assert approval[10] - approval[9] == 2592000
    subprocess.run(employee + ["contact", "import", card], check=True, capture_output=True)
    subprocess.run(employee + ["contact", "verify", "Interop", "--device-code", company_head],
                   check=True, capture_output=True)
    subprocess.run(employee + ["policy", "install", policy, "--authority", fingerprint(issuer)],
                   check=True, capture_output=True)
    archive = directory / "company.moose"
    run_prompted(employee + ["encrypt", source, "--out", archive, "--no-sender-copy"],
                 [(b"Vault passphrase: ", b"test vault")])

    # Read using only the custodian's paper-derived key and independent format code.
    stream = open_signed(archive.read_bytes(), recovery_keys)
    assert stream.read(8) == b"MOOSEPK\x01"
    content = b"".join(iter(lambda: block(stream), b""))
    assert content == source.read_bytes()
    manifest, message, signature = record(block(stream))
    sender_evidence = block(stream)
    sender_root, sender_key = membership(sender_evidence)
    MLDSA87PublicKey.from_public_bytes(sender_key).verify(signature, message)
    assert manifest[0] == "mooseoft.file.mlkem1024.v1"
    assert manifest[2] == fingerprint(sender_root) == employee_id
    assert manifest[3:5] == [sha256(sender_key).hexdigest(), sha256(sender_evidence).hexdigest()]
    roles = manifest[5]
    assert len(roles) == 2 and {role[0] for role in roles} == {employee_id, vector["fingerprint"]}
    company_role = [vector["fingerprint"], company_head, sha256(daily_key).hexdigest(),
                    sha256(paper_key).hexdigest(), False]
    assert sorted([company_role, signed_role(sender_evidence, False)]) == roles
    assert manifest[6:] == [source.name, len(content), sha256(content).hexdigest()]
    assert not stream.read()

    # With a contact selected, the employee has a retained sender role.
    folder = directory / "bundle"
    archive = directory / "company-tree.moose"
    run_prompted(employee + ["encrypt", folder, "--to", "Interop", "--out", archive],
                 [(b"Vault passphrase: ", b"test vault")])
    check_written_collection(archive, recovery_keys, folder,
                             [company_role, signed_role(sender_evidence, True)], sender_evidence)


def check_managed_renewal(kit):
    """Read the fixed public Rust vector independently of the provisioning client."""
    pins = json.loads((kit / "pins.json").read_text())
    policy = (kit / "company.policy").read_bytes()
    contact = (kit / "company.contact").read_bytes()
    value, message, signature = record(policy)
    kind, issuer, revision, recipient, paper_hash, _ = value
    MLDSA87PublicKey.from_public_bytes(issuer).verify(signature, message)
    assert kind == "mooseoft.company-recovery.v1"
    assert fingerprint(issuer) == pins["authority"] and revision == pins["revision"]
    card, message, signature = record(contact)
    kind, issued, expiry, member = card
    custodian, signer = membership(member)
    MLDSA87PublicKey.from_public_bytes(signer).verify(signature, message)
    assert kind == "mooseoft.contact.v1" and expiry - issued == 2592000
    assert recipient == fingerprint(custodian) == pins["recipient"]
    assert sha256(member).hexdigest() == pins["device"]
    assert sha256(record(member)[0][3]).hexdigest() == paper_hash
    renewal, message, signature = record((kit / "company.renewal").read_bytes())
    it_member = renewal[1]
    it_root, it_signer = membership(it_member)
    assert sha256(it_member).hexdigest() == pins["signer"]
    assert it_root not in (issuer, custodian)
    MLDSA87PublicKey.from_public_bytes(it_signer).verify(signature, message)
    assert issued <= pins["confirmed"] < expiry
    assert renewal == [
        "mooseoft.company-renewal.v1", it_member, pins["organization"], pins["authority"],
        sha256(policy).hexdigest(), recipient, pins["device"], sha256(contact).hexdigest(),
        pins["sequence"], pins["confirmed"], pins["confirmed"] + 2592000,
    ]


def main():
    streaming_aead.register()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mooseoft")
    binary = Path(parser.parse_args().mooseoft).resolve()
    fixtures = Path(__file__).resolve().parents[1] / "testdata"
    check_managed_renewal(fixtures / "identity/managed-v1")
    vector = json.loads((fixtures / "identity/recovery-v1.json").read_text())
    words = vector["mnemonic"].encode()
    master = pbkdf2_hmac("sha512", words, b"mnemonic", 2048)
    prk = hmac.digest(b"Mooseoft Encrypter identity v1", master, "sha256")
    root_seed = hmac.digest(prk, b"root-signing-ml-dsa-87\x01", "sha256")
    root = MLDSA87PrivateKey.from_seed_bytes(root_seed).public_key().public_bytes_raw()
    assert root.hex() == vector["root_public_hex"]
    assert fingerprint(root) == vector["fingerprint"]

    keys = signed_keys(prk)
    signed_public = keys[0].public_key().public_bytes_raw() + keys[2]
    assert sha256(signed_public).hexdigest() == vector["signed_recovery_recipient_sha256"]

    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        cli = [binary, "--home", directory / "profile"]
        run_prompted(cli + ["identity", "recover", "--name", "Interop", "--vault"], [
            (b"24 English recovery words: ", words), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", b"test vault"), (b"Repeat the vault passphrase: ", b"test vault"),
        ])
        profile = json.loads((directory / "profile" / (fingerprint(root) + ".profile")).read_bytes())
        assert (profile["format"], profile["version"]) == ("mooseoft.profile", 1)
        assert set(profile["data"]) == {"evidence", "credentials"}
        assert membership(bytes.fromhex(profile["data"]["evidence"]))[0] == root
        evidence = bytes.fromhex(profile["data"]["evidence"])
        assert record(evidence)[0][0] == "mooseoft.membership.mlkem1024.v2"
        assert record(evidence)[0][3] == signed_public
        card = directory / "card"
        run_prompted(cli + ["contact", "export", "--out", card], [(b"Vault passphrase: ", b"test vault")])
        intro, message, signature = record(card.read_bytes())
        card_root, card_key = membership(intro[3])
        assert intro[0] == "mooseoft.contact.v1" and card_root == root
        MLDSA87PublicKey.from_public_bytes(card_key).verify(signature, message)

        old_head = sha256(intro[3]).hexdigest()
        replacement = [binary, "--home", directory / "replacement"]
        run_prompted(replacement + ["identity", "recover", "--name", "Interop", "--vault", "--replaces", old_head], [
            (b"24 English recovery words: ", b"v1: " + words), (b"Type yes to enroll a replacement: ", b"yes"),
            (b"Choose a vault passphrase: ", b"test vault"), (b"Repeat the vault passphrase: ", b"test vault"),
        ])
        replacement_card = directory / "replacement.contact"
        run_prompted(replacement + ["contact", "export", "--out", replacement_card], [(b"Vault passphrase: ", b"test vault")])
        new, message, signature = record(replacement_card.read_bytes())
        branch_root, branch_key = membership(new[3])
        assert new[0] == "mooseoft.contact.replacement.v1" and branch_root == root
        MLDSA87PublicKey.from_public_bytes(branch_key).verify(signature, message)
        notice, message, signature = record(new[4])
        assert notice == ["mooseoft.device-replacement.v1", old_head, sha256(new[3]).hexdigest()]
        MLDSA87PublicKey.from_public_bytes(root).verify(signature, message)

        folder = directory / "bundle"
        (folder / "nested").mkdir(parents=True)
        (folder / "nested/sample").write_bytes(bytes(range(256)) * 257)
        (folder / "empty").touch()
        tree = directory / "replacement-tree.moose"
        run_prompted(replacement + ["encrypt", folder, "--out", tree], [(b"Vault passphrase: ", b"test vault")])
        assert new[3] != intro[3]
        check_written_collection(tree, keys, folder, [signed_role(new[3], False)], new[3])

        # Verify both membership encodings inside signed archives.
        message_file = fixtures / "packages/message.txt"
        fresh = directory / "signed.moose"
        run_prompted(cli + ["encrypt", message_file, "--out", fresh], [(b"Vault passphrase: ", b"test vault")])
        # Exercise the reverse direction with a payload emitted by Tink.
        primitive, header, _ = signed_stream(fresh.read_bytes(), keys)
        translated = directory / "tink.moose"
        with translated.open("wb") as target:
            target.write(header)
            with primitive.new_encrypting_stream(target, sha256(header).digest()) as writer:
                writer.write(open_signed(fresh.read_bytes(), keys).read())
        reopened = directory / "reopened"
        run_prompted(cli + ["decrypt", translated, "--out", reopened], [(b"Vault passphrase: ", b"test vault")])
        assert reopened.read_bytes() == message_file.read_bytes()

        for archive, kind in [
            (fixtures / "packages/signed-v1.moose", "mooseoft.file.mlkem1024.v1"),
            (fixtures / "packages/collection-v1.moose", "mooseoft.collection.tar.mlkem1024.v1"),
            (fresh, "mooseoft.file.mlkem1024.v1"),
        ]:
            inner = open_signed(archive.read_bytes(), keys)
            assert inner.read(8) == b"MOOSEPK\x01"
            content = b"".join(iter(lambda: block(inner), b""))
            manifest, message, signature = record(block(inner))
            evidence = block(inner)
            sender_root, sender_key = membership(evidence)
            MLDSA87PublicKey.from_public_bytes(sender_key).verify(signature, message)
            assert manifest[0] == kind and manifest[2] == fingerprint(sender_root)
            assert manifest[3] == sha256(sender_key).hexdigest()
            assert manifest[4] == sha256(evidence).hexdigest()
            assert any(a[0] == vector["fingerprint"] and not a[4] for a in manifest[5])
            daily, recovery = record(evidence)[0][2:]
            assert manifest[5] == [[fingerprint(sender_root), sha256(evidence).hexdigest(),
                                    sha256(daily).hexdigest(), sha256(recovery).hexdigest(), False]]
            assert manifest[7:] == [len(content), sha256(content).hexdigest()]
            assert not inner.read()
            if kind == "mooseoft.file.mlkem1024.v1":
                assert content == (fixtures / "packages/message.txt").read_bytes()

        check_company_recovery(binary, directory, card, vector, keys, message_file)


if __name__ == "__main__":
    main()
