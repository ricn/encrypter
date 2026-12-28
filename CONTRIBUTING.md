# Contributing to Mooseoft Encrypter

To try the application first, follow the [desktop](docs/guides/desktop.md) or [CLI](docs/guides/cli.md) guide. For changes to the workspace, start with a focused test and run the release suite before submitting your pull request.

## Run your first test

From the repository root, use rustup and a native C/C++ toolchain for AWS-LC. Cargo picks up the Rust version, rustfmt and Clippy from the toolchain file. For a full desktop build on Ubuntu, install the packages listed in the Rust workflow. [Pinned toolchain](rust-toolchain.toml) · [Ubuntu build dependencies](.github/workflows/rust.yml)

Start with the company policy tests. They exercise recipient selection and what happens if enrollment changes during encryption. They use temporary profiles and passphrase vaults, so you can run them without configuring a system credential store.

```sh
cargo test --locked --release -p mooseoft-app --test company_policy
```

### Replay export properties

The [Proptest suite](crates/mooseoft-app/tests/export_properties.rs) runs with the regular workspace tests. To repeat the case selection, use the same revision, lockfile and target. Add a test name after `--` to select one property.

```sh
cargo test --locked --release -p mooseoft-app --test export_properties
```

Seed 47 selects eight file cases, eight collection cases and four company policy cases. Only lengths, bit positions, recipient choices and revisions enter the generator. Each case creates disposable credentials separately. Failure persistence is disabled. Preserve a regression as a focused test using the minimal choices, without copying generated data or credentials.

The [terminal check](tests/review_terminal.py) changes the input while approval is pending. The [desktop review test](apps/desktop/src/tests.rs) retries a save after a destination collision. Both compare approved output with the original staged content.

### Replay archive parser mutations

The [replay tests](crates/mooseoft-file/tests/parser_replay.rs) use public v1 fixtures and synthetic data. The release suite runs 64 cases per target with seed 0. To repeat a [scheduled run](.github/workflows/parser-replay.yml), check out the tested revision, use its pinned dependencies and substitute the logged decimal seed and target (`envelope`, `package` or `collection`). Once dependencies are cached, run offline.

```sh
MOOSEOFT_FUZZ_SEED=712 MOOSEOFT_FUZZ_CASES=2048 cargo test --offline --locked --release -p mooseoft-file --test parser_replay -- envelope --exact
```

The weekly job uses its run number as the seed, 2,048 cases per target, 90 seconds and 2 GiB of virtual memory per test process. Local runs accept 1–4,096 cases. A panic, timeout or failed assertion fails the job.

- `envelope` reads through EOF to check authentication.
- `package` splits file and collection content into new frames. Verification must accept the same bytes and reject a change to the final content byte.
- `collection` compares streaming and seekable indexes. It also checks known valid and invalid names and entry types with recalculated tar checksums. A body change can leave the index valid while invalidating the signed package.

Minimize confirmed failures into focused tests beside the affected parser. Use only public or synthetic inputs, keep bytes and secrets out of diagnostics and follow [private reporting](SECURITY.md#reporting-a-vulnerability) for suspected vulnerabilities.

For longer coverage-guided runs, see the [isolated nightly format tests](fuzz/README.md).

## Make a change

Start in the crate that owns the behavior. For example, a change to who may receive a file belongs in `crates/mooseoft-app`. The CLI and desktop should both call that decision. The workspace guide maps the other crates and describes the test-first workflow. [Workspace guide](AGENTS.md) · [Architecture](ARCHITECTURE.md#components)

For a bug fix, first run a regression test that fails on the reported behavior. Exercise the affected client as well as the shared decision. Use disposable profiles and synthetic files. Changes to a signed format or paper recovery also need compatibility checks against the published fixtures. [Identity format](docs/formats/identity-v1.md) · [Package format](docs/formats/package-v1.md) · [Threat model](docs/threat-model.md)

## Verify the workspace

For missed or failed jobs, see [scheduled security checks and private notifications](docs/scheduled-checks.md).

While [hosted macOS capacity is limited](https://github.com/ricn/encrypter/issues/143), pull requests and pushes to main run the workspace checks on Linux and Windows. GitHub marks the macOS job as skipped. Each validated release tag runs the [Mac workspace checks](tests/check-macos-workspace.sh) and packaging on the same hosted Mac. Set the repository variable `MOOSEOFT_MACOS_CI` to `true` to resume the workspace checks on pull requests and pushes to main. For macOS changes, run the checks locally before merging.

Run these commands from the repository root. The workspace flag includes the desktop app and all four shared crates.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::undocumented_unsafe_blocks
cargo build --locked --release --workspace
```

On macOS and Linux, install Python 3 and point the desktop tests at the CLI you just built. This exercises file exchange between the two clients. Adjust the binary path if you use a custom Cargo target directory.

```sh
export MOOSEOFT_TEST_CLI="$PWD/target/release/mooseoft"
cargo test --locked --release --workspace
python3 tests/review_terminal.py "$MOOSEOFT_TEST_CLI"
```

On Windows, run `cargo test --locked --release --workspace` after the build. The Python terminal and CLI/desktop exchange checks run on macOS and Linux.

For changes to signed records, encrypted streams or recovery derivation, also run the independent Python interoperability check. It verifies signatures and exchanges encrypted streams with Tink. The script uses Unix terminal APIs. Windows contributors can use the Linux CI job or build and test the Linux CLI inside WSL. [Interoperability check](tests/signature_interop.py) · [CI setup and pinned Python dependencies](.github/workflows/rust.yml)

### Check the CI dependency cache

The [Rust workflow](.github/workflows/rust.yml) restores Cargo's registry index, downloaded crates and compiled dependencies. Only a successful push to `main` saves a missing entry. Before saving, Cargo removes the workspace and the local `rpassword` patch from both builds. Linux also removes `zbus`, which the other runners do not build. PRs exercise the same package selection with `--dry-run`. Keep the patch list in sync with `[patch.crates-io]`. Release jobs never use this cache.

On 24 December 2026, the [Rust workflow at `b7f0d32`](https://github.com/ricn/encrypter/actions/runs/51610033566) took 24m 57s with an empty cache and 11m 33s on the same commit with a warm cache. These Rust 1.100.0 job times include cache transfers and cleanup.

| Runner | Archive | Cold save | Warm restore | Cold job | Warm job | Time saved |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Linux x64 | 1,168 MiB | 14s | 20s | [18m 13s](https://github.com/ricn/encrypter/actions/runs/51610033566/job/159519771839) | [7m 48s](https://github.com/ricn/encrypter/actions/runs/51610033566/job/159534213480) | 10m 25s |
| Windows x64 | 1,018 MiB | 18s | 25s | [24m 54s](https://github.com/ricn/encrypter/actions/runs/51610033566/job/159519772130) | [11m 26s](https://github.com/ricn/encrypter/actions/runs/51610033566/job/159534213903) | 13m 28s |

To repeat the comparison, use the same commit and runner architecture for both attempts.

1. Find a successful push to `main` where **Restore Cargo dependencies** reports a miss. Record the key from **Save Cargo dependencies** and download the Linux coverage report before rerunning. The first artifact may be unavailable after a rerun.
2. Rerun the Rust workflow on the push and confirm an exact hit on the saved key. GitHub should skip cleanup and saving. Check that both attempts run the tests. On Linux, confirm CLI/Desktop exchange with `MOOSEOFT_TEST_CLI` and compare the two coverage reports.
3. Read the archive size from the restore log. Use `gh run view RUN_ID --attempt N --json jobs` for each attempt's job and step timestamps. Include restore, build, test, cleanup and save times in the comparison. Report the time until all checks finish separately because jobs run in parallel.

On a PR that [changes Desktop without changing dependencies](https://github.com/ricn/encrypter/pull/192), look for `Compiling mooseoft-desktop` and a test that exercises the edit. Check that Cargo reuses `gpui-base`, `gpui-component` and `gpui-kit-assets` in the build and tests. Changing `Cargo.lock`, the [pinned toolchain](https://github.com/ricn/encrypter/pull/194), a workspace manifest or the workflow's build flags should change the key. PRs must only simulate cleanup and skip saving even on a miss.

While [routine macOS CI is paused](https://github.com/ricn/encrypter/issues/143), verify that `workspace (macos-latest)` is skipped with zero steps on both PRs and pushes to `main`. Once it resumes, repeat the comparison on the first `main` miss for that runner. Confirm that both attempts run the [Mac workspace checks](tests/check-macos-workspace.sh), including CLI/Desktop exchange and Keychain recovery. Keep cache steps in the Rust workflow so releases continue to run the shared script without the cache.

### Check CodeQL extraction

Open the [Security workflow](.github/workflows/security.yml) run summary and compare the Rust file counts with the previous run. For partial extraction, check the CodeQL analysis log for the affected manifest, macro or target. CI verifies that the workspace resolves the local `rpassword` and `zbus` patches and loads their manifests independently, as the extractor does.

The Ubuntu analysis can skip macro expansion in Windows-only modules and inactive branches. Check the native Windows build and publication tests, the desktop GPUI tests for controls and actions, and the offline profile tests for platform-specific credential records. A successful scan does not establish that every input is modeled. Keep explicit tests for untrusted archive and contact files, redirected stdin and stdout, CLI paths and arguments, and the review decision in both clients. [CodeQL threat models](https://docs.github.com/en/code-security/reference/code-scanning/workflow-configuration-options#extending-codeql-coverage-with-threat-models)

#### Verify the downloadable Rust database

Every Rust CodeQL run extracts the checked-out revision, runs `security-extended` and publishes SARIF results. Only the Monday 05:27 UTC schedule uploads the separate Rust database for remote queries. That database can trail `main` by a week, or longer if a refresh fails. The other scheduled runs check RustSec advisories only.

1. On a PR and a push to `main`, check **CodeQL (Rust)** for extraction counts and `Analysis upload status is complete`. The analyze step should show `upload-database: false` and no `codeql database bundle` command.
2. On the [Monday run](https://github.com/ricn/encrypter/actions/workflows/security.yml?query=event%3Aschedule), check for `upload-database: true` and the bundle command. Compare the database's `commit_oid` with that run's commit and check that `created_at` falls within the run. A successful scan alone does not confirm the refresh.

```sh
gh api repos/ricn/encrypter/code-scanning/codeql/databases/rust --jq '{commit_oid, created_at}'
```

#### Verify the Rust extractor cache

CodeQL uses a separate Cargo target directory for build scripts and procedural macros. Its bundled extractor can select a different Rust version from the project's, so cleanup uses the Cargo version recorded in that directory. Only a successful push to `main` can save a missing entry, and only after removing the workspace, the local `rpassword` and `zbus` patches and the fuzz package. If cleanup fails, the scan still counts and the save is skipped. Every scan builds a fresh CodeQL database and runs the queries.

On 24 December 2026, two attempts of the [Security workflow on `main` at `cceb6b0`](https://github.com/ricn/encrypter/actions/runs/51629154375) used CodeQL 2.27.7 and a 388 MiB cache. Both scanned all 88 Rust files, including the two compatibility patches present at the time. Each reported 84 files extracted without errors and four with errors. All 40 queries ran and the findings matched.

| Attempt | Restore | LoadManifest | Extraction | Queries | Save | Rust job | All checks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Cold](https://github.com/ricn/encrypter/actions/runs/51629154375/job/159583864170) | 0s | 73s | 5m 15s | 4m 38s | 6s | 12m 41s | 12m 48s |
| [Warm](https://github.com/ricn/encrypter/actions/runs/51629154375/job/159590890835) | 8s | 13s | 4m 09s | 4m 07s | Skipped | 10m 43s | 11m 01s |

`LoadManifest` is part of **Extracting rust**. Extraction plus cache transfers fell by 64 seconds. Job totals include cleanup. **All checks** measures elapsed time from the Security workflow start to the last check finishing across workflows.

The cache speeds up Cargo work, but other stages can take longer. On [PR #193](https://github.com/ricn/encrypter/actions/runs/51996058714/job/160765078684), loading manifests took 54s cold and 10s warm, plus 4s to restore the cache. On the [rerun](https://github.com/ricn/encrypter/actions/runs/51996058714/job/160809023479), queries took 85s longer and the whole job took 1m 48s longer.

1. Find a miss on `main` where **Save Rust extractor dependencies** succeeded. Rerun the same commit. Check for an exact hit, record the archive size and verify that cleanup and saving were skipped. Repeat across commits and compare PRs separately from pushes.
2. Time **Extracting rust** and **Running queries for rust** separately in the analysis log. Record `total duration (LoadManifest)` to track the stage that uses Cargo. Include restore, cleanup and save time when deciding whether to keep the cache.
3. For identical Rust source, compare extraction counts, macro warning locations, skipped expansions and the queries run. Check both local patch manifests. Compare findings on full scans of `main`. After a PR merges, a rerun can report zero diff ranges even on the same commit. Keep the cache only if repeat runs consistently save time without reducing coverage.
4. On a source-only PR, verify a hit, fresh analysis of the edit and skipped cleanup and save steps. A change to a manifest, lockfile, toolchain, CodeQL version or the Security workflow should cause a miss.

#### Review CodeQL results for workflows

[CodeQL (Actions)](.github/workflows/security.yml) uses the [extended workflow queries](https://docs.github.com/en/code-security/reference/code-scanning/codeql/codeql-queries/actions-built-in-queries). It shares the weekly Rust schedule and uploads under `/language:actions`. Check the analysis category in the code scanning tool status when comparing runs. The Rust extraction counts above apply only to Rust.

CodeQL and zizmor can both flag unsafe expressions, excessive permissions or unsafe handling of artifacts. Follow the input through the affected steps and check who controls it. Fix the workflow, rerun both scanners and review each result separately. A dismissed CodeQL alert never justifies a blanket exception in zizmor.

After merging, check both categories on `main` and on a documentation-only PR. Verify that the CodeQL rule in [Protect main](https://github.com/ricn/encrypter/rules/29625725) blocks new high and critical alerts. Confirm uploads on a [restricted Dependabot PR](https://docs.github.com/en/code-security/reference/code-scanning/troubleshoot-analysis-errors/resource-not-accessible) using the existing `pull_request` event. Require the additional job only once these checks report consistently.

### Check dependency advisories

When changing a dependency or the lockfile, run the following command from the repository root with `cargo-deny 0.22.3`.

```sh
cargo deny --workspace --locked check advisories sources --warn unmaintained
```

The [dependency policy](deny.toml) checks direct and transitive dependencies for vulnerabilities, unsoundness and maintenance notices. Only maintenance notices are downgraded to warnings. Yanked releases and unapproved registries or Git sources fail the check. The sole approved registry is crates.io. Review the [local patches](Cargo.toml) separately in [compat/rpassword](compat/rpassword) and [compat/zbus](compat/zbus).

When upgrading the scanner, run the command once to populate the cache. Then add `--offline` before `check` for both versions and compare the RustSec IDs using the same lockfile and cached advisory database.

The [Security workflow](.github/workflows/security.yml) runs both checks on pull requests and pushes to `main`. Scheduled runs refresh advisories daily. CodeQL runs on Mondays and on demand in this public repository.

#### Review dependency updates

The required **Dependency reviews** check runs on every PR. We accept the remaining risk of unchanged baseline exemptions. Open an issue only for a concrete action, such as replacing an unmaintained crate. Report [suspected vulnerabilities privately](SECURITY.md#reporting-a-vulnerability).

For an update, fetch `origin/main` and check both lockfiles against the [dependency review policy](supply-chain/README.md) with Python 3.11+ and `python3 -B tests/dependency_reviews.py --verify-pins`. For a private AI-assisted draft, ask Codex `$review-dependencies PR #123` from trusted main with the actual PR number.

Rely on pinned peer reviews for covered routine updates. Include checksum-specific evidence for critical upgrades. Give every new or changed exemption an owner and reason. Only high-risk exemptions require mitigation and an expiry within 90 days.

[Dependabot](.github/dependabot.yml) checks the root workspace, the separate fuzz workspace and GitHub Actions on Tuesdays. Routine releases have a [seven-day cooldown](https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference#cooldown). Security updates remain independent. A maintainer reviews every merge.

For Cargo version updates, review `hkdf` with `sha2` and `cap-std` with `cap-fs-ext`. Each pair shares Rust traits and can require coordinated major upgrades. The routine Rust and Actions groups still cover only the listed minor and patch updates. For other crates, Dependabot [groups each crate across both workspaces](https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference#group-by-groups). Keep the named Rust groups out of `shared-crates` using `exclude-patterns` to avoid duplicate groups.

Grouping only covers eligible updates. If a companion release is still in cooldown or the workspaces require different versions, check for a missing companion update and resolve both lockfiles before merging.

- Compare both lockfiles and the affected manifests. Check transitive changes and enabled features with `cargo tree --locked --workspace -e features` or `cargo tree --locked --manifest-path fuzz/Cargo.toml -e features`. Review provider changes individually and rerun the independent archive exchange. Check that the root graph resolves `rpassword` and `zbus` 5 to their respective directories under `compat/`. For GPUI Kit updates, use `cargo tree --locked -p mooseoft-desktop -i gpui` to verify that Desktop and Kit share one standalone runtime. Kit's `gpui-pre` feature selects `gpui`. The registry crate `gpui-pre-macros` is a separate procedural macro.
- For actions, confirm the full commit hash belongs to the intended upstream release and update its version comment. Review changes to permissions and inputs. Manually check tools pinned in shell commands or installer inputs, including cargo-deny, cargo-llvm-cov, cargo-fuzz and the nightly toolchain. For [Gitleaks](.github/workflows/secret-scan.yml), match the Linux x64 archive to the upstream release digest and change the URL and SHA-256 together. Rerun the synthetic checks below.
- After this configuration reaches `main`, check both ecosystems in GitHub's Dependabot update logs. On a real update PR, confirm every required check runs with the restricted token. Keep the `pull_request` trigger and investigate failures without granting write access to untrusted code.

#### Maintenance notices

Review the five notices from the [RustSec advisories job](.github/workflows/security.yml) on the next relevant dependency update or before the next release, whichever comes first. Keep each warning visible until its dependency leaves the graph or RustSec withdraws the notice. Use `cargo tree --locked --workspace --target all -i CRATE@VERSION` to recheck the path.

| Dependency | Current disposition and next check |
| --- | --- |
| `paste@1.0.15` | Track removal from the desktop component macros when updating GPUI components. |
| `ttf-parser@0.25.1` | Check the GPUI renderer for a maintained font parser on upgrade. |
| `zvariant@5.15.1` | Track the Linux portal and accessibility stack's move off the v5 serialization API. |
| `zbus_names@4.3.5` | Recheck the Linux D-Bus name dependency when upgrading zbus. |
| `zvariant_derive@5.15.1` | Review the proc-macro version alongside the `zvariant` migration. |

### Audit workflow changes

The [workflow audit](.github/workflows/workflow-audit.yml) runs on every PR and push to `main`. Reproduce it in a private terminal with [zizmor 1.33.1](https://github.com/zizmorcore/zizmor/releases/tag/v1.33.1).

```sh
zizmor --offline --collect all --strict-collection .github
```

This includes workflows, local actions under `.github` and Dependabot configuration when present. Offline checks cover permissions, expressions, checkout credentials, references and artifact handling. They cannot verify a remote tag or query upstream advisories. Keep full commit pins and review permissions separately. Public CI logs omit source excerpts.

To check detection, create a temporary directory and copy a workflow into its `.github/workflows/` subdirectory, remove `persist-credentials: false` from its checkout and scan that temporary `.github`. Expect a nonzero exit and `artipacked`. Restore the setting and verify a clean scan. Keep fixtures outside the real workflow directory.

Review findings privately. Prefer fixing the workflow. Record any exception beside the affected step with its rule, reason and next review date. Before requiring `zizmor` on `main`, check a successful default-branch run and a documentation-only PR.

### Scan for committed secrets

The Secret scan workflow checks Git history on pushes and pull requests. It uses Gitleaks’ default credential rules and checks for Mooseoft recovery words in `v1:` phrases, standalone 24-word lines, and numbered CLI paper backups. To run it locally, install the Gitleaks version pinned in the workflow and run this from a full clone. [Secret scan workflow](.github/workflows/secret-scan.yml) · [Project rules](.gitleaks.toml)

```sh
gitleaks git --redact=100 --log-opts='--all --full-history --diff-merges=first-parent' .
```

To include all branches, tags and pull-request refs advertised by GitHub, scan a fresh mirror. These commands use the rules in your current checkout and work on macOS and Linux.

```sh
audit_dir=$(mktemp -d)
git clone --mirror "$(git remote get-url origin)" "$audit_dir/repository.git"
gitleaks git --config .gitleaks.toml --redact=100 --log-opts='--all --full-history --diff-merges=first-parent' "$audit_dir/repository.git"
```

Gitleaks scans Git text patches. Review recordings and binary fixtures separately. If a finding could be a live credential or a real paper backup, share its location privately and keep the value out of issues and logs. [Private reporting](SECURITY.md#reporting-a-vulnerability)

### Measure coverage

Aim for at least 90% line coverage on changed executable Rust code. Exercise both outcomes of authorization decisions. For the Linux CI report, download the `linux-workspace-coverage` artifact and open `index.html`.

To collect the same tests locally on macOS or Linux, install `cargo-llvm-cov` and activate a Python environment with the interoperability test’s dependencies (`cryptography`, `cbor2` and `tink`) at the versions pinned in the Rust workflow. Run this block from the repository root. The dedicated build directory keeps the instrumented CLI and its coverage data together. [CI tool versions](.github/workflows/rust.yml)

```sh
(
  set -e
  export CARGO_TARGET_DIR="$PWD/target/instrumented"
  rustup component add llvm-tools-preview
  coverage_env=$(cargo llvm-cov show-env --sh)
  eval "$coverage_env"
  cargo llvm-cov clean --locked --workspace
  cargo build --locked --release --workspace
  export MOOSEOFT_TEST_CLI="$CARGO_TARGET_DIR/release/mooseoft"
  cargo test --locked --release --workspace
  python3 -B tests/review_terminal.py "$MOOSEOFT_TEST_CLI"
  python3 -B tests/signature_interop.py "$MOOSEOFT_TEST_CLI"
  python3 -B tests/write_v1.py "$MOOSEOFT_TEST_CLI"
  cargo llvm-cov report --workspace --release --html --output-dir target/coverage
)
```

Open `target/coverage/html/index.html` to see which lines the Rust tests, CLI/desktop exchanges and Python checks exercised.

### Measure authorization test effectiveness

The [mutation job](.github/workflows/mutation-tests.yml) runs Saturdays at 04:23 UTC, on demand and on PRs changing the job or its runner. Use the pinned release compiler and a clean checkout with disposable test data.

```sh
cargo install --locked cargo-mutants --version 27.1.0
python3 -B tests/mutation_checks.py
```

[Six selected mutations](tests/mutation_checks.py) cover membership, signed reader lookup, adding the company recipient, checking the current policy, rechecking trust and committing an export. [cargo-mutants](https://mutants.rs/) first tests the unchanged code. It runs both shared crates for every change in a scratch copy. A changed or empty selection, failed baseline, missed mutation, timeout or build failure fails the job. The existing release and line coverage tests run independently.

For a failure, use a private checkout. List candidates with `cargo mutants --list -p mooseoft-app -p mooseoft-file`. Narrow the list with `--file` and `--re` and confirm that only the intended case remains. Version 27.1.0 can include struct field deletions even when their descriptions do not match `--re`.

Use the same test and build options as the runner. Inspect the local logs to distinguish an actual failed assertion from an unrelated test error. For a missed change, add an assertion at the affected boundary. If the change is equivalent, document why and choose a more useful mutation. Review timeouts and unviable builds separately. Keep logs, source diffs and generated data private. Report only the counts in public.

### Exchange signed archives

On macOS or Linux, activate a Python environment with the [dependencies pinned in CI](.github/workflows/rust.yml). Run these commands from the repository root.

```sh
cargo build --locked --release -p mooseoft
python3 -B tests/signature_interop.py target/release/mooseoft
python3 -B tests/write_v1.py target/release/mooseoft
```

For the pinned HPKE examples and a field-by-field map of the file and collection tests, see [v1 interoperability evidence](docs/formats/interop-v1.md).

The [Python writer](tests/write_v1.py) creates fresh memberships, signatures, recipient slots and Tink streams. It covers empty input, segment and frame boundaries, and two recipients. It also uses a disposable CLI contact card to check that the same archive opens with both the daily key and recovery words.

The tests check that the destination file is absent and standard output contains zero bytes while approval is pending. The same checks apply after declined review, truncation, an invalid membership or manifest signature, or a missing signed role.

### Native credential cleanup

Never use a personal login or an existing credential store. For changes to native enrollment or cleanup, use a fresh, disposable VM account with an unlocked macOS Keychain or an unlocked Linux Secret Service in your D-Bus session. Linux also needs `gdbus`. This opt-in test checks that a second credential exists before profile publication fails and that cleanup removes it. It also interrupts enrollment before reopening the original home and again before migration. It uses the original device to sign and open a file from the migrated profile.

```sh
cargo test --locked --release -p mooseoft-app --lib profile::native_tests::unpublished_native_enrollments_are_reconciled -- --ignored --exact
```

The [Linux native enrollment job](.github/workflows/linux-native.yml) runs the same test on a fresh Ubuntu runner with a disposable home, private D-Bus session and unlocked GNOME Keyring. It runs on pull requests that change the workflow, a shared crate, the workspace manifest, the lockfile or the Rust toolchain. The job summary records the tested commit, environment and outcome. Keep provider review details and credentials private.

The [Windows job](.github/workflows/native-recovery.yml) and the Linux test run weekly, on manual dispatch and on relevant pull requests. The [macOS release job](.github/workflows/release-candidate.yml) runs the Keychain test on validated release tags. The Linux worker also disconnects from the session bus during cleanup and verifies retry after reconnecting. The macOS runner selects a disposable Keychain and restores the previous settings before deleting it. An injected deletion error in the ordinary enrollment tests covers a temporarily unavailable store without locking the system Keychain.

For an interactive macOS check, create a temporary VM user, log in, unlock its empty login Keychain and use the exact test above. If prompted, allow access only for the test executable. In a disposable Windows VM account, run the following command.

```sh
cargo test --locked --release -p mooseoft-app --lib -- --ignored --exact profile::dpapi_tests::interrupted_dpapi_enrollment_reopens_and_retries
```

DPAPI protects a blob in the profile. Test exit immediately after sealing, retry, a conflicting publication, an unreadable blob and relocating the profile under the same Windows account. This does not test cross-account recovery. For each run, require exactly one passing test, record only the OS, revision and count, and discard the VM even on failure. Keep native diagnostics and session files private.

**Linux release decision (14 December 2026).** The maintainer approved the current Linux native provider configuration for release for both clients. Revisit the decision when changing providers or provider features. This decision covers the credential backend only.

## Send a change

In the pull request, describe the user-visible behavior, the tests you ran and any platform or recovery path that still needs verification.

For an ordinary bug, open a bug report and include the operating system, build details from `mooseoft about`, and steps using synthetic data. Send suspected vulnerabilities through the private channel in the security policy. [Open an issue](https://github.com/ricn/encrypter/issues/new/choose) · [Report a vulnerability](SECURITY.md#reporting-a-vulnerability)

## Contribute a model-assisted security audit

Use your preferred model with a clean checkout of the revision you want to review. The audit instructions include a prompt, the scope to cover, a report format and where to submit the result. Send suspected vulnerabilities privately before sharing a public report. [Audit instructions](docs/audits/README.md#run-a-model-assisted-audit) · [Private reporting](SECURITY.md#reporting-a-vulnerability)

## Audit release candidates

Follow the [candidate build and verification guide](docs/release-candidates.md) to rehearse packaging, inspect the software bill of materials (SBOM) or rescan a saved executable after an advisory.

## Build numbers

Set `MOOSEOFT_BUILD_NUMBER` to stamp both clients with the same build number. CI uses its workflow run number and attempt, for example `42.1`. Local builds use the Unix time when Cargo generates the build details, or `SOURCE_DATE_EPOCH` when supplied. The macOS bundler also writes the version and build number into Finder’s Get Info panel.
