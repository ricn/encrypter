# Working on Mooseoft Encrypter

The CLI and desktop app share identities, trust decisions, and archive formats. Trace a change from the affected entry point to the crate that owns the decision. For changes to trust, recovery, or export, read the relevant section of the [architecture](ARCHITECTURE.md) and [threat model](docs/threat-model.md) first.

## Put changes in the owning crate

| Location | Responsibility |
| --- | --- |
| `apps/cli`, `apps/desktop` | Parse input, present review, and deliver results. Both clients call the shared application layer. |
| `crates/mooseoft-app` | Profile lifecycle, contact trust, company policy, recipient selection, and authorization to export. |
| `crates/mooseoft-identity` | Recovery derivation, membership, signatures, and recipient key wrapping. |
| `crates/mooseoft-file` | Envelope and package framing, stream verification, and collection entry validation. |
| `crates/mooseoft-platform` | Credential stores, vaults, filesystem permissions, locks, private staging, and exclusive publication. |
| `compat/` | Narrow upstream compatibility patches. Keep each patch's rationale and removal condition in the root Cargo manifest. |

Reuse the owning crate's types and operations. Keep UI handlers thin and security decisions explicit. Name functions for the decision they make or the effect they have. Introduce an abstraction when it removes duplicated policy or isolates a real boundary. Propagate input and I/O errors with `Result`. Keep new `unsafe` blocks narrow and document the safety argument at the call site.

## Develop behavior test-first

1. Write a focused test for the observable behavior. For a bug, run it against the existing code and confirm it fails on the intended assertion. For a behavior-preserving refactor, use existing tests or add a characterization test first.
2. Make the smallest change that passes. Then simplify the implementation and rerun the test. Use disposable identities, temporary homes, and synthetic files. Keep routine tests offline and independent of a developer's credential store.
3. Test at the boundary that can actually fail. Put parser cases beside the parser, policy workflows in `crates/mooseoft-app/tests/`, and CLI or GPUI interaction tests in the relevant app. A change to a shared decision needs coverage through each affected entry point.

For example, if enrollment can change during encryption, exercise that state change before publication. Assert that the operation refuses to publish, the destination is absent, and stdout received zero archive bytes. The [company policy tests](crates/mooseoft-app/tests/company_policy.rs) exercise this case.

## Preserve the security properties

- Treat archives, contact cards, policies, and stored profiles as untrusted input. Bound lengths, counts, nesting, and staging before consuming resources. Reject unknown versions and suites. Validate collection paths before extraction.
- Authenticate through end of input and verify the signature, membership, and reader's signed role before releasing plaintext. Review can authorize export from an unfamiliar sender after verification. An integrity failure or missing reader role always blocks export.
- Keep review attached to the exact staged bytes. Recheck mutable trust and policy under the home lock before publication. Enrolled senders must include the verified company recovery recipient. Publish file and directory outputs exclusively to new paths.
- For multi-step profile and credential updates, test interruption between writes and retry from the state left on disk. Check that the prior identity stays usable or that reopening completes the intended recovery.
- Use the existing cryptographic implementations and secret types. Keep recovery words, passphrases, keys, and plaintext out of diagnostics, snapshots, and logs. CLI secret prompts and approvals belong on the controlling terminal.
- Treat wire formats and recovery derivation as compatibility contracts. Preserve published vectors, add a separate vector for new behavior, and run independent interoperability checks. Update the relevant [identity](docs/formats/identity-v1.md) or [package](docs/formats/package-v1.md) specification when the contract changes.

## Verify the change

Use the pinned Rust toolchain from the repository root. Start with the affected package, for example `cargo test --locked --release -p mooseoft-app --test company_policy`. A bare `cargo test` selects only the CLI. For workspace changes, use the same release profile as CI.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::undocumented_unsafe_blocks
cargo build --locked --release --workspace
cargo test --locked --workspace --release
```

For CLI/Desktop exchange tests, set `MOOSEOFT_TEST_CLI` to the absolute path of the just-built CLI before running the suite. For terminal approval, format interoperability, or native credential changes, follow the corresponding [CI steps](.github/workflows/rust.yml) and [native-store test instructions](CONTRIBUTING.md#native-credential-cleanup). Check dependency changes with `cargo deny --workspace --locked check advisories sources --warn unmaintained`.

Aim for **at least 90% line coverage on new or changed executable Rust code**. Exercise both outcomes of every changed authorization or integrity decision. Compare the diff with the line-by-line report from the [local coverage run](CONTRIBUTING.md#measure-coverage) or Linux CI. For OS-specific changes, verify the behavior on the affected OS. In the handoff, name the checks run and any meaningful paths still untested. Follow the [security reporting policy](SECURITY.md#reporting-a-vulnerability) for vulnerability details.
