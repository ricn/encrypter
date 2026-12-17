# Publication and retry checks

Run `cargo test --locked --release -p mooseoft-platform --lib publication_tests` and
`cargo test --locked --release -p mooseoft-app --test vault_compatibility`.
The workspace jobs run the deterministic checks on Linux, macOS and Windows.
Use disposable data. Keep test homes and staging contents out of logs and artifacts.

The tests cover partial writes followed by a full disk, file sync errors, and
process exit without destructors during file, directory and state writes. The
parent checks staging permissions and retries with the old stage still present.
The vault test reconstructs an interrupted profile write and checks signing and
decryption after reopening and retrying an enrollment policy change.

## Real space exhaustion on an isolated Linux runner

Run in a disposable Linux VM with permission to mount a private tmpfs. Set
`TMPDIR` for the test process only. The test refuses other filesystem types
and volumes larger than 8 MiB. Build outside the small volume.

```sh
set -eu
binary=$(cargo test --locked --release -p mooseoft-platform --lib --no-run --message-format=json |
  jq -er 'select(.profile.test and .target.name == "mooseoft_platform" and .executable) | .executable')
scratch=$(mktemp -d)
sudo mount -t tmpfs -o "size=4m,mode=0700,uid=$(id -u),nodev,nosuid,noexec" tmpfs "$scratch"
cleanup_scratch() {
  sudo umount "$scratch" && rmdir "$scratch"
}
trap cleanup_scratch EXIT
TMPDIR="$scratch" "$binary" --ignored --exact publication_tests::isolated_tmpfs_runs_out_of_space_before_publication
```

Confirm exactly one pass. Record the OS, revision and test count. A failed
pre-publication write must leave no output and allow a fresh attempt. On Unix
an error syncing the parent **after** the rename leaves the completed output
visible. Inspect it before retrying. Reopen state after a state sync error.

## Release limitations

An abrupt exit can leave private staging objects behind. There is no automatic
or secure erasure guarantee. Directory synchronization does not guarantee
power-loss durability of all collection members. Windows uses a handle-based
rename without the Unix parent sync step. Streaming to stdout cannot roll back
bytes already sent. Preserve these limits in release notes.
