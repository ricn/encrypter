# Contributing to Mooseoft Encrypter

## Run your first test

From the repository root, use rustup and a native C/C++ toolchain for AWS-LC. Cargo picks up the Rust version, rustfmt and Clippy from the toolchain file. For a full desktop build on Ubuntu, install the packages listed in the Rust workflow. [Pinned toolchain](rust-toolchain.toml) · [Ubuntu build dependencies](.github/workflows/rust.yml)

Start with the company policy tests. They exercise recipient selection and what happens if enrollment changes during encryption. They use temporary profiles and passphrase vaults, so you can run them without configuring a system credential store.

```sh
cargo test --locked --release -p mooseoft-app --test company_policy
```

## Make a change

Start in the crate that owns the behavior. For example, a change to who may receive a file belongs in `crates/mooseoft-app`. The CLI and desktop should both call that decision. The workspace guide maps the other crates and describes the test-first workflow. [Workspace guide](AGENTS.md) · [Architecture](ARCHITECTURE.md#components)

For a bug fix, first run a regression test that fails on the reported behavior. Exercise the affected client as well as the shared decision. Use disposable profiles and synthetic files. Changes to a signed format or paper recovery also need compatibility checks against the published fixtures. [Identity format](docs/formats/identity-v1.md) · [Package format](docs/formats/package-v1.md) · [Threat model](docs/threat-model.md)

## Verify the workspace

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

On Windows, run `cargo test --locked --release --workspace` after the build. For changes to signed records, encrypted streams or recovery derivation, also run the independent interoperability check with the pinned Python dependencies in CI. It verifies signatures and exchanges encrypted streams with Tink. [Interoperability check](tests/signature_interop.py) · [CI setup and commands](.github/workflows/rust.yml)

**Coverage.** Aim for at least 90% line coverage on changed executable Rust code. Exercise both outcomes of authorization decisions. With `cargo-llvm-cov` installed, run `cargo llvm-cov --locked --workspace --release --html` for a local Rust test report. Linux CI includes terminal and interoperability checks in its report. Download the `linux-workspace-coverage` artifact and open `index.html`.

**Dependencies.** When changing a dependency or the lockfile, run `cargo deny --workspace --locked check advisories --warn unmaintained` with `cargo-deny` installed. The Security workflow also runs this scan on pull requests, pushes to `main`, and weekly. Its CodeQL job runs when the repository is public. [Security workflow](.github/workflows/security.yml)

### Native credential cleanup

For changes to native enrollment or cleanup, use an unlocked macOS Keychain or an unlocked Linux Secret Service in your D-Bus session. Linux also needs `gdbus`. This opt-in test interrupts a disposable enrollment, checks that the unpublished credential is removed, and uses the original device to sign and open a file.

```sh
cargo test --locked --release -p mooseoft-app --lib profile::native_tests::unpublished_native_enrollments_are_reconciled -- --ignored --exact --nocapture
```

## Send a change

In the pull request, describe the user-visible behavior, the tests you ran and any platform or recovery path that still needs verification. For an ordinary bug report, include the operating system, build details from `mooseoft about`, and steps using synthetic data. Report suspected vulnerabilities through the private process in the security policy. [Reporting a vulnerability](SECURITY.md#reporting-a-vulnerability)

## Build numbers

Set `MOOSEOFT_BUILD_NUMBER` to stamp both clients with the same build number. CI uses its workflow run number and attempt, for example `42.1`. Local builds use the Unix time when Cargo generates the build details, or `SOURCE_DATE_EPOCH` when supplied. The macOS bundler also writes the version and build number into Finder’s Get Info panel.
