"""Offline checks for #174 design decisions. Only synthetic keys, files and clocks."""
from base64 import b32encode
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

from read_vectors import ROOT, MAX_FILE
from input_profile import Scan, admit_frame, check_file, check_handle, PROFILE


class InputRules(unittest.TestCase):
    def test_revision(self):
        table = (ROOT / "testdata/guest/inputs-v1.json").read_bytes()
        spec = (ROOT / "docs/formats/guest-inputs-v1.md").read_bytes()
        self.assertEqual(sha256(table).hexdigest(), "4b36f5c84775f53e58c8592b25a4173a468dd7039c008160e51b45d73c466551")
        self.assertEqual(sha256(spec).hexdigest(), "31276df3ba2ee0e003b21b46217cba483d21495ced11a5126cb27624371b9ad0")
        wire = (ROOT / "docs/formats/guest-v1.md").read_bytes()
        self.assertEqual(PROFILE["wire_spec_sha256"], sha256(wire).hexdigest())
        self.assertEqual(PROFILE["format"], "mooseoft.guest-inputs.v1.1")
        # Each candidate 1 source is a sequence of counting bytes starting at zero.
        index = json.loads((ROOT / "testdata/packages/guest-v1/vectors.json").read_bytes())
        for case in index["cases"]:
            data = BytesIO(bytes(range(min(5, case["content_length"]))))
            self.assertEqual(check_file(case["name"], data), "allow")

    def test_frame_limits(self):
        for width, height, valid in PROFILE["frames"]:
            self.assertEqual(admit_frame(width, height, width * height * 4), valid)
        for size in (0, 3_686_399, 3_686_401):
            self.assertFalse(admit_frame(1280, 720, size))
        self.assertFalse(admit_frame(640, 480.0, 1_228_800))
        self.assertFalse(admit_frame(640, 480, 1_228_800, offset=4))
        for decoder, buffers, allowed in ((24 << 20, 8 << 20, True),
                                          ((24 << 20) + 1, 4, False),
                                          (0, (8 << 20) + 1, False)):
            self.assertEqual(admit_frame(1, 1, 4, decoder=decoder, buffers=buffers), allowed)

    def test_one_frame_and_deadlines(self):
        scan = Scan()
        first = scan.start(0)
        self.assertIsNotNone(first)
        self.assertFalse(scan.start(1))
        self.assertEqual(scan.result(first, 30, []), "next")
        self.assertFalse(scan.start(199))
        second = scan.start(200)
        self.assertIsNotNone(second)
        self.assertEqual(scan.result(first, 220, []), "stale")
        self.assertEqual(scan.result(second, 400, []), "stop")
        self.assertFalse(scan.start(401))
        scan = Scan()
        self.assertEqual(scan.result(scan.start(29_999), 30_000, []), "stop")
        self.assertFalse(Scan().start(30_000))
        scan = Scan()
        for i in range(150):
            token = scan.start(200 * i)
            self.assertIsNotNone(token)
            self.assertEqual(scan.result(token, 200 * i + 1, []), "next" if i < 149 else "stop")

    def test_only_one_complete_grouped_result(self):
        secret = bytes(range(32))
        symbols = b32encode(secret + sha256(b"Mooseoft guest v1 text" + secret).digest()[:3])
        payload = b"MG1-" + b"-".join(symbols[i:i+4] for i in range(0, 56, 4))
        for results, split, decision in (
                ([payload], False, "verify"), ([payload], True, "stop"),
                ([payload, payload], False, "stop"), ([payload, b"other"], False, "stop"),
                ([payload[:-1]], False, "stop"), ([payload + b"\0"], False, "stop"),
                ([b"MG1-" + symbols], False, "stop"), ([b"https://example.invalid"], False, "stop"),
                ([payload.lower()], False, "stop")):
            scan = Scan()
            token = scan.start(0)
            self.assertEqual(scan.result(token, 199, results, structured=split), decision)
            self.assertEqual(scan.result(token, 199, [payload]), "stale")
        scan = Scan()
        old = scan.start(0)
        scan.cancel()
        self.assertEqual(scan.result(old, 20, [payload]), "stale")
        scan = Scan()
        current = scan.start(0)
        self.assertEqual(scan.result(old, 20, [payload]), "stale")
        self.assertEqual(scan.result(current, 200, [payload]), "stop")
        scan = Scan()
        self.assertEqual(scan.result(scan.start(0), 10, [], error=True), "stop")
        scan = Scan()
        for i in range(149):
            token = scan.start(200 * i)
            self.assertEqual(scan.result(token, i * 200 + 1, []), "next")
        self.assertEqual(scan.result(scan.start(29_800), 29_999, [payload]), "verify")

    def test_portable_and_sender_checks(self):
        class ShortReads(BytesIO):
            def read(self, n):
                return super().read(min(n, 1))

        for source, signed, prefix, decision in PROFILE["files"]:
            with self.subTest(source=source, signed=signed):
                data = ShortReads(bytes.fromhex(prefix))
                self.assertEqual(check_file(signed, data, source), decision)
                data.seek(0)
                reader = "allow" if decision == "source" else decision
                self.assertEqual(check_file(signed, data), reader)
        for suffix in PROFILE["blocked_suffixes"]:
            self.assertEqual(check_file("a." + suffix.upper(), BytesIO()), "portable")
        for marker in PROFILE["blocked_prefix_hex"]:
            data = ShortReads(bytes.fromhex(marker) + bytes(10))
            self.assertEqual(check_file("page.pdf", data), "portable")
            self.assertLessEqual(data.tell(), 5)
            self.assertEqual(check_file("page.pdf", BytesIO(bytes.fromhex(marker)[:-1])), "allow")

    def test_platform_metadata(self):
        for os_name in ("macos", "linux"):
            for mode in (0o001, 0o010, 0o100, 0o755, None):
                self.assertFalse(check_handle(os_name, mode=mode))
            self.assertTrue(check_handle(os_name, mode=0o600))
            self.assertFalse(check_handle(os_name, mode=0o600, regular=False))
        self.assertTrue(check_handle("windows", attributes=0x80))
        self.assertFalse(check_handle("windows", attributes=0x400))
        self.assertFalse(check_handle("windows", attributes=0x80, unnamed=False))
        self.assertFalse(check_handle("windows", attributes=0x80, regular=False))
        self.assertFalse(check_handle("windows"))
        self.assertFalse(check_handle("unknown"))

    def test_pinned_length(self):
        for size in (0, MAX_FILE):
            self.assertTrue(check_handle("linux", mode=0o600, lengths=(size, size, size)))
        for lengths in [(9, 8, 9), (8, 9, 8), (9, 9, 10), (MAX_FILE + 1,) * 3]:
            self.assertFalse(check_handle("linux", mode=0o600, lengths=lengths))

    @unittest.skipUnless(os.name == "posix", "POSIX file descriptor")
    def test_mode_change_on_original_handle(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "document.pdf"
            platform = "macos" if sys.platform == "darwin" else "linux"
            with path.open("xb") as file:
                os.fchmod(file.fileno(), 0o600)
                self.assertTrue(check_handle(platform, mode=os.fstat(file.fileno()).st_mode))
                path.rename(path.with_suffix(".old"))
                path.touch(mode=0o600)
                os.fchmod(file.fileno(), 0o700)
                self.assertFalse(check_handle(platform, mode=os.fstat(file.fileno()).st_mode))


if __name__ == "__main__":
    unittest.main()
