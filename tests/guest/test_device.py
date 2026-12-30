"""Local checks for the opt-in device fixture server. No phone or SDK needed."""

from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
import unittest

import verify


class DeviceTest(unittest.TestCase):
    def test_rss_includes_new_browser_children_but_not_unrelated_processes(self):
        # pid, parent pid, RSS in KiB. The newest subprocess precedes its parent.
        rows = b"44 43 1024\n42 41 2048\n41 1 512\n43 41 1024\n99 1 4096\n"
        self.assertEqual(verify.browser_rss(rows, 41, {42}), (2, 4.5, 4))
        with self.assertRaises(ValueError):
            verify.browser_rss(rows, 41, {42, 99})
        with self.assertRaises(ValueError):
            verify.browser_rss(rows, 40, {42})

    def test_device_server_is_read_only_and_confined_to_test_assets(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "worker.js").write_bytes(b"synthetic worker")
            (root / "unrelated.txt").write_bytes(b"unrelated")
            with verify.device_server(root, "127.0.0.1") as server:
                thread = Thread(target=server.serve_forever)
                thread.start()
                self.addCleanup(thread.join)
                self.addCleanup(server.shutdown)

                def request(path, method="GET"):
                    client = HTTPConnection(*server.server_address, timeout=3)
                    try:
                        client.request(method, path)
                        result = client.getresponse()
                        return result.status, result.headers, result.read()
                    finally:
                        client.close()

                prefix = server.prefix
                self.assertNotEqual(prefix, "/")
                status, headers, body = request(prefix)
                self.assertEqual(status, 200)
                self.assertEqual(headers["Cache-Control"], "no-store")
                self.assertEqual(headers["Referrer-Policy"], "no-referrer")
                self.assertIn(b"samples.html", body)
                self.assertNotIn(b"CASES", body)
                self.assertEqual(request(prefix + "worker.js")[2], b"synthetic worker")
                self.assertEqual(request(prefix + "samples.html")[0], 200)
                for path in ("/", "/worker.js", prefix + "unrelated.txt", prefix + "../worker.js",
                             prefix + "%2e%2e/worker.js", prefix + "worker.js?query"):
                    self.assertEqual(request(path)[0], 404, path)
                self.assertEqual(request(prefix, "POST")[0], 501)

    def test_public_and_wildcard_binds_are_rejected(self):
        for address in ("0.0.0.0", "224.0.0.1", "8.8.8.8", "::", "example.org"):
            with self.assertRaises(ValueError):
                verify.device_server(Path("."), address)


if __name__ == "__main__":
    unittest.main()
