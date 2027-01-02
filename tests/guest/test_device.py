"""Local checks for the opt-in device probes. No phone or SDK needed."""

from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
import unittest
from unittest.mock import patch

import simulator
import verify


class DeviceTest(unittest.TestCase):
    def test_interruption_requires_the_browser_under_our_own_driver(self):
        from test_destinations import check_process

        rows = b"10 1\n11 10\n12 11\n13 12\n21 1\n22 21\n"
        check_process(rows, 10, 12)
        for pid in (1, 10, 11, 13, 22, 99):
            with self.assertRaises(ValueError):
                check_process(rows, 10, pid)

    def test_download_inspection_rejects_non_prefix_partial_bytes(self):
        from test_destinations import inspect_downloads

        with TemporaryDirectory() as folder:
            path = Path(folder)
            (path / "sample.bin").write_bytes(b"occupied")
            partial = path / "sample.bin.crdownload"
            partial.write_bytes(bytes(range(37)))
            self.assertEqual(inspect_downloads(path), ("preserved", [37]))
            partial.write_bytes(bytes(range(36)) + b"\0")
            with self.assertRaises(AssertionError):
                inspect_downloads(path)

    def test_download_volume_refuses_unmounted_or_nonempty_separate_volume(self):
        from test_destinations import download_volume

        with TemporaryDirectory() as folder:
            path = Path(folder)
            with patch.object(Path, "is_mount", return_value=False):
                with self.assertRaises(ValueError), download_volume(path, 32 << 20, path):
                    self.fail("unexpected unmounted download volume")
            (path / "existing").write_bytes(b"data")
            with patch.object(Path, "is_mount", return_value=True):
                with self.assertRaises(ValueError), download_volume(path, 32 << 20, path):
                    self.fail("unexpected non-empty download volume")

    def test_firefox_capabilities_block_external_network_and_stay_headless(self):
        from test_firefox import firefox_capabilities

        with TemporaryDirectory() as folder:
            caps = firefox_capabilities(Path(folder), binary="/opt/firefox/firefox")
            self.assertEqual(caps["browserName"], "firefox")
            self.assertTrue(caps["acceptInsecureCerts"])
            self.assertEqual(caps["proxy"]["proxyType"], "manual")
            self.assertEqual(caps["proxy"]["httpProxy"], "127.0.0.1:1")
            self.assertEqual(caps["proxy"]["sslProxy"], "127.0.0.1:1")
            self.assertEqual(caps["proxy"]["noProxy"], ["127.0.0.1"])
            opts = caps["moz:firefoxOptions"]
            self.assertIn("-headless", opts["args"])
            self.assertEqual(opts["binary"], "/opt/firefox/firefox")
            self.assertEqual(opts["prefs"]["browser.download.dir"], folder)
            self.assertEqual(opts["prefs"]["browser.download.folderList"], 2)

    def test_space_probe_refuses_an_ordinary_directory_or_large_filesystem(self):
        from limited_volume import low_space

        with TemporaryDirectory() as folder:
            path = Path(folder)
            for mounted, capacity in ((False, 8), (True, 33)):
                with patch.object(Path, "is_mount", return_value=mounted), \
                        patch("limited_volume.disk_usage") as usage:
                    usage.return_value.total = capacity << 20
                    usage.return_value.free = capacity << 20
                    with self.assertRaises(ValueError), low_space(path):
                        self.fail("unexpected disk allocation")
                    self.assertFalse(list(path.iterdir()))

    def test_safari_refuses_any_target_outside_the_booted_ios_simulators(self):
        booted = b'{"devices":{"runtime.iOS-27-0":[{"udid":"sim"}],"runtime.tvOS-27-0":[{"udid":"tv"}]}}'
        with patch("simulator.subprocess.check_output", return_value=booted) as listing, \
                patch("simulator.subprocess.Popen") as driver:
            for other in ("phone", "tv", ""):
                with self.assertRaises(ValueError), simulator.safari(other):
                    self.fail("unexpected driver session")
            listing.assert_called_with(["xcrun", "simctl", "list", "devices", "booted", "-j"])
            driver.assert_not_called()

    def test_simulator_memory_is_scoped_to_the_selected_safari(self):
        # Safari and the WebKit services are siblings under this simulator's launchd.
        rows = b"""11 10 1024 /iOS Simulator/MobileSafari
12 10 1024 /iOS Simulator/com.apple.WebKit.WebContent
13 10 2048 /iOS Simulator/com.apple.WebKit.WebContent
14 10 1024 /iOS Simulator/com.apple.WebKit.Networking
15 10 1024 /iOS Simulator/com.apple.WebKit.GPU
16 10 1024 /iOS Simulator/Other
21 20 8192 /Other/MobileSafari
22 20 8192 /Other/com.apple.WebKit.WebContent
"""
        self.assertEqual(simulator.safari_rss(rows, 11), (3, 6))
        for missing in (12, 17):
            with self.assertRaises(ValueError):
                simulator.safari_rss(rows, missing)
        with self.assertRaises(ValueError):
            simulator.safari_rss(rows.splitlines()[0], 11)

    def test_browser_total_survives_renderer_replacement(self):
        # A renderer can exit between the DevTools query and the ps snapshot.
        rows = b"41 1 512\n43 41 1024\n99 1 4096\n"
        self.assertEqual(verify.browser_rss(rows, 41, {42}), (None, 1.5, 2))
        self.assertEqual(verify.browser_rss(rows, 41, set()), (None, 1.5, 2))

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
                self.assertIn(b"offline.html", body)
                status, _, trial = request(prefix + "offline.html")
                self.assertEqual(status, 200)
                self.assertNotIn(b"<input", trial.lower())
                self.assertNotIn(b"<form", trial.lower())
                self.assertNotIn(b"CASES", body)
                self.assertEqual(request(prefix + "worker.js")[2], b"synthetic worker")
                self.assertEqual(request(prefix + "samples.html")[0], 200)
                for path in ("/", "/worker.js", prefix + "unrelated.txt", prefix + "../worker.js",
                             prefix + "%2e%2e/worker.js", prefix + "worker.js?query"):
                    self.assertEqual(request(path)[0], 404, path)
                self.assertEqual(request(prefix, "POST")[0], 501)

    def test_public_and_wildcard_binds_are_rejected(self):
        with TemporaryDirectory() as folder:
            for address in ("0.0.0.0", "224.0.0.1", "8.8.8.8", "::", "example.org"):
                with self.subTest(address=address), self.assertRaises(ValueError):
                    with verify.device_server(Path(folder), address):
                        self.fail("unexpected public or wildcard listener")
            self.assertEqual(list(Path(folder).iterdir()), [])


if __name__ == "__main__":
    unittest.main()
