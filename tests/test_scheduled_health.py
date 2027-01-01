"""Offline checks for the scheduled job monitor."""

import io
import os
import unittest
from contextlib import redirect_stdout
from datetime import datetime, timezone
from unittest.mock import patch

import scheduled_health as health


def timestamp(seconds):
    return datetime.fromtimestamp(seconds, timezone.utc).isoformat()


def run(number, start, event="schedule", conclusion="success", branch="main"):
    return dict(id=number, head_sha=f"{number:040x}", created_at=timestamp(start),
                event=event, conclusion=conclusion, head_branch=branch)


class ScheduleTests(unittest.TestCase):
    def setUp(self):
        self.now = 20 * health.DAY
        self.job = health.Check("security.yml", "RustSec advisories", 1)
        self.good = health.Result(self.now - 10, "success", 101, "a" * 40)

    def test_failure_then_successful_rerun(self):
        failed = self.good._replace(conclusion="failure")
        self.assertEqual(self.job.status(failed, self.now, 0), "failed")
        self.assertEqual(self.job.status(self.good, self.now, 0), "ok")
        self.assertEqual(self.job.status(failed._replace(conclusion="cancelled"), self.now, 0), "failed")

    def test_missing_late_and_stuck_runs(self):
        self.assertEqual(self.job.status(None, self.now, self.now), "starting")
        self.assertEqual(self.job.status(None, self.now, 0), "overdue")
        late = self.good._replace(start=self.now - 2 * health.DAY - 1)
        self.assertEqual(self.job.status(late, self.now, 0), "overdue")
        self.assertEqual(self.job.status(late._replace(conclusion="failure"), self.now, 0), "failed and overdue")
        waiting = self.good._replace(conclusion=None)
        self.assertEqual(self.job.status(waiting, self.now, 0), "running")
        self.assertEqual(self.job.status(waiting, self.now + 7200, 0), "overdue")

    def test_weekly_success_before_daily_rollout(self):
        old = self.good._replace(start=self.now - 3 * health.DAY)
        rollout = self.now - 3600
        self.assertEqual(self.job.status(old, self.now, rollout), "starting")
        self.assertEqual(self.job.status(old, rollout + 2 * health.DAY + 1, rollout), "overdue")
        for state in ("failure", "cancelled"):
            self.assertEqual(self.job.status(old._replace(conclusion=state), self.now, rollout),
                             "failed and overdue")
        stuck = old._replace(conclusion=None)
        self.assertEqual(self.job.status(stuck, self.now, rollout), "overdue")

    @patch("scheduled_health.api")
    def test_daily_run_does_not_hide_a_failed_weekly_scan(self, api):
        api.side_effect = [
            {"workflow_runs": [run(103, self.now), run(102, self.now - health.DAY, conclusion="failure"),
                               run(101, self.now - 2 * health.DAY)]},
            {"jobs": [dict(name="RustSec advisories", conclusion="success"),
                      dict(name="CodeQL (Rust)", conclusion="skipped")]},
            {"jobs": [dict(name="RustSec advisories", conclusion="failure"),
                      dict(name="CodeQL (Rust)", conclusion="failure",
                           completed_at=timestamp(self.now - 600))]},
            {"workflow_runs": []},
        ]
        weekly = health.Check("security.yml", "CodeQL (Rust)", 7)
        results = health.recent("security.yml", [self.job, weekly], self.now)
        self.assertEqual(results[self.job].run, 103)
        self.assertEqual(results[weekly].run, 102)
        self.assertIn("event=schedule", api.call_args_list[0].args[0])
        self.assertIn("branch=main", api.call_args_list[0].args[0])

    def monitor(self, responses, checks):
        output = io.StringIO()
        with patch.dict(os.environ, GITHUB_REPOSITORY="ricn/encrypter"), \
                patch("scheduled_health.subprocess.check_output", return_value=b"0"), \
                patch("scheduled_health.time.time", return_value=self.now), \
                patch("scheduled_health.checks", return_value=checks), \
                patch("scheduled_health.api", side_effect=responses) as api, \
                redirect_stdout(output):
            code = health.main()
        return code, output.getvalue(), [call.args[0] for call in api.call_args_list]

    def test_successful_manual_run_on_main_clears_a_scheduled_failure(self):
        mutations = health.Check("mutation-tests.yml", "mutations", 7)
        manual = run(102, self.now - 60, "workflow_dispatch")
        code, output, paths = self.monitor([
            {"workflow_runs": [run(101, self.now - health.DAY, conclusion="failure")]},
            {"jobs": [dict(name="mutations", conclusion="failure", completed_at=timestamp(self.now - 600))]},
            {"workflow_runs": [manual]},
            {"jobs": [dict(name="mutations", conclusion="success")]},
        ], [mutations])
        self.assertEqual(code, 0, output)
        self.assertIn("ok mutations " + manual["head_sha"], output)
        self.assertIn("/runs/102", output)
        self.assertIn("workflows/mutation-tests.yml/runs?", paths[2])
        self.assertIn("event=workflow_dispatch", paths[2])
        self.assertIn("branch=main", paths[2])
        self.assertEqual(paths[3], "runs/102/jobs?filter=latest")

    def test_only_a_later_successful_dispatch_on_main_counts(self):
        failed_at = self.now - 600
        for manual in (
            run(102, failed_at - 1, "workflow_dispatch"),
            run(102, failed_at, "workflow_dispatch"),
            run(102, self.now, "workflow_dispatch", branch="feature"),
            run(102, self.now, "pull_request"),
            run(102, self.now, "push"),
            run(102, self.now, "workflow_dispatch", conclusion="failure"),
            run(102, self.now, "workflow_dispatch", conclusion="cancelled"),
            run(102, self.now, "workflow_dispatch", conclusion=None),
        ):
            with self.subTest(manual=manual):
                code, output, _ = self.monitor([
                    {"workflow_runs": [run(101, self.now - health.DAY, conclusion="failure")]},
                    {"jobs": [dict(name=self.job.name, conclusion="failure", completed_at=timestamp(failed_at))]},
                    {"workflow_runs": [manual]},
                    {"jobs": [dict(name=self.job.name, conclusion="success")]},
                ], [self.job])
                self.assertEqual(code, 1)
                self.assertIn("failed RustSec", output)
                self.assertIn("/runs/101", output)

    def test_manual_success_only_clears_the_matching_job(self):
        weekly = health.Check("security.yml", "CodeQL (Rust)", 7)
        failed_at = timestamp(self.now - 600)
        for conclusion in ("skipped", "failure", "cancelled", None):
            with self.subTest(conclusion=conclusion):
                code, output, _ = self.monitor([
                    {"workflow_runs": [run(101, self.now - health.DAY, conclusion="failure")]},
                    {"jobs": [dict(name=self.job.name, conclusion="cancelled", completed_at=failed_at),
                              dict(name=weekly.name, conclusion="failure", completed_at=failed_at)]},
                    {"workflow_runs": [run(102, self.now, "workflow_dispatch")]},
                    {"jobs": [dict(name=self.job.name, conclusion="success"),
                              dict(name=weekly.name, conclusion=conclusion)]},
                ], [self.job, weekly])
                self.assertEqual(code, 1)
                self.assertIn("ok RustSec", output)
                self.assertIn("failed CodeQL (Rust)", output)

    def test_newer_scheduled_failure_takes_precedence_for_its_job(self):
        weekly = health.Check("security.yml", "CodeQL (Rust)", 7)
        code, output, _ = self.monitor([
            {"workflow_runs": [run(103, self.now - 600, conclusion="failure"),
                               run(101, self.now - health.DAY, conclusion="failure")]},
            {"jobs": [dict(name=self.job.name, conclusion="failure", completed_at=timestamp(self.now - 60)),
                      dict(name=weekly.name, conclusion="skipped")]},
            {"jobs": [dict(name=weekly.name, conclusion="failure", completed_at=timestamp(self.now - 3600))]},
            {"workflow_runs": [run(102, self.now - 1800, "workflow_dispatch")]},
            {"jobs": [dict(name=self.job.name, conclusion="success"),
                      dict(name=weekly.name, conclusion="success")]},
        ], [self.job, weekly])
        self.assertEqual(code, 1)
        self.assertIn("failed RustSec", output)
        self.assertIn("ok CodeQL (Rust)", output)

    def test_manual_runs_never_extend_the_schedule(self):
        for age, conclusion, expected in (
            (60, "success", "ok"),
            (60, None, "running"),
            (7201, None, "overdue"),
            (2 * health.DAY + 1, "failure", "failed and overdue"),
            (2 * health.DAY + 1, "success", "overdue"),
        ):
            with self.subTest(age=age, conclusion=conclusion):
                code, output, paths = self.monitor([
                    {"workflow_runs": [run(101, self.now - age, conclusion=conclusion)]},
                    {"jobs": [dict(name=self.job.name, conclusion=conclusion)]},
                ], [self.job])
                self.assertEqual(code, int("overdue" in expected))
                self.assertIn(expected + " RustSec", output)
                self.assertEqual(len(paths), 2)
        code, output, paths = self.monitor([{"workflow_runs": []}], [self.job])
        self.assertEqual(code, 1)
        self.assertIn("overdue RustSec", output)
        self.assertEqual(len(paths), 1)

    def test_rerun_of_an_older_schedule_gets_its_own_pending_limit(self):
        keychain = health.Check("native-recovery.yml", "macOS Keychain", 7)
        for age, waiting, expected in (
            (health.DAY, 60, "running"),
            (health.DAY, 7201, "overdue"),
            # Repeated reruns cannot hide a missed weekly schedule.
            (8 * health.DAY + 1, 60, "overdue"),
        ):
            with self.subTest(age=age, waiting=waiting):
                rerun = run(101, self.now - age, conclusion=None)
                rerun["run_started_at"] = timestamp(self.now - waiting)
                code, output, _ = self.monitor([
                    {"workflow_runs": [rerun]},
                    {"jobs": [dict(name=keychain.name, conclusion=None)]},
                ], [keychain])
                self.assertEqual(code, int(expected == "overdue"))
                self.assertIn(expected + " macOS Keychain", output)

    def test_missing_runner_is_reported_and_still_fails(self):
        keychain = health.Check("native-recovery.yml", "macOS Keychain", 7)
        for conclusion, runner, steps, missing in (
            ("cancelled", 0, [], True),
            ("cancelled", 7, [dict(name="Set up job")], False),
            ("failure", 7, [dict(name="Set up job")], False),
            ("failure", 0, [], False),
        ):
            with self.subTest(conclusion=conclusion, runner=runner):
                code, output, _ = self.monitor([
                    {"workflow_runs": [run(101, self.now - health.DAY, conclusion="failure")]},
                    {"jobs": [dict(name=keychain.name, conclusion=conclusion, runner_id=runner, steps=steps,
                                   completed_at=timestamp(self.now - 600))]},
                    {"workflow_runs": []},
                ], [keychain])
                self.assertEqual(code, 1)
                self.assertIn("failed macOS Keychain", output)
                self.assertEqual(output.endswith("/runs/101 (no runner assigned)\n"), missing)

    def test_schedule_and_dispatch_lookup_errors_fail_privately(self):
        error = ValueError("private diagnostic")
        for responses in ([error], [
            {"workflow_runs": [run(101, self.now - health.DAY, conclusion="failure")]},
            {"jobs": [dict(name=self.job.name, conclusion="failure", completed_at=timestamp(self.now - 600))]},
            error,
        ]):
            code, output, _ = self.monitor(responses, [self.job])
            self.assertEqual(code, 1)
            self.assertEqual(output, "Cannot verify security.yml\n")

    def test_dependency_reviews_are_monitored_weekly(self):
        self.assertIn(health.Check("dependency-reviews.yml", "Dependency reviews", 7), health.checks())

    def test_both_native_recovery_jobs_are_monitored_weekly(self):
        native = [check for check in health.checks() if check.workflow == "native-recovery.yml"]
        self.assertCountEqual(native, [
            health.Check("native-recovery.yml", "macOS Keychain", 7),
            health.Check("native-recovery.yml", "Windows DPAPI", 7),
        ])

    def test_notice_uses_only_allowed_metadata(self):
        message = health.notice("ricn/encrypter", self.job, self.good)
        self.assertEqual(message, "RustSec advisories " + "a" * 40 +
                         " https://github.com/ricn/encrypter/actions/runs/101")
        self.assertIn("/actions/workflows/security.yml", health.notice("ricn/encrypter", self.job, None))


if __name__ == "__main__":
    unittest.main()
