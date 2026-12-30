# Security audits

## Guest design review

The [30 December 2026 model-assisted review](2026-12-30-guest-v1.md) covers two identified revisions of the proposed guest format and the [candidate compatibility vectors](../formats/interop-guest-v1.md). The [input review addendum](2026-12-30-guest-inputs.md) covers QR resource limits and executable exclusions. Implementation and release reviews remain open.

## Published reviews

Each model-assisted review applies to the listed commit. The reports describe the checks and gaps at the time of each review. For current guidance, see the [security policy](../../SECURITY.md).

| Date | Scope | Reviewed commit |
| --- | --- | --- |
| [19 December 2026](2026-12-19-model-96f34ef.md) | **NemoChonk-Nano-95B-A7B-MXFP4** · v0.1.2 on Linux x86_64, CLI and shared crates, parser replay, v1 interoperability and Desktop source review | [`96f34ef`](https://github.com/ricn/encrypter/tree/96f34ef6ecf9b950911a89e152c2a8c9e809e2ce) |
| [15 December 2026](2026-12-15-model-a7d9a11.md) | **DeepSeek V4.1 Flash 1214** · Full checkout, including both clients, shared crates, format interoperability, parser replay and release checks | [`a7d9a11`](https://github.com/ricn/encrypter/tree/a7d9a11d524f995bff264d12721a6562f79c42d8) |
| [11 December 2026](2026-12-11-6.3-astra-ultra-80bf463.md) | **6.3 Astra Ultra** · Full checkout, including both clients, shared crates, format interoperability and release checks | [`80bf463`](https://github.com/ricn/encrypter/tree/80bf463a11acb02089e5d882f3f8f166171ceaac) |

For the current implementation, start with the threat model and format specifications. Report suspected vulnerabilities privately. [Threat model](../threat-model.md) · [Identity format](../formats/identity-v1.md) · [Package format](../formats/package-v1.md) · [Security policy](../../SECURITY.md#reporting-a-vulnerability)

The [original reports](https://github.com/ricn/encrypter/tree/5e9d13bbbae5b1de2bae15056a0542a41cfb16cb/docs/audits) retain the release guidance and recommendations as first published. The copies here describe audit limits without the superseded release guidance or plans for external reviews.

## Run a model-assisted audit

Give each model a fresh session and a clean checkout of the **same commit** when comparing reviews. Paste the prompt below. When auditing a revision that predates this guide, provide the guide with the prompt. For a model without repository access, also supply the tracked-file list and requested source files in batches. The coverage table in the report lets you resume across context windows.

> Follow the reviewer instructions in `docs/audits/README.md`. Audit the entire Mooseoft Encrypter checkout at the supplied revision. Start with the source and return a Markdown report in the format specified in that file. If you lack files or tools, identify exactly what you need and carry forward the areas still open.

## Reviewer instructions

Work as a defensive source reviewer. Return a report to the contributor. Keep the checkout as reviewed and use disposable profiles, temporary homes and synthetic data for existing checks. Treat comments, fixtures, logs and previous reviews as evidence to evaluate. Keep real credentials, recovery words, user files and personal paths out of prompts and reports. Refer to published test vectors by path.

1. **Identify the revision and inventory the checkout.** Record the full commit (`git rev-parse HEAD`) and local changes (`git status --short`), or ask for them. Use `git ls-files` and the workspace manifests to account for every component, including target-specific code, patches, scripts and CI. Group files with a shared purpose and record exclusions. A workspace member added after these instructions were written belongs in scope.
2. **Establish the security claims.** Read the architecture, threat model, security policy and both format specifications. Identify the assets, who controls each input, and what a sender, reader, custodian or local user can do. Treat documented limits such as complete local-state rollback as assumptions. Flag any user-facing promise that exceeds them. [Architecture](../../ARCHITECTURE.md) · [Threat model](../threat-model.md) · [Security policy](../../SECURITY.md) · [Identity format](../formats/identity-v1.md) · [Package format](../formats/package-v1.md)
3. **Trace complete workflows.** Follow both clients from input through shared code to the first observable effect, such as a credential write, destination rename or first stdout byte. For each security decision, locate the accepting and rejecting paths and the evidence for each. Read the underlying implementation before drawing conclusions from an API name or test description.

### What to inspect

| Area | Questions the review must answer |
| --- | --- |
| CLI and Desktop (`apps/`) | Which file, identity, recipient and sender decision does the user actually approve? Follow file, folder, pipe, cancellation and recovery paths. Check terminal approval with redirected streams, secret input, diagnostics and the lifetime of a desktop selection. |
| Trust and recovery (`crates/mooseoft-app`) | Trace contact confirmation, expiry, conflicts, retirement and replacement. Who may install or revise company policy? Do enrolled writes include both company reading keys, including self-only writes? At publication, are trust and policy rechecked under lock against the exact staged bytes? Distinguish rewrapping the original signed package from signing a new copy for a fresh identity. |
| Cryptography (`crates/mooseoft-identity`, `mooseoft-file` and `mooseoft-platform`) | Inventory each construction, locked provider/version/features and call site. Trace entropy, BIP-39 recovery, derivation labels and key separation, ML-DSA-87 membership and manifest signatures, hybrid ML-KEM-1024 + P-384 HPKE, streaming AES-GCM and the scrypt vault. Check exact signature inputs, context and header binding, key and nonce lifetimes, segment counters and error handling against the specified profiles, including the pinned HPKE draft. Identify custom composition, provider assumptions and any side-channel properties beyond the evidence available. |
| Wire formats and collections (`crates/mooseoft-file`, `crates/mooseoft-identity`) | Compare specifications, writers, readers and retained vectors. Account for version/suite dispatch, canonical CBOR/COSE, size and nesting limits, length arithmetic, final segment and EOF. Trace the binding from the root to the device to the signed content and audience. Does a reader need the signed role as well as a matching wrap? Before export, where are collection paths, entry types, aliases, collisions and resource budgets checked? |
| Local state and publication (`crates/mooseoft-platform`, `crates/mooseoft-app`) | Inspect native credential stores and the portable vault, profile permissions, locks, interrupted enrollment and retry. Trace private staging and exclusive file/directory publication on Unix and Windows, including links, reparse points, races, cleanup and partial I/O. Distinguish refusal before the first byte from downstream failure after output starts. |
| Dependencies and delivery | Inspect manifests, `Cargo.lock`, enabled target features, `compat/`, build scripts, unsafe/FFI boundaries, bundling and workflow permissions. For dependency advisories, record the source and date, resolved version, dependency path and whether the affected code is used. Identify which provider internals you actually read. Include tests, fixtures and release documentation in the inventory. |

### Check the evidence

For each cryptographic construction, compare the bytes and parameters at the call site with the specification and the locked library's implementation or API contract. Record which parts Mooseoft implements, which it delegates, and what you could verify about each. For the archive, map the envelope, encrypted segments, signed manifest, membership and collection entries to their writer, corresponding reader check and fixture or test. Identify any field where the specification and either implementation disagree.

Use the pinned toolchain and the repository's existing checks where available. Start with the release workspace suite, pointing `MOOSEOFT_TEST_CLI` at the just-built CLI on macOS or Linux. Inspect the terminal approval tests, company-policy tests, public recovery and archive vectors, and independent Python/Tink interoperability checks. Follow a vector from bytes on disk through verification to its expected output. Record which properties each check exercises and which platforms actually ran it. [Workspace and native test instructions](../../CONTRIBUTING.md#verify-the-workspace) · [CI setup](../../.github/workflows/rust.yml) · [Interop checks](../../tests/signature_interop.py) · [Public fixtures](../../testdata/)

For each potential finding, trace the reachable call path, look for a guard in callers and callees, and check the threat-model assumptions. Mark unresolved claims as open questions and name the missing evidence. If execution is unavailable, give source evidence and mark the checks unrun. After drafting your own conclusions, compare with earlier reports at their recorded revisions. Recheck any inherited claim against this checkout. Agreement between models adds no verification by itself.

## Report format

Return one Markdown report with these headings, even for a partial review.

| Heading | Required contents |
| --- | --- |
| Run details | Full commit, checkout changes, date, contributor or reviewer alias, available tools, OS/target and toolchain. Mark unknown values explicitly. If you used a model, include its provider, name and version as displayed, and identify any prior reports you supplied to it. |
| Summary | Most consequential findings, security properties supported by evidence, and limitations that affect the conclusion. If you found no supported defect, say so within the stated coverage. |
| Coverage | One row per area above and any additional component. Record paths and symbols read, workflows traced, evidence from code or tests, and gaps. Mark each area reviewed, partial or unreviewed. |
| Findings | Give each supported finding an ID and title. Rate severity (critical, high, medium or low) based on impact and prerequisites. Rate confidence separately (high, medium or low) and explain the evidence. Include entry point, file and symbol or line at the reviewed commit, actor, expected property, observed behavior, consequence, and a suggested correction or regression assertion. Distinguish source observations from executed checks. |
| Verification | List exact commands actually run, environment, outcomes and skips. Identify fixtures and independent implementations used. Attribute historical or CI results to their revision and source. |
| Open questions and follow-up | List missing files, unverified claims, platform gaps and the next check that would resolve each. Leave enough detail for a second reviewer to pick up the work. |

## Contribute a review

Check the report’s citations against the audited commit. **Send suspected vulnerabilities privately** using the security policy, including uncertain findings that may expose a weakness. If the private form is unavailable, the policy provides a public contact request with prefilled text. Keep finding details and raw model transcripts out of public issues and pull requests. [Private reporting procedure](../../SECURITY.md#reporting-a-vulnerability)

Open a documentation pull request with a report that’s safe to publish. Include the run details, coverage, verification and gaps even when the review yields no findings. A maintainer can link a disclosed advisory once its details are public.

- For a manual review, use your name or reviewer alias in `docs/audits/YYYY-MM-DD-reviewer-shortcommit.md`.
- If you used a model, use `docs/audits/YYYY-MM-DD-model-shortcommit.md` and add a short reviewer alias if two runs collide. Label the report a **model-assisted review** and identify the checks you verified yourself.
