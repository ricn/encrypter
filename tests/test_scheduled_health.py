"""Offline checks for the scheduled job monitor."""

import io
import os
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import scheduled_health as health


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
        def run(number):
            return dict(id=number, head_sha="a" * 40, created_at="2026-01-01T00:00:00Z")

        api.side_effect = [
            {"workflow_runs": [run(103), run(102), run(101)]},
            {"jobs": [dict(name="RustSec advisories", conclusion="success"),
                      dict(name="CodeQL (Rust)", conclusion="skipped")]},
            {"jobs": [dict(name="CodeQL (Rust)", conclusion="failure")]},
        ]
        weekly = health.Check("security.yml", "CodeQL (Rust)", 7)
        results = health.recent("security.yml", [self.job, weekly])
        self.assertEqual(results[self.job].run, 103)
        self.assertEqual(results[weekly].run, 102)
        self.assertIn("event=schedule", api.call_args_list[0].args[0])
        self.assertIn("branch=main", api.call_args_list[0].args[0])

    @patch.dict(os.environ, GITHUB_REPOSITORY="ricn/encrypter")
    @patch("scheduled_health.subprocess.check_output", return_value=b"0")
    @patch("scheduled_health.time.time", return_value=20 * health.DAY)
    @patch("scheduled_health.checks")
    @patch("scheduled_health.recent")
    def test_monitor_exit_and_redaction(self, recent, checks, now, history):
        checks.return_value = [self.job]
        recent.side_effect = [
            {self.job: self.good._replace(conclusion="failure")},
            {self.job: self.good},
            {},
            ValueError("private diagnostic"),
        ]
        output = io.StringIO()
        with redirect_stdout(output):
            self.assertEqual([health.main() for _ in range(4)], [1, 0, 1, 1])
        self.assertIn("failed RustSec", output.getvalue())
        self.assertIn("overdue RustSec", output.getvalue())
        self.assertNotIn("private diagnostic", output.getvalue())

    def test_dependency_reviews_are_monitored_weekly(self):
        self.assertIn(health.Check("dependency-reviews.yml", "Dependency reviews", 7), health.checks())

    def test_only_scheduled_native_recovery_jobs_are_monitored(self):
        native = [check for check in health.checks() if check.workflow == "native-recovery.yml"]
        self.assertEqual(native, [health.Check("native-recovery.yml", "Windows DPAPI", 7)])

    def test_notice_uses_only_allowed_metadata(self):
        message = health.notice("ricn/encrypter", self.job, self.good)
        self.assertEqual(message, "RustSec advisories " + "a" * 40 +
                         " https://github.com/ricn/encrypter/actions/runs/101")
        self.assertIn("/actions/workflows/security.yml", health.notice("ricn/encrypter", self.job, None))


if __name__ == "__main__":
    unittest.main()
