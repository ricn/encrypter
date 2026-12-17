# Reviewing Rust dependencies

Use [cargo-vet 0.10.5](https://github.com/mozilla/cargo-vet/releases/tag/v0.10.5) from the repository root.

```sh
python3 -B tests/dependency_reviews.py
cargo vet explain-audit --locked --frozen adler2 2.0.1
```

The first command loads both locked all-feature graphs and checks each offline against its own committed records. The second shows a complete review chain in the initial application graph, a Google full review and a Mozilla delta. A missing review fails the job with the crate, version and required criterion. For example, on the initial baseline, changing only rand 0.10.4 to 0.10.5 in a disposable checkout with `cargo update -p rand@0.10.4 --precise 0.10.5` fails for `safe-to-deploy`. Keep the separate RustSec and source checks running. An audit can miss vulnerabilities.

## Scope and trust

* Require at least `safe-to-run` for dev tools and the separate fuzz workspace. Inspect build scripts, proc macros, generated code and transitive tools for access to secrets, unexpected execution, writes outside build outputs, downloads and network use. Review platform and feature branches too.
* Use `safe-to-deploy` for code shipped in either application. The root graph also applies this stronger standard to the current build dependencies. In addition to safe execution, review behavior with hostile input, safety invariants, resource limits, error paths, confidentiality, data integrity and the consequences of unsafe or foreign calls. Check upstream advisories and tests. A crate review alone cannot establish the security of a protocol.
* Review the local rpassword and gpui-pre patches with our own code. Their path dependencies have explicit `audit-as-crates-io = false` policies. Compare the patch against its upstream source and revisit the removal conditions in the root manifest on each change.
* [Google](https://github.com/google/rust-crate-audits/tree/640a51eb32e2f47d7ee8017a128485f7e1ce6780) records attributed Rust reviews for software deployed to users, including Chromium. Its full reviews can provide a base for checking changes. [Mozilla](https://github.com/mozilla/supply-chain/tree/ee2a3a7b011cb841ce5a7ab96763edad03d30fea) aggregates named reviews from projects including Firefox, with relevant parser and desktop dependencies. Use their shared cargo-vet criteria and review trails. Check the original scope before relying on them for secrets or native code.
* Both imports are pinned to commits. Review the selected records in each `imports.lock`, including Mozilla's publisher IDs, bounded date ranges and wildcard audit notes. There is no local blanket trust grant. Keep new providers and any widening of criteria subject to separate maintainer review. CI never refreshes imports.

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
