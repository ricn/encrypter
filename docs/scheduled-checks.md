# Scheduled security checks

The repository maintainer reviews failures and overdue checks. All times are UTC. Check the latest **scheduled** run and the named job on `main`. A successful manual run can confirm a fix while the schedule remains broken.

| Job | Expected schedule | Run history and manual dispatch |
| --- | --- | --- |
| RustSec advisories | Daily 05:27 | [Security](https://github.com/ricn/encrypter/actions/workflows/security.yml) |
| CodeQL (Rust) and, when installed, CodeQL (Actions) | Monday 05:27 | [Security](https://github.com/ricn/encrypter/actions/workflows/security.yml) |
| replay | Wednesday 03:41 | [Archive parser replay](https://github.com/ricn/encrypter/actions/workflows/parser-replay.yml) |
| formats | Daily 02:13 | [Coverage-guided format tests](https://github.com/ricn/encrypter/actions/workflows/format-tests.yml) |
| mutations, when installed | Saturday 04:23 | [Mutation tests](https://github.com/ricn/encrypter/actions/workflows/mutation-tests.yml) |
| monitor | Every six hours at minute 17 | [Scheduled check health](https://github.com/ricn/encrypter/actions/workflows/scheduled-health.yml) |

After Monday's CodeQL run, [verify the downloadable Rust database](../CONTRIBUTING.md#verify-the-downloadable-rust-database). The monitor checks job status and timing, so it can miss a failed database upload.

The [monitor](../tests/scheduled_health.py) checks the latest non-skipped scheduled attempt of each job. Failure or cancellation fails the monitor. A job that has no run within its usual interval plus 24 hours is overdue. After a cron change, the new interval starts at the merge on `main` if the last run succeeded or no run exists yet. Failures and cancellations still count immediately. A run still pending after two hours also counts as overdue. If all Actions schedules stop, the monitor cannot alert. Check its own history weekly or run the command below independently from a full checkout of current `main`.

```sh
python3 -B tests/test_scheduled_health.py
GITHUB_REPOSITORY=ricn/encrypter python3 -B tests/scheduled_health.py
```

The live command needs an authenticated GitHub CLI with read access to Actions. It prints only statuses, job names, revisions and GitHub links. The offline tests simulate a failure, recovery, delays and missing runs.

## Verify private alerts

1. In [personal notifications](https://github.com/settings/notifications), enable web or email delivery for Actions failures. [Scheduled run notifications](https://docs.github.com/en/actions/concepts/workflows-and-actions/notifications-for-workflow-runs) go to the scheduling account. Confirm ownership again after changing a cron expression or re-enabling a workflow.
2. On `main`, manually run **Scheduled check health** as the responsible maintainer with **Fail this manual run** selected. Confirm the intentional failure reaches the private inbox. Run again with the box cleared and confirm recovery. Manual dispatch tests delivery to the dispatcher. Verify the scheduled actor separately.
3. For an incident, open the affected job privately. Re-run failed jobs on the original schedule to update the result, or dispatch the corrected workflow on `main` and confirm its next scheduled run. Share only the job name, revision and run link. Follow [private reporting](../SECURITY.md#reporting-a-vulnerability).

Keep the monitor and scheduled tests out of required PR checks. After a rename, update the workflow path, job name, selection logic, interval and links here. Rerun the offline tests and confirm a scheduled result is recognized.
