"""Offline regression tests for the two cargo-vet stores and the upstream monitor."""
import copy
from datetime import date
from pathlib import Path
from tempfile import TemporaryDirectory
import tomllib
import unittest
from unittest.mock import patch

import dependency_reviews as policy
import audit_sources as peers
import ai_dependency_reviews as brief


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

    def test_routine_deferral_needs_only_an_owner_and_reason(self):
        def routine(notes):
            return {"colors": [{"version": "1", "notes": notes}]}
        notes = 'reviewer = "example"\nreason = "Terminal color helper, peer audit pending."'
        self.assertEqual(self.check(routine(notes)), [])
        for bad in (notes.splitlines()[0], notes.splitlines()[1], notes + "\nexpires = 2026-12-17",
                    notes + "\nexpires = 2028-01-01", notes + "\nexpire = 2027-01-01"):
            self.assertTrue(self.check(routine(bad), routine(bad)))

    def test_high_risk_includes_build_targets_and_sensitive_boundaries(self):
        packages = [{"name": name, "version": "1", "targets": [{"kind": [kind]}]}
                    for name, kind in (("generator", "custom-build"), ("derive", "proc-macro"),
                                       ("colors", "lib"))]
        build = policy.build_tools(packages)
        self.assertEqual(build, {("generator", "1"), ("derive", "1")})
        for name in ("rand", "aws-lc-sys", "keyring", "tar", "cap-std", "cc", "generator", "derive"):
            with self.subTest(name=name):
                current = {name: [{"version": "1", "notes": NOTES.split("expires")[0]}]}
                self.assertTrue(policy.check_exemptions({}, current, TODAY, build))
                self.assertTrue(policy.check_exemptions(current, current, TODAY, build))
                current[name][0]["notes"] = NOTES
                self.assertEqual(policy.check_exemptions({}, current, TODAY, build), [])

    def test_build_risk_is_specific_to_the_executing_version(self):
        packages = [{"name": "helper", "version": version, "targets": [{"kind": [kind]}]}
                    for version, kind in (("1", "lib"), ("2", "custom-build"))]
        tools = policy.build_tools(packages)
        def errors(version):
            current = {"helper": [{"version": version, "notes": NOTES.split("mitigation")[0]}]}
            return policy.check_exemptions({}, current, TODAY, tools)
        self.assertEqual(errors("1"), [])
        self.assertTrue(errors("2"))

    def test_high_risk_deadline_boundaries(self):
        def changed(deadline):
            return {"tar": [{"version": "1", "notes": NOTES.replace("2027-01-15", deadline)}]}
        self.assertEqual(self.check(changed("2026-12-18")), [])
        self.assertEqual(self.check(changed("2027-03-17")), [])
        self.assertTrue(self.check(changed("2027-03-18")))

    def test_ai_assistance_preserves_responsibility_and_records_evidence(self):
        def change(extra):
            return {"rand": [{"version": "2", "notes": NOTES + extra}]}
        ai = 'method = "ai-assisted"\nmodel = "Example 1"\nevidence = "Inspected OS RNG path."'
        self.assertEqual(self.check(change(ai)), [])
        for bad in ('method = "ai-assisted"', 'method = "auto-approved"',
                    ai.replace("Example 1", ""), ai.replace("Inspected OS RNG path.", "")):
            self.assertTrue(self.check(change(bad)))


class CriticalReviews(unittest.TestCase):
    def test_local_zbus_review_is_bound_to_the_resolved_source(self):
        with TemporaryDirectory() as work:
            root = Path(work).resolve()
            crate = root / "compat/zbus"
            crate.mkdir(parents=True)
            manifest = crate / "Cargo.toml"
            manifest.write_bytes(b"[package]\n")
            source = crate / "src/lib.rs"
            source.parent.mkdir()
            source.write_bytes(b"pub fn run() {}")
            local = {"name": "zbus", "version": "5.19.0+mooseoft.1"}
            registry = {"name": "zbus", "version": "6.9.0", "source": "registry", "checksum": "a" * 64}
            before = {"package": [local, registry]}
            resolved = local | {"source": None, "manifest_path": str(manifest)}

            def bound():
                lock = copy.deepcopy(before)
                policy.bind_zbus_patch(lock, [resolved], root)
                self.assertEqual(lock["package"][1], registry)
                return lock

            original = bound()
            record = original["package"][0] | {"reviewer": "example", "reviewed": TODAY,
                                               "scope": "Header parsing", "evidence": "Regression tests"}
            self.assertTrue(policy.check_critical(before, original, [], TODAY))
            self.assertEqual(policy.check_critical(before, original, [record], TODAY), [])
            source.write_bytes(b"pub fn run() { panic!() }")
            self.assertTrue(policy.check_critical(before, bound(), [record], TODAY))
            source.write_bytes(b"pub fn run() {}")
            source.rename(crate / "other.rs")
            self.assertTrue(policy.check_critical(before, bound(), [record], TODAY))
            resolved["manifest_path"] = str(root / "elsewhere/Cargo.toml")
            with self.assertRaises(ValueError):
                bound()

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
        ai = record | {"method": "ai-assisted", "model": "Example 1"}
        self.assertEqual(check(old, new, [ai], TODAY), [])
        for change in ({"model": ""}, {"reviewer": ""}, {"method": "draft"}, {"evidence": ""}):
            self.assertTrue(check(old, new, [ai | change], TODAY))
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


class ReviewBrief(unittest.TestCase):
    def test_compares_both_releases_and_includes_transitive_changes(self):
        old = {"package": [{"name": "rand", "version": "1", "checksum": "a" * 64}]}
        new = {"package": [{"name": "rand", "version": "2", "checksum": "b" * 64},
                           {"name": "colors", "version": "1", "checksum": "c" * 64,
                            "source": "do not echo this URL"}]}
        changes = brief.changes(old, new)
        self.assertEqual(changes["added"], [
            {"name": "colors", "version": "1", "checksum": "c" * 64}, new["package"][0],
        ])
        self.assertEqual(changes["removed"], old["package"])
        self.assertEqual(changes["critical_reviews"], [new["package"][0]])

    def test_locked_versions_and_direct_switch_without_new_artifact(self):
        crates = [{"name": "rand", "version": v, "checksum": v * 64} for v in ("1", "2")]
        def graph(v):
            app = {"name": "app", "version": "1", "dependencies": ["rand " + v]}
            return {"package": crates + [app]}
        changes = brief.changes(graph("1"), graph("2"))
        self.assertEqual(changes["added"], [])
        self.assertEqual(changes["critical_reviews"], [crates[1]])
        self.assertEqual(brief.changes(graph("1"), graph("1"), "rand")["locked"], crates)

    @patch("ai_dependency_reviews.read_toml")
    def test_reads_both_committed_graphs(self, read):
        read.return_value = {"package": []}
        data = brief.inventory("base", "head", None)
        self.assertEqual((data["base"], data["head"]), ("base", "head"))
        self.assertEqual(set(data["workspaces"]), {"Cargo.lock", "fuzz/Cargo.lock"})
        self.assertEqual(read.call_count, 4)
        for lock in data["workspaces"]:
            read.assert_any_call(Path(lock), "head")
            read.assert_any_call(Path(lock), "base")


class PeerReviews(unittest.TestCase):
    def test_new_sources_are_pinned_to_their_own_files_without_delegation(self):
        for folder in ("supply-chain", "fuzz/supply-chain"):
            store = Path(folder)
            imports = policy.read_toml(store / "config.toml")["imports"]
            self.assertEqual(set(peers.pins(imports)), {"bytecode-alliance", "google", "mozilla", "zcash"})
            for name in ("bytecode-alliance", "zcash"):
                url = imports[name]["url"]
                self.assertIn("/supply-chain/audits.toml", url)
                for change in ({"url": url.replace("/supply-chain/", "/")},
                               {"url": url.replace(peers.pins(imports)[name], "main")},
                               {"url": url, "criteria-map": {"custom": "safe-to-deploy"}}):
                    with self.assertRaises(ValueError):
                        peers.pins(imports | {name: change})
                lock = policy.read_toml(store / "imports.lock")
                self.assertTrue(lock["audits"][name]["audits"])
                for key in ("trusted", "wildcard-audits"):
                    with self.assertRaises(ValueError):
                        lock["audits"][name] = {key: {"crate": [{}]}}
                        peers.check_publishers(store, lock, {})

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
                    "audits": {peer: {} for peer in peers.SOURCES} | {"mozilla": mozilla}}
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
