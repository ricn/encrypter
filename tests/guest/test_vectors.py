"""Exercise the fixed guest-v1 answers, a fresh exchange and legacy dispatch."""
import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import sys
import tempfile

import read_vectors as reader
import write_vectors as writer
from read_vectors import expect_refusal
from tink import streaming_aead

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
from review_terminal import run_prompted

CORPUS = ROOT / "testdata/packages/guest-v1"
INDEX_SHA256 = "a217b9010064aecd095b6d49e8385715b4bd27b81eaff02aa75d5ab5c32f36fa"


def check_mutations(index):
    case = next(c for c in index["cases"] if c["id"] == "retained-sender")
    wire = (CORPUS / "retained-sender.mguest").read_bytes()
    header, slots, stream = reader.read_header(wire)
    credential = reader.seed(bytes.fromhex(index["salt"]), "guest/retained-sender")
    secret, _ = reader.open_guest(header, credential)
    for data in ((CORPUS.parent / "signed-v1.moose").read_bytes(), wire[:6], wire[1:],
                 wire[:7] + b"\x02" + wire[8:], wire[:8] + b"\x02" + wire[9:],
                 wire[:9] + b"\x01" + wire[10:], header[:86] + slots[0] * 2 + stream,
                 wire.ljust(reader.MAX_WIRE + 1, b"\0")):
        expect_refusal("structure", reader.read_header, data)
    # Even a guest must reject an invalid point in an unused native slot.
    point = 86 + 1713 + 1568
    expect_refusal("encoding", reader.read_header, wire[:point] + bytes(97) + wire[point + 97:])
    expect_refusal("unwrap", reader.open_guest, header[:10] + bytes(16) + header[26:], credential)
    expect_refusal("integrity", reader.decrypt_stream, header[:86] + slots[1] + slots[0], stream, secret)
    for bad in (stream[:-1], stream + b"\0", stream[:-1] + bytes([stream[-1] ^ 1])):
        expect_refusal("integrity", reader.decrypt_stream, header, bad, secret)

    # Isolate the signed records from stream authentication and the fixture hashes.
    inner = reader.decrypt_stream(header, stream, secret)
    for end in (len(inner), len(inner) - (CORPUS / "sender.cose").stat().st_size - 4):
        altered = inner[:end - 1] + bytes([inner[end - 1] ^ 1]) + inner[end:]
        expect_refusal("signature", reader.verify_inner, altered, case, index["memberships"]["sender"])
    expect_refusal("record", reader.item, BytesIO(b"\x81" * 4 + b"\0"))
    expect_refusal("structure", reader.block, BytesIO((65537).to_bytes(4, "big") + bytes(65537)))
    for name in ("../sample", "LPT1.txt", "foo.", "a" * 256, "a\u202eb"):
        expect_refusal("manifest", reader.check_basename, name)


def check_legacy(binary, directory):
    # Test the signed-only build or a pre-guest release with the correct
    # paper credential and a misleading .moose extension.
    source = directory / "renamed.moose"
    source.write_bytes((CORPUS / "retained-sender.mguest").read_bytes())
    words = json.loads((ROOT / "testdata/identity/recovery-v1.json").read_bytes())["mnemonic"]
    target = directory / "rejected"
    for destination in (target, "-"):
        command = [binary, "--home", directory / "empty", "decrypt", source, "--recovery",
                   "--review", "--out", destination]
        with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
            run_prompted(command, [(b"24 English recovery words: ", words.encode())],
                         1, stdout=output, stderr=errors)
            errors.seek(0)
            assert b"expected a signed Mooseoft envelope" in errors.read()
            output.seek(0)
            assert not output.read(1) and not target.exists()


def check(binary):
    index = (CORPUS / "vectors.json").read_bytes()
    assert sha256(index).hexdigest() == INDEX_SHA256, "guest-v1 candidate index changed"
    for module, digest in (
        (reader, "ec10b7a368e55df75c6b1b31f7db0ce2adfb2350c0dcdde0847286ac898403b7"),
        (writer, "a3a7d425012632423083b9411c72c2f5a35ac2b087caee90c4663ed4f94ed798"),
    ):
        assert sha256(Path(module.__file__).read_bytes()).hexdigest() == digest, module.__name__
    expected = json.loads(index)
    streaming_aead.register()
    with tempfile.TemporaryDirectory() as tmp:
        replay, fresh = Path(tmp) / "replay", Path(tmp) / "fresh"
        writer.write(replay, replay=True, boundaries=False)
        assert {p.name for p in replay.iterdir()} == {p.name for p in CORPUS.iterdir()}
        for p in replay.iterdir():
            assert p.read_bytes() == (CORPUS / p.name).read_bytes(), p.name
        reader.check(CORPUS)
        check_mutations(expected)
        writer.write(fresh, replay=False, boundaries=True)
        reader.check(fresh)
        generated = json.loads((fresh / "vectors.json").read_bytes())
        assert expected["salt"] != generated["salt"]
        for fixed, new in zip(expected["cases"], generated["cases"]):
            assert fixed["sha256"] != new["sha256"]
            for field in ("id", "expect", "length", "content_sha256", "content_length", "name"):
                assert fixed[field] == new[field], (fixed["id"], field)
        assert any(c["content_length"] == 32 * 1024 * 1024 for c in generated["cases"])
        if binary:
            check_legacy(binary.resolve(), Path(tmp))


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable Python assertions for interop checks")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="also verify legacy CLI refusal")
    check(parser.parse_args().binary)
