# Checking Rust buffers with Miri

From the repository root with rustup installed, run `bash tests/miri.sh`. The script installs nightly-2026-12-10 and its Miri and rust-src components without changing the workspace toolchain. The [workflow](../.github/workflows/miri.yml) runs weekly, on manual dispatch and when the selected tests or password patch change.

Keep default isolation and validation enabled. The harness prints each executed test and requires exactly two passing platform tests and three passing password tests. A renamed or filtered test, an ignored test, an interpreter error or a failed build fails the job. When updating the nightly, run both groups locally and on hosted Linux. Check the names and counts before changing the selection.

The platform tests borrow readers across short reads, retain the first byte past a limit only as an overflow check, and exercise an interruption followed by a real error. The CLI integration tests call the locally patched rpassword through the workspace lockfile. They exercise owned reader and writer lifetimes, multibyte edits, an error in the middle of a character and a failed prompt before input. All input is synthetic. No test opens a terminal or a credential store.

## Native boundaries

The interpreter checks the executed Rust paths. Keep the following tests in the normal platform workflows.

| Boundary outside this selection | Native coverage and remaining gaps |
| --- | --- |
| Unix terminal attributes, signal handling and controlling-terminal I/O | `python3 tests/review_terminal.py target/release/mooseoft` exercises the Unix PTY and redirected output. Signal delivery and all restoration failures still need interactive testing. |
| Windows console handles, modes, UTF-16 paths and control events | The Windows workspace runs the in-memory password tests. They do not exercise console mode changes. Interactive console tests remain a gap. |
| Home handles, locks, permissions, native ACLs, rename and free space | Run `state_access_checks_the_home_and_uses_its_open_handle`, `publication_is_no_clobber_even_for_aliases_and_competing_writers` and `copies_on_the_same_volume_share_the_available_space` on their supported platforms. OS error combinations and filesystem-specific behavior remain outside Miri. |
| Secret Service, Keychain and DPAPI | Follow the [disposable account procedure](../CONTRIBUTING.md#native-credential-cleanup) for `unpublished_native_enrollments_are_reconciled` on Linux and macOS. Windows runs `dpapi_binds_the_user_record_to_its_profile`. Never use a developer credential store. |
| Provider calls and system randomness | The native release suite includes `current_vault_authenticates_the_store_id_and_complete_record`. Keep the independent archive exchanges in the [Rust workflow](../.github/workflows/rust.yml). These checks cannot establish safety inside a provider. |
