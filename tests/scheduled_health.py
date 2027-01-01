"""Check scheduled jobs on main using read-only GitHub Actions metadata."""

import json
import os
import re
from pathlib import Path
import subprocess
import time
from datetime import datetime
from typing import NamedTuple, Optional

DAY = 86400
WORKFLOWS = Path(".github/workflows")


class Result(NamedTuple):
    start: float
    conclusion: Optional[str]
    run: int
    sha: str
    attempt: Optional[float] = None
    unassigned: bool = False


class Check(NamedTuple):
    workflow: str
    name: str
    days: int

    def status(self, result, now, enabled):
        # Allow one extra day for delayed dispatch, but bound a stuck run separately.
        cutoff = now - (self.days + 1) * DAY
        if result is None:
            return "overdue" if enabled < cutoff else "starting"
        if result.conclusion is None:
            # A rerun keeps the original schedule date but waits from its own start.
            pending = now - (result.attempt or result.start)
            return "overdue" if pending > 7200 or result.start < cutoff else "running"
        failed = result.conclusion != "success"
        if result.start < cutoff:
            if not failed and enabled >= cutoff:
                return "starting"
            return "failed and overdue" if failed else "overdue"
        return "failed" if failed else "ok"


def api(path):
    data = subprocess.check_output(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"],
        stderr=subprocess.DEVNULL, timeout=30,
    )
    return json.loads(data)


def timestamp(value):
    return datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp()


def latest_jobs(run):
    return api(f"runs/{int(run['id'])}/jobs?filter=latest")["jobs"]


def never_assigned(job):
    # GitHub cancels a queued job after repeated failures to find a hosted runner.
    return job["conclusion"] == "cancelled" and job.get("runner_id") == 0 and job.get("steps") == []


def successful_dispatches(workflow, failed_at):
    runs = api(f"workflows/{workflow}/runs?event=workflow_dispatch&branch=main&status=success&per_page=14")
    recovered = {}
    for run in runs["workflow_runs"]:
        if (run["event"] != "workflow_dispatch" or run["head_branch"] != "main"
                or run["conclusion"] != "success"):
            continue
        start = timestamp(run["created_at"])
        eligible = {check.name: check for check, end in failed_at.items()
                    if check not in recovered and start > end}
        if not eligible:
            continue
        for job in latest_jobs(run):
            check = eligible.get(job["name"])
            if check and job["conclusion"] == "success":
                recovered[check] = Result(start, "success", int(run["id"]), run["head_sha"])
        if len(recovered) == len(failed_at):
            break
    return recovered


def recent(workflow, checks, now):
    runs = api(f"workflows/{workflow}/runs?event=schedule&branch=main&per_page=14")
    pending = {check.name: check for check in checks}
    results = {}
    failed_at = {}
    for run in runs["workflow_runs"]:
        # A Tuesday RustSec success says nothing about Monday's weekly CodeQL job.
        for job in latest_jobs(run):
            if job["conclusion"] == "skipped":
                continue
            check = pending.pop(job["name"], None)
            if check is None:
                continue
            result = Result(timestamp(run["created_at"]), job["conclusion"], int(run["id"]), run["head_sha"],
                            timestamp(run.get("run_started_at") or run["created_at"]), never_assigned(job))
            results[check] = result
            # Only a failure within the scheduled interval can be cleared.
            if check.status(result, now, 0) == "failed" and job["completed_at"]:
                failed_at[check] = timestamp(job["completed_at"])
        if not pending:
            break
    if failed_at:
        results.update(successful_dispatches(workflow, failed_at))
    return results


def notice(repo, check, result):
    url = f"https://github.com/{repo}/actions"
    if result is None:
        return f"{check.name} {url}/workflows/{check.workflow}"
    reason = " (no runner assigned)" if result.unassigned else ""
    return f"{check.name} {result.sha} {url}/runs/{result.run}{reason}"


def checks():
    yield Check("miri.yml", "miri", 7)
    yield Check("security.yml", "RustSec advisories", 1)
    yield Check("security.yml", "CodeQL (Rust)", 7)
    yield Check("linux-native.yml", "enrollment", 7)
    yield Check("native-recovery.yml", "macOS Keychain", 7)
    yield Check("native-recovery.yml", "Windows DPAPI", 7)
    yield Check("parser-replay.yml", "replay", 7)
    yield Check("format-tests.yml", "formats", 1)
    # These workflows can land independently of this monitor.
    if "actions-codeql:" in (WORKFLOWS / "security.yml").read_text():
        yield Check("security.yml", "CodeQL (Actions)", 7)
    if (WORKFLOWS / "mutation-tests.yml").exists():
        yield Check("mutation-tests.yml", "mutations", 7)
    yield Check("dependency-reviews.yml", "Dependency reviews", 7)


def main():
    now = time.time()
    repo = os.environ["GITHUB_REPOSITORY"]
    watched = list(checks())
    healthy = True
    for workflow in sorted({c.workflow for c in watched}):
        group = [c for c in watched if c.workflow == workflow]
        try:
            results = recent(workflow, group, now)
        except (subprocess.SubprocessError, OSError, ValueError, KeyError):
            print(f"Cannot verify {workflow}")
            healthy = False
            continue
        # A previous success may belong to a slower schedule. Allow the new
        # interval to elapse from the merge that changed the workflow's cron.
        changed = subprocess.check_output([
            "git", "log", "-1", "--first-parent", "--format=%ct",
            "-G", "^[[:space:]]*-[[:space:]]+cron:", "--", WORKFLOWS / workflow,
        ])
        for check in group:
            result = results.get(check)
            enabled = int(changed.strip() or 0)
            if result is None:
                # A new job can arrive after the monitor in an existing workflow.
                # Use its first-parent merge date for the first scheduling window.
                introduced = subprocess.check_output([
                    "git", "log", "-1", "--first-parent", "--format=%ct",
                    "-G", f"(name: {re.escape(check.name)}|^  {re.escape(check.name)}:|^name: Scheduled check health)",
                    "--", WORKFLOWS / workflow, WORKFLOWS / "scheduled-health.yml",
                ])
                enabled = max(enabled, int(introduced.strip() or 0))
            status = check.status(result, now, enabled)
            print(status, notice(repo, check, result))
            if status not in ("ok", "running", "starting"):
                healthy = False
    return 0 if healthy else 1


if __name__ == "__main__":
    raise SystemExit(main())
