"""Offline regression tests for the two cargo-vet stores and the upstream monitor."""
import copy
from datetime import date
from pathlib import Path
import tomllib
import unittest
from unittest.mock import patch

import dependency_reviews as policy
import audit_sources as peers


TODAY = date(2026, 12, 17)
OLD = {"rand": [{"version": "0.10.4", "criteria": "safe-to-deploy"}]}
NOTES = """reviewer = "example"
reason = "Awaiting review of the OS entropy changes."
mitigation = "Limit execution to isolated test workers."
expires = 2027-01-15
"""


class Exemptions(unittest.TestCase):
    def check(self, new, old=OLD):
        return policy.check_exemptions(old, new, TODAY)

    def test_baseline_and_retirement(self):
        self.assertEqual(self.check(OLD), [])
        self.assertEqual(self.check({}), [])
        self.assertTrue(self.check(OLD, {}))

    def test_same_size_swap_and_changed_fields(self):
        for change in ({"version": "0.10.5"}, {"criteria": "safe-to-run"},
                       {"notes": "Pre-existing at 2790bf6, trust me."}):
            self.assertTrue(self.check({"rand": [OLD["rand"][0] | change]}))
        self.assertTrue(self.check({"other": OLD["rand"]}))

    def test_changed_entries_are_reported_without_echoing_notes(self):
        new = {"rand": [{"version": "0.10.5", "notes": NOTES}]}
        self.assertEqual(policy.changed_exemptions(OLD, new), [("rand", "0.10.5")])
        self.assertEqual(policy.changed_exemptions(OLD, {}), [])
        self.assertEqual(policy.changed_exemptions(OLD, OLD), [])

    def test_deadlines_rechecked_after_merge(self):
        for deadline in ("2026-12-17", "2026-12-16", "2028-01-01", "oops"):
            entry = {"rand": [{"version": "1", "notes": NOTES.replace("2027-01-15", deadline)}]}
            self.assertTrue(self.check(entry, entry))

    def test_exception_requires_all_fields(self):
        def changed(notes):
            return {"rand": [{"version": "1", "notes": notes}]}
        self.assertEqual(self.check(changed(NOTES)), [])
        for field in ("reason", "mitigation", "reviewer", "expires"):
            self.assertTrue(self.check(changed(NOTES.replace(field, "different"))))
        self.assertTrue(self.check(changed(NOTES.replace("example", " "))))
        self.assertTrue(self.check({"rand": OLD["rand"] * 2}))


class CriticalReviews(unittest.TestCase):
    def test_review_is_bound_to_exact_artifact_even_with_peer_coverage(self):
        old = {"package": [{"name": "rand", "version": "1", "checksum": "a" * 64}]}
        item = {"name": "rand", "version": "2", "checksum": "b" * 64}
        new = {"package": [item]}
        record = item | {"reviewer": "example", "reviewed": TODAY,
                         "scope": "Examined entropy handling and the new fallible interface.",
                         "evidence": "Replayed the entropy failure test against both releases."}
        check = policy.check_critical
        self.assertEqual(check(old, old, [], TODAY), [])
        self.assertTrue(check(old, new, [], TODAY))
        self.assertEqual(check(old, new, [record], TODAY), [])
        for change in ({"checksum": "a" * 64}, {"reviewer": ""}, {"scope": ""},
                       {"evidence": ""}, {"reviewed": date(2028, 1, 1)}):
            self.assertTrue(check(old, new, [record | change], TODAY))
        self.assertTrue(check(new, {"package": [item | {"checksum": "c" * 64}]}, [record], TODAY))

    def test_upgrading_a_direct_dependency_to_an_already_locked_version(self):
        crates = [{"name": "rand", "version": v, "checksum": v * 64} for v in ("1", "2")]
        def graph(v):
            app = {"name": "mooseoft", "version": "0.1.0", "dependencies": ["rand " + v]}
            return {"package": crates + [app]}
        self.assertTrue(policy.check_critical(graph("1"), graph("2"), [], TODAY))


class PeerReviews(unittest.TestCase):
    def test_peer_pins_and_wildcards(self):
        for folder in ("supply-chain", "fuzz/supply-chain"):
            store = Path(folder)
            config = tomllib.loads((store / "config.toml").read_text())
            peers.pins(config["imports"])
            bad = copy.deepcopy(config["imports"])
            bad["mozilla"]["url"] = bad["mozilla"]["url"].rsplit("/", 2)[0] + "/main/audits.toml"
            for change in (bad, {"other": bad["google"]}, {"google": {"criteria-map": {}}}):
                with self.assertRaises(ValueError):
                    peers.pins(config["imports"] | change)
            lock = tomllib.loads((store / "imports.lock").read_text())
            peers.check_publishers(store, lock, {})
            with self.assertRaises(ValueError):
                peers.check_publishers(store, lock, {"trusted": {"rand": [{}]}})

    def test_publisher_changes_require_explicit_decisions(self):
        grant = {"user-id": 1139, "start": "2019-11-06", "end": "2027-04-23",
                 "criteria": "safe-to-deploy"}
        release = {"user-id": 1139, "version": "0.1.26", "when": "2026-10-16"}
        def check(audit, published):
            mozilla = {"wildcard-audits": {"unicode-normalization": [audit]}}
            lock = {"publisher": {"unicode-normalization": [published]},
                    "audits": {"google": {}, "mozilla": mozilla}}
            peers.check_publishers(Path("supply-chain"), lock, {})
        check(grant, release)
        for changed in ({"version": "1.2.3"}, {"user-id": 0}):
            with self.assertRaises(ValueError):
                check(grant, release | changed)
        with self.assertRaises(ValueError):
            check(grant | {"end": "2099-01-01"}, release)

    @patch("builtins.print")
    @patch("audit_sources.fetch")
    def test_frozen_peer_review_and_weekly_alerts(self, fetch, output):
        audit = {"version": "1", "criteria": "safe-to-deploy", "who": "Example"}
        used = {"audits": {"crate": [audit]}}
        store = {"audits": {"google": used}}
        args = ({"google": "a" * 40}, [store], {"crate"})
        fetch.return_value = (b"pinned", used)
        self.assertFalse(peers.verify(*args, False))
        fetch.assert_called_once_with("google", "a" * 40)
        fetch.return_value = (b"pinned", {})
        self.assertTrue(peers.verify(*args, False))
        changed = {"audits": {"crate": [{"violation": ">=1", "criteria": "safe-to-run"}]}}
        fetch.side_effect = [(b"pinned", used), (b"latest", changed)]
        self.assertEqual(len(peers.verify(*args, True)), 2)
        output.assert_called_once()
        self.assertEqual(store["audits"]["google"], used)

    def test_removed_changed_or_weakened_records_and_new_violations(self):
        audit = {"version": "1", "criteria": "safe-to-deploy", "who": "Example"}
        used = {"audits": {"crate": [audit]}}
        extra = audit | {"criteria": ["safe-to-deploy", "other"]}
        self.assertFalse(peers.missing(used, {"audits": {"crate": [extra]}}))
        for current in ({}, {"criteria": "safe-to-run"}, {"who": "Other"}):
            self.assertTrue(peers.missing(used, {"audits": {"crate": [current]}}))
        violation = {"audits": {"crate": [{"violation": ">=1", "criteria": "safe-to-run"}]}}
        self.assertTrue(peers.violations(violation, {"crate"}))
        self.assertFalse(peers.violations(violation, {"other"}))


if __name__ == "__main__":
    unittest.main()
