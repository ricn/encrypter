# rpassword compatibility patch

Mooseoft vendors `rpassword` 7.5.5 for CLI prompts on the controlling terminal. This copy disables terminal echo before displaying a secret prompt. It also provides the terminal path prompt used to choose an export destination while stdin or stdout carries file data. [Patch implementation](src/lib.rs) · [Path prompt](src/terminal_path.rs)

The workspace manifest selects this copy and records the condition for removing the patch. The terminal tests exercise prompts with redirected streams. [Workspace patch](../../Cargo.toml) · [Terminal tests](../../tests/review_terminal.py)

For the public crate API and original project, see the upstream documentation. The vendored source retains its Apache 2.0 license. [Upstream documentation](https://docs.rs/rpassword/7.5.5/rpassword/) · [Upstream repository](https://github.com/conradkleinespel/rpassword) · [License](LICENSE-APACHE)
