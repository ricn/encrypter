# Scheduled security checks

The repository maintainer reviews failures and overdue checks on `main`. All times are UTC.

| Job | Expected schedule | Run history and manual dispatch |
| --- | --- | --- |
| RustSec advisories | Daily 05:27 | [Security](https://github.com/ricn/encrypter/actions/workflows/security.yml) |
| CodeQL (Rust) and, when installed, CodeQL (Actions) | Monday 05:27 | [Security](https://github.com/ricn/encrypter/actions/workflows/security.yml) |
| replay | Wednesday 03:41 | [Archive parser replay](https://github.com/ricn/encrypter/actions/workflows/parser-replay.yml) |
| enrollment | Thursday 04:23 | [Linux native enrollment](https://github.com/ricn/encrypter/actions/workflows/linux-native.yml) |
| macOS Keychain and Windows DPAPI | Thursday 04:37 | [Native recovery](https://github.com/ricn/encrypter/actions/workflows/native-recovery.yml) |
| formats | Daily 02:13 | [Coverage-guided format tests](https://github.com/ricn/encrypter/actions/workflows/format-tests.yml) |
| mutations, when installed | Saturday 04:23 | [Mutation tests](https://github.com/ricn/encrypter/actions/workflows/mutation-tests.yml) |
| monitor | Every six hours at minute 17 | [Scheduled check health](https://github.com/ricn/encrypter/actions/workflows/scheduled-health.yml) |

After Monday's CodeQL run, [verify the downloadable Rust database](../CONTRIBUTING.md#verify-the-downloadable-rust-database). The monitor checks job status and timing, so it can miss a failed database upload.

The [monitor](../tests/scheduled_health.py) checks the latest non-skipped scheduled attempt of each job. A failure or cancellation triggers an alert. To clear it before the next scheduled run, dispatch the same workflow on `main` after the failed job finishes. Both the workflow and the named job must succeed. The next monitor run reports `ok` with the manual run's revision and link. Pull requests and pushes do not count.

Only scheduled runs count toward the deadline. A job is overdue after its usual interval plus 24 hours, or after two hours pending. Re-running a scheduled job restarts the two-hour limit but keeps the original schedule date. A manual success cannot extend that deadline. After a cron change, the new interval starts at the merge on `main` if the last scheduled run succeeded or no run exists yet. If all Actions schedules stop, the monitor cannot alert. Check its own history weekly or run the command below independently from a full checkout of current `main`.

```sh
python3 -B tests/test_scheduled_health.py
GITHUB_REPOSITORY=ricn/encrypter python3 -B tests/scheduled_health.py
```

The live command needs an authenticated GitHub CLI with read access to Actions. It prints only statuses, job names, revisions, GitHub links and a fixed note for missing runners. The offline tests simulate a failure, recovery, delays, missing runs and missing runners.

**No runner assigned** means the job was cancelled before any step ran, usually because GitHub had no hosted runner available. The check still counts as failed because nothing was tested. Re-run the failed job on the original schedule once capacity returns.

## Verify private alerts

1. In [personal notifications](https://github.com/settings/notifications), enable web or email delivery for Actions failures. [Scheduled run notifications](https://docs.github.com/en/actions/concepts/workflows-and-actions/notifications-for-workflow-runs) go to the scheduling account. Confirm ownership again after changing a cron expression or re-enabling a workflow.
2. On `main`, manually run **Scheduled check health** as the responsible maintainer with **Fail this manual run** selected. Confirm the intentional failure reaches the private inbox. Run again with the box cleared and confirm recovery. Manual dispatch tests delivery to the dispatcher. Verify the scheduled actor separately.
3. For an incident, open the affected job privately. Re-run failed jobs on the original schedule or dispatch the corrected workflow on `main`. Once it passes, run **Scheduled check health** on `main` with the box cleared for an immediate check. Confirm the next scheduled run too. Share only the job name, revision and run link. Follow [private reporting](../SECURITY.md#reporting-a-vulnerability).

Keep the monitor and scheduled tests out of required PR checks. After a rename, update the workflow path, job name, selection logic, interval and links here. Rerun the offline tests and confirm a scheduled result is recognized.
