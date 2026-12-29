# Reviewing Rust dependencies

Review dependency changes and investigate specific alerts. The project accepts the remaining risk of unchanged baseline exemptions. An exemption records a gap in audit evidence. A partially audited version can still depend on an exempted starting version.

We closed [issues #90–#102](https://github.com/ricn/encrypter/issues/102) as **not planned**. Closing them left audit coverage and exemptions unchanged. Use the **Dependency reviews** summary for current coverage in each workspace. The same release can appear in both graphs.

## Run the checks

Use Python 3.11 or later and [cargo-vet 0.10.5](https://github.com/mozilla/cargo-vet/releases/tag/v0.10.5) from the repository root.

```sh
git fetch origin main
python3 -B tests/test_dependency_reviews.py
python3 -B tests/dependency_reviews.py --base origin/main --verify-pins
cargo vet explain-audit --locked --frozen adler2 2.0.1
```

The required **Dependency reviews** job tests the policy on every PR. For changes affecting dependencies or review policy it compares the proposed merge with the PR base, loads both all-feature graphs and runs cargo-vet frozen. The optional local `--verify-pins` step needs network access and checks the records against their pinned sources. Keep the separate RustSec and source checks running. An audit can miss vulnerabilities.

## Review a Dependabot PR with Codex

From a trusted checkout of main, ask Codex `$review-dependencies PR #123` with the actual number. To investigate a particular crate after an alert, try `$review-dependencies check aws-lc-rs on main`. The [repository skill](../.agents/skills/review-dependencies/SKILL.md) asks for a private recommendation, source references, gaps in peer coverage and draft evidence. You can make the decision yourself as the sole maintainer.

* **CI prepares the inventory automatically.** Open **Dependency reviews → Prepare the inventory for AI-assisted review** for the proposed merge. To compare two fetched commits locally, run `python3 -B tests/ai_dependency_reviews.py --base BASE --head HEAD`. Add `--crate NAME` to include unchanged releases. This reads both committed lockfiles without executing the changes. Inspect manifests, features and patches separately.
* **Invoke Codex on demand.** GitHub Actions has no model credentials and sends no prompt. Check the exact source references, checksum and CI outcomes in the draft. If the model could only read metadata, record that limitation and leave source coverage unchanged. Keep raw transcripts and [sensitive findings](../SECURITY.md#reporting-a-vulnerability) private.
* **Record only the decision you accept.** If peers cover a routine upgrade, no extra record is required. Use your login for decisions you own. When relying on AI, include `method = "ai-assisted"`, `model` and `evidence` in the relevant record. The draft alone grants no coverage. Never turn it into a cargo-vet certificate.

## Scope and trust

Use these criteria to evaluate peer evidence and guide targeted reviews. A covered routine update needs no duplicate source audit.

* Require at least `safe-to-run` for dev tools and the separate fuzz workspace. Inspect build scripts, proc macros, generated code and transitive tools for access to secrets, unexpected execution, writes outside build outputs, downloads and network use. Review platform and feature branches too.
* Use `safe-to-deploy` for code shipped in either application. The root graph also applies this stronger standard to the current build dependencies. In addition to safe execution, review behavior with hostile input, safety invariants, resource limits, error paths, confidentiality, data integrity and the consequences of unsafe or foreign calls. Check upstream advisories and tests. A crate review alone cannot establish the security of a protocol.
* Review the local `rpassword` patch with our own code. It is the only dependency with `audit-as-crates-io = false`. Compare it against its upstream source and revisit the removal condition in the root manifest on each change.
* Review the [local zbus 5 patch](../compat/zbus) against the upstream 5.19.0 crate (SHA-256 `5db4be7c075cb421e4b7ee645541604239bd243ba7c357511f4ff3a74b555907`). It contains the library, license and README, with a library-only manifest. The changes to `src/message/{field_code,fields,header}.rs` backport the D-Bus header fix for Linux accessibility and portal clients. The Unix socket change in `src/connection/socket/unix.rs` checks the account lookup before reading group information. Run `cargo test --locked --release -p mooseoft-desktop --test dbus_headers` on Linux. Check [upstream advisories](https://github.com/RustSec/advisory-db/tree/main/crates/zbus) for the original version when reviewing this path dependency. Remove the patch and its test dependency when both clients can use a fixed release.
* [Google](https://github.com/google/rust-crate-audits/tree/640a51eb32e2f47d7ee8017a128485f7e1ce6780) records attributed Rust reviews for software deployed to users, including Chromium. Its full reviews can provide a base for checking changes. [Mozilla](https://github.com/mozilla/supply-chain/tree/ee2a3a7b011cb841ce5a7ab96763edad03d30fea) aggregates named reviews from projects including Firefox, with relevant parser and desktop dependencies. Use their shared cargo-vet criteria and review trails. Check the original scope before relying on them for secrets or native code.
* [Bytecode Alliance’s Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/48d5e41652c3355aa5bc7bb96bfb964a78ea3dec/supply-chain/audits.toml) contributes reviews of shared systems crates, including FFI wrappers and build helpers. [Zcash’s Rust ecosystem](https://github.com/zcash/rust-ecosystem/blob/3e4ddf58c4a2396e9ef893c01ab7429f294b410c/supply-chain/audits.toml) supplies complementary version and delta reviews, including CBOR support crates. Both appear in the [cargo-vet registry](https://github.com/mozilla/cargo-vet/blob/main/registry.toml). Accept only standard criteria and specific version or delta records from these two sources. Leave custom criteria, publisher grants and transitive trust out.
* Both workspaces pin all four sources to the same commits. Review the selected records in each `imports.lock`, including Mozilla's publisher IDs, bounded date ranges and wildcard audit notes. There is no local blanket trust grant. Keep new providers and any widening of criteria subject to separate maintainer review. CI never refreshes imports.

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

1. **All updates.** Check the changed versions, features, dependency paths and CI results. Rely on pinned peer audits when they cover the exact release and required criteria. For a gap, look for applicable peer evidence before [documenting an exemption](#defer-an-uncovered-release).
2. **Critical artifacts.** Check the [critical crate list](../tests/dependency_reviews.py) for crypto, recovery, entropy, credentials, secret handling and path normalization. Review the list whenever a provider or dependency name changes. A new locked artifact in either workspace or a first-party switch to an already locked version needs a targeted review even with peer coverage. For the local rpassword patch, review the actual first-party diff, including the terminal guard.
3. **Record critical review evidence.** The reviewer adds a table to [critical-reviews.toml](critical-reviews.toml) with the exact Cargo.lock checksum. Remove the initial empty array when adding the first table. Review the relevant call sites, failure modes and tests. Explain residual risks. One artifact record can serve both lockfiles. This decision supplements the cargo-vet check and cannot itself satisfy it.

```toml
[[review]]
name = "<crate>"
version = "<exact version>"
checksum = "<64 lowercase hex characters from Cargo.lock>"
reviewer = "<GitHub login without @>"
reviewed = YYYY-MM-DD
scope = "<source diff, security properties and limitations>"
evidence = "<specific test outcomes and review reference>"
# Include the next two fields when relying on AI.
method = "ai-assisted"
model = "<provider and model as displayed>"
```

Cargo omits checksums for local paths. For the zbus backport, the [policy check](../tests/dependency_reviews.py) verifies the resolved manifest and calculates a SHA-256 digest of the patch directory on every dependency review. For each file in sorted path order it hashes the UTF-8 relative path with forward slashes, a zero byte and the binary SHA-256 of the file. The corresponding critical review must match this digest. A change to the patch requires fresh review even when the lockfile stays the same.

## Defer an uncovered release

Record the exemption for the exact release and required criterion in the affected workspace. If a critical upgrade also needs a targeted review, complete both steps.

| Added or changed exemption | Required notes |
| --- | --- |
| Routine | Responsible GitHub login and reason. No renewal schedule. |
| High risk | Login, reason, mitigation and a UTC deadline 1–90 days ahead. |
| Either, with AI assistance | Also name the model, mark the method and include verifiable evidence. |

The [policy](../tests/dependency_reviews.py) treats critical crates, sensitive parser and filesystem dependencies, native bridges and selected build helpers as high risk. It also checks Cargo metadata for build scripts and procedural macros across all features in each workspace. The named policy covers every version of a listed crate. Cargo identifies additional build scripts and macros by exact version. Revisit the list when introducing a new security boundary or replacing a provider.

Put these TOML fields inside the exemption’s `notes` string. Keep only the first two fields for a routine manual decision. Omit the mitigation and deadline for a routine AI-assisted decision. Use one `evidence` field per record.

```toml
notes = """
reviewer = "<GitHub login without @>"
reason = "<why this release is needed despite the gap>"
mitigation = "<risk controls and retirement plan>"
expires = YYYY-MM-DD
method = "ai-assisted"
model = "<provider and model as displayed>"
evidence = "<specific source paths inspected, test results and remaining gaps>"
"""
```

Use an unquoted date and run `cargo vet fmt` in the affected workspace. Any supplied deadline is enforced, including on routine releases. Expired entries fail the weekly check and affected PRs starting on the stated day. Obtain evidence and remove them, or reassess the decision. CI checks the fields and checksums. The maintainer verifies the author, evidence and any changes to the checking code.

Unchanged baseline entries, including high-risk ones, keep their original status. Updating a version, changing criteria or reintroducing a removed exemption triggers today's policy. Existing structured decisions are rechecked every run.

## Weekly upstream comparison

Use `python3 -B tests/dependency_reviews.py --base HEAD --upstream` on clean main to reproduce the Tuesday and manual runs. The job reports changes to any of the four upstream audit files, fails if relied-on evidence disappears or changes, and flags new violation records for packages in either graph. Review the exact version ranges before concluding a release is affected. Unrelated additions appear in the log. This comparison never updates the pins, lockfiles or policy. The [scheduled health monitor](../tests/scheduled_health.py) checks for failed or missed runs.

The **Time-limited cargo-vet exemptions** section of the job summary counts dated exemptions in both workspaces and shows the earliest deadline. When an audit path covers an exemption, an Actions notice points to the summary. **New upstream** means coverage appeared since the pinned snapshots. **At current pins** means the pinned sources already contain a path. Each candidate lists its config file, release, required criterion, expiry and the peers and versions in the audit path.

The check follows explicit full audits and directed delta audits across the four approved sources. Every step must meet the exemption’s criterion. A `safe-to-deploy` audit also covers `safe-to-run`. Exemptions, publisher grants and custom criteria cannot supply a missing step. A violation record for the crate requires manual review. Findings are informational and leave expiry enforcement in place.

For each candidate, review the cited audits, [refresh the imports](#refresh-peer-audits) if needed and remove the exact exemption in a PR. Keep critical review records. Verify both workspaces with `python3 -B tests/dependency_reviews.py --base origin/main --verify-pins` and check the resulting path with `cargo vet explain-audit --locked --frozen CRATE VERSION CRITERION` in the affected workspace.

## Respond to a finding

Investigate an applicable advisory, lost audit evidence, a new violation, an expired exemption or a concrete concern about a change. Check the dependency path with `cargo tree --locked --workspace --target all -i CRATE@VERSION` in the affected workspace. Confirm the affected features and platforms. Resolve the finding in the update PR when possible.

Open an issue only when a specific follow-up remains. Identify the affected version, evidence and next action. Follow the [private reporting process](../SECURITY.md#reporting-a-vulnerability) for suspected vulnerabilities. When the weekly checks pass, unchanged baseline gaps require no manual audit or tracking issue.

For a targeted source check, use `cargo vet inspect CRATE VERSION`. Use `cargo vet diff CRATE OLD NEW` only if OLD has adequate evidence. Only a reviewer who verified the applicable criteria should run `cargo vet certify`.

## Refresh peer audits

1. Inspect the upstream diff, update the pinned commit URLs in both configs and run `cargo vet --no-registry-suggestions` separately in the root and fuzz directories. Review additions, removals, violations and publisher scopes. Never discard a conflicting review just to make a check pass.
2. Use `cargo vet prune --locked --frozen` to prune against the reviewed imports. An unlocked refresh can import unapproved publisher grants. Restore the affected exemptions and remove any unapproved grants and corresponding publisher records before relying on the result. Inspect the diff, rerun the [local checks](#run-the-checks) and confirm the remaining paths with `cargo vet explain-audit --locked --frozen CRATE VERSION`.
