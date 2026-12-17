# Reviewing Rust dependencies

Use Python 3.11 or later and [cargo-vet 0.10.5](https://github.com/mozilla/cargo-vet/releases/tag/v0.10.5) from the repository root.

```sh
git fetch origin main
python3 -B tests/test_dependency_reviews.py
python3 -B tests/dependency_reviews.py --base origin/main --verify-pins
cargo vet explain-audit --locked --frozen adler2 2.0.1
```

CI compares the proposed merge against the PR base commit. The first rollout uses the [original exemption snapshot](https://github.com/ricn/encrypter/commit/d0f195ce0cfa36fbb2b4645945ab23165df2067e) for the two configs absent from the initial base. Subsequent comparisons use the actual base for all files. Use a full clone for the initial rollout. The required **Dependency reviews** job runs its policy tests on every PR. It skips downloads and graph checks when the diff cannot affect dependency policy or resolution.

The review script loads both locked all-feature graphs, then runs cargo-vet frozen against the checked-in records. The optional `--verify-pins` step also checks each imported record against its upstream snapshot. It needs network access. The last command shows a Google full review and a Mozilla delta in the initial application graph. A missing review fails the job with the crate, version and required criterion. For example, on the initial baseline, changing only rand 0.10.4 to 0.10.5 in a disposable checkout with `cargo update -p rand@0.10.4 --precise 0.10.5` fails for `safe-to-deploy`. Keep the separate RustSec and source checks running. An audit can miss vulnerabilities.

## Scope and trust

* Require at least `safe-to-run` for dev tools and the separate fuzz workspace. Inspect build scripts, proc macros, generated code and transitive tools for access to secrets, unexpected execution, writes outside build outputs, downloads and network use. Review platform and feature branches too.
* Use `safe-to-deploy` for code shipped in either application. The root graph also applies this stronger standard to the current build dependencies. In addition to safe execution, review behavior with hostile input, safety invariants, resource limits, error paths, confidentiality, data integrity and the consequences of unsafe or foreign calls. Check upstream advisories and tests. A crate review alone cannot establish the security of a protocol.
* Review the local rpassword and gpui-pre patches with our own code. Their path dependencies have explicit `audit-as-crates-io = false` policies. Compare the patch against its upstream source and revisit the removal conditions in the root manifest on each change.
* [Google](https://github.com/google/rust-crate-audits/tree/640a51eb32e2f47d7ee8017a128485f7e1ce6780) records attributed Rust reviews for software deployed to users, including Chromium. Its full reviews can provide a base for checking changes. [Mozilla](https://github.com/mozilla/supply-chain/tree/ee2a3a7b011cb841ce5a7ab96763edad03d30fea) aggregates named reviews from projects including Firefox, with relevant parser and desktop dependencies. Use their shared cargo-vet criteria and review trails. Check the original scope before relying on them for secrets or native code.
* Both imports are pinned to commits. Review the selected records in each `imports.lock`, including Mozilla's publisher IDs, bounded date ranges and wildcard audit notes. There is no local blanket trust grant. Keep new providers and any widening of criteria subject to separate maintainer review. CI never refreshes imports.

## Publisher decisions

The [allowlist](../tests/audit_sources.py) limits each Mozilla wildcard to a specific publisher ID, original publication window, release and publication date. All 12 publisher IDs and release dates were checked against crates.io on 2026-12-17. These are decisions about the review process. They do not certify every line of the crates. The four older Apple releases are starting points for explicit delta audits. The window applies to the publication date.

| Accepted Mozilla release | Basis and limits |
| --- | --- |
| core-foundation 0.9.3 | Mozilla review of external contributions. Require the recorded deltas for later Apple framework bindings. |
| core-graphics 0.22.3 | Same review process for graphics bindings. Check native ownership on updates. |
| core-graphics-types 0.1.1 | Same review process under a different publisher. Keep this identity separate from core-graphics. |
| core-text 19.2.0 | Same external contribution review. Limit acceptance to the starting release of the text bindings. |
| encoding_rs 0.8.44 | Author reviewed contributions for Gecko. Keep decoder inputs in scope during updates. |
| etagere 0.2.15 | Author attestation for the graphics atlas allocator. Narrow use and a single release justify accepting self-review here. |
| euclid 0.22.14 | Maintainer authored or reviewed the geometry changes. |
| multiversion_no_op 1.0.0 | Sole author attests to the small no-op implementation. Revisit any added code generation. |
| unicode-normalization 0.1.26 | Maintainer wrote or reviewed all changes. The collection path comparison makes a local review mandatory for upgrades. |
| unicode-segmentation 1.13.3 | Same maintainer review for segmentation. Re-evaluate the distinct release independently. |
| utf8_iter 1.1.0 | Author attestation for this UTF-8 iterator only. Review malformed input on updates. |
| utf_types 1.0.0 | Author attestation for the UTF type definitions. Review invariant changes separately. |

The fuzz store accepts only the listed core-foundation, unicode-normalization, utf8_iter and utf_types grants. Local publisher trust, new publishers, broadened dates, new releases under a wildcard and custom criterion mappings require explicit policy changes. Inspect the reviewer, publisher, scope, provenance and source before changing these constraints. Prefer a version-specific audit when possible.

## Upgrade decisions

1. **Every upgrade.** Check the diff against the last reviewed source, including generated artifacts, new features and platform branches. Prioritize untrusted parsers, filesystem access, build scripts and procedural macros. Refresh reviews before adding any exception.
2. **Critical artifacts.** Check the [critical crate list](../tests/dependency_reviews.py) for crypto, recovery, entropy, credentials, secret handling and path normalization. Review the list whenever a provider or dependency name changes. A new locked artifact in either workspace or a first-party switch to an already locked version needs a targeted review even with peer coverage. For the local rpassword patch, review the actual first-party diff, including the terminal guard.
3. **Record evidence.** The reviewer adds a table to [critical-reviews.toml](critical-reviews.toml) with the exact Cargo.lock checksum. Remove the initial empty array when adding the first table. Review the relevant call sites, failure modes and tests. Explain residual risks. One artifact record can serve both lockfiles. This decision supplements the cargo-vet check and cannot itself satisfy it.

```toml
[[review]]
name = "<crate>"
version = "<exact version>"
checksum = "<64 lowercase hex characters from Cargo.lock>"
reviewer = "<GitHub login without @>"
reviewed = YYYY-MM-DD
scope = "<source diff, security properties and limitations>"
evidence = "<specific test outcomes and review reference>"
```

**Exceptions.** Every added or modified exemption requires a named responsible reviewer, justification, mitigation and a fixed UTC expiry within 90 days. Put these TOML fields inside the exemption’s `notes` string. Use an unquoted date inside the string. Run `cargo vet fmt` from the affected workspace. Existing baseline entries are grandfathered only while unchanged. Removing one is allowed. Reintroducing it requires justification, even at the same total count.

```toml
notes = """
reviewer = "<GitHub login without @>"
reason = "<why this exact release is necessary before review finishes>"
mitigation = "<risk controls and retirement plan>"
expires = YYYY-MM-DD
"""
```

Expired exceptions fail the weekly check and affected PRs starting on the stated day. Obtain evidence and remove them, or explicitly reassess and update the decision. CI validates metadata and checksums. Maintainers must verify the reviewer's identity, the substance of the evidence and any changes to the checking code before merge.

## Weekly upstream comparison

Use `python3 -B tests/dependency_reviews.py --base HEAD --upstream` on clean main to reproduce the Tuesday and manual runs. The job reports changes to either upstream audit file, fails if relied-on evidence disappears or changes, and flags new violation records for packages in either graph. Review the exact version ranges before concluding a release is affected. Unrelated additions appear in the log. This comparison never updates the pins, lockfiles or policy. The [scheduled health monitor](../tests/scheduled_health.py) checks for failed or missed runs.

## Baseline and retirement

Exemptions grandfather **only the exact versions** already needed at `2790bf6` that lack sufficient evidence. This allows checking changes while maintainers work through the existing graph. They are outstanding reviews. Local `audits.toml` files start empty. The CI summary separates covered versions from the backlog.

| Initial graph | Fully audited | Partially audited | Exempted |
| --- | ---: | ---: | ---: |
| CLI and Desktop | 77 | 2 | 864 |
| Fuzz | 41 | 0 | 259 |

The two partial paths include foreign-types and foreign-types-shared. Counts overlap across workspaces. Start with the annotated exemptions in each config. Review aws-lc-rs, aws-lc-sys, hpke, bip39, scrypt and randomness first, then keyring and OS bridges, ciborium, coset and tar. Prioritize build scripts and proc macros including cc, syn and serde_derive alongside the crates that execute them.

1. For the weekly job, inspect the summary and open the next high-impact gap with `cargo vet suggest` in the relevant workspace. Check the dependency path with `cargo tree --locked --workspace --target all -i CRATE@VERSION`. Revisit exemptions on each upgrade and before release. Avoid copying an old exemption to a new version.
2. Start a review with `cargo vet inspect CRATE VERSION`. Use `cargo vet diff CRATE OLD NEW` only if OLD has adequate evidence. Inspect changed features, transitive dependencies, bundled sources and generated artifacts. Record the scope and limitations. Only the reviewer who verified the applicable criteria should run `cargo vet certify CRATE VERSION` or `cargo vet certify CRATE OLD NEW`.
3. To refresh peers, inspect the upstream diff, update the pinned commit URLs in both configs and run `cargo vet --no-registry-suggestions` separately in the root and fuzz directories. Review additions, removals, violations and publisher scopes. Never discard a conflicting review just to make a check pass.
4. Run `cargo vet prune` in each affected workspace. Review changes to audits, imports and exemptions together. Remove obsolete entries and rerun both commands at the top as applicable. If deferral is essential, require a maintainer to justify the exact version, scope, mitigation, owner and retirement date in the exemption notes and PR. Keep this decision visible to reviewers.
