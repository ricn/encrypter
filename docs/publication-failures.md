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

## Guest attachment refusal and retry

The [hosted workspace jobs](../.github/workflows/rust.yml) build the opt-in CLI and Desktop test binary and run the [guest disk checks](../tests/guest/test_space.py) on Linux and macOS. The [runner](../tests/guest/check-space.sh) uses a private 8 MiB tmpfs on Linux. It first runs the platform test above and requires exactly one pass. macOS uses a fresh 32 MiB HFS+ image mounted with ownership enabled. Keep the sender home and normal staging folder on the main test volume.

The test leaves about 512 KiB free on the destination. The guest sender checks space for the file plus 1 MiB of overhead, even for a short note.

- The CLI uses a controlling terminal and an enrolled disposable sender with **Include me** off. It must report insufficient destination space, leave stdout and the destination empty, and disclose no key. After the test releases the reserved space, the same path must work.
- The Desktop test selects Guest in a GPUI window. The failed save must leave no file, receipt or key action. The same draft must save on a drive with enough room. A separate [company test](../apps/desktop/src/tests.rs) expires approval while the picker is open, then tests a fresh review with a same-device renewal that extends the old deadline.
- The [terminal tests](../tests/guest/test_share.py) interrupt the CLI at unlock and at the prompt to reveal the key. Only the second interruption leaves an attachment. The retained sender must still recover the complete file. Neither interruption can disclose the key or write attachment bytes to stdout.

To repeat the disk check on macOS, use the [local guest CLI](../infra/reader/README.md#run-the-local-reader), Python 3.12 and `jq`. On an isolated Linux runner mount a fresh **8 MiB** tmpfs as above, build the platform test binary and append `--tmpfs "$scratch" --platform "$binary"` to the last command. Keep the mount empty. Never point a space test at a personal volume.

```sh
desktop=$(cargo test --locked --release -p mooseoft-desktop --features guest-candidate \
  --bin mooseoft-desktop --no-run --message-format=json |
  jq -er 'select(.profile.test and .target.name == "mooseoft-desktop" and .executable) | .executable')
python3 -B tests/guest/test_share.py target/guest-test/mooseoft
python3 -B tests/guest/test_space.py target/guest-test/mooseoft "$desktop"
```

Windows retains the deterministic platform failure tests and the policy and GPUI cases. The small-volume and controlling-terminal checks above are Unix-only. The [browser checks](guest-reader-checks.md#integrated-chrome-and-edge-downloads) measure a separate handoff where the browser owns the destination.

## Release limitations

An abrupt exit can leave private staging objects behind. There is no automatic
or secure erasure guarantee. Directory synchronization does not guarantee
power-loss durability of all collection members. Windows uses a handle-based
rename without the Unix parent sync step. Streaming to stdout cannot roll back
bytes already sent. Preserve these limits in release notes.
