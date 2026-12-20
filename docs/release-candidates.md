# Audit a release candidate

The [release-candidate workflow](../.github/workflows/release-candidate.yml) packages the CLI and Desktop on Linux, macOS and Windows. The macOS signatures are ad hoc. Windows and Linux packages are unsigned. [Publisher signing](https://github.com/ricn/encrypter/issues/56) remains open. [Recovery drills](#rehearse-recovery) run against published downloads.

## Choose a download

Open [Releases](https://github.com/ricn/encrypter/releases) and choose a version. The CLI ZIP starts with `mooseoft-` followed by the version number. The Desktop ZIP starts with `mooseoft-desktop-`. Match the suffix to your system. For both clients, use the same version, build number and target.

| System | CPU | ZIP suffix |
| --- | --- | --- |
| Linux | ARM64 | `aarch64-unknown-linux-gnu.zip` |
| Linux | x86-64 | `x86_64-unknown-linux-gnu.zip` |
| Windows 11 | ARM64 | `aarch64-pc-windows-msvc.zip` |
| Windows | x64 | `x86_64-pc-windows-msvc.zip` |
| macOS | Apple Silicon | `aarch64-apple-darwin.zip` |

On Linux run `uname -m`. On Windows see **Settings → System → About → System type**. On macOS check **About This Mac** for an Apple chip. Linux and Windows ARM64 packages are new after v0.1.3. Earlier versions have only x86-64 packages for those systems.

## Linux requirements

For CLI and Desktop ZIPs after v0.1.2 on either architecture, use Ubuntu 24.04 LTS or a compatible system with glibc 2.39 or newer. Check with `ldd --version`. Desktop also needs X11 or Wayland and Vulkan. The older v0.1.2 Desktop ZIP needs glibc 2.43.

## Verify a download before opening it

Starting with v0.1.2, a [GitHub artifact attestation](https://docs.github.com/en/actions/concepts/security/artifact-attestations) ties each final ZIP, its CycloneDX SBOM and its target checksum file to the release workflow and source commit. It establishes build origin. It cannot guarantee the software is secure or establish an operating system publisher identity.

Use a current [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) with GitHub access. Check the release tag against the expected commit on `main` and record its full commit ID. In Bash or Git Bash, set `REVIEWED_SHA` to that commit and `FILE` to the downloaded ZIP path. Run this before extracting or executing the download.

```sh
tag=v0.1.3  # Replace with the exact tag for your download.
gh attestation verify "${FILE:?Set FILE to the download path}" \
  --repo ricn/encrypter \
  --signer-workflow ricn/encrypter/.github/workflows/release-candidate.yml \
  --source-ref "refs/tags/$tag" \
  --source-digest "${REVIEWED_SHA:?Set REVIEWED_SHA to the reviewed commit}" \
  --deny-self-hosted-runners
```

Stop on any error or missing proof. Repeat for the matching `.cdx.json`, `SHA256SUMS-<target>` and `release-manifest.json`. Check the filename and SHA-256 against the verified manifest. The same command works on Windows PowerShell with literal values and the flags on one line. Earlier drafts have no retroactive proof.

For offline verification, save `provenance.jsonl` from the release. On a trusted connected machine, run `gh attestation trusted-root > trusted-root.jsonl`. Transfer that root independently and add `--bundle provenance.jsonl --custom-trusted-root trusted-root.jsonl` to the same verification command. Prefer the online check when available because it also checks the current repository identity.

## Create a draft from a version tag

Pull requests changing the workflow, its scripts or the macOS bundler exercise the same five native targets as a tag build. Pull requests keep ZIPs on the runners. Ordinary branch pushes do not trigger packaging.

The workflow checks the Rust host against the expected target, then checks each extracted executable header before launching that client. Linux also checks glibc requirements and looks for a visible Desktop window on a private X display. On ARM64 Linux and Windows 11, the extracted Desktop encrypts synthetic input and the extracted CLI must restore the exact bytes with the same temporary profile. The test uses a private Secret Service session on Linux and the disposable runner account on Windows. A failed exchange blocks upload.

1. Set the workspace version in `Cargo.toml`, refresh `Cargo.lock` if needed and merge through the normal checks. Both clients must have the same version. Wait for the checks on the intended `main` commit to pass.
2. As the repository owner, push one new version tag pointing at that commit. Use `v` followed by the exact Cargo version, for example `v0.1.0` or `v0.2.0-rc.1`. Creating a local tag alone does not start GitHub Actions.

   ```sh
   git fetch origin main
   git tag -a v0.1.0 "${REVIEWED_SHA:?Set REVIEWED_SHA to the reviewed commit}" -m "Mooseoft Encrypter 0.1.0"
   git push origin refs/tags/v0.1.0
   ```

3. Open **Actions → Release candidate**. The workflow checks the tag against the checked-out commit, its ancestry on `main` and both Cargo versions. It ignores tag updates and deletions. The first write creates an unpublished draft marked **Incomplete build**. Existing releases and drafts for that tag block creation.
4. After the run passes, review the draft in **Releases**. Expect two ZIPs, two CycloneDX SBOMs and one `SHA256SUMS-<target>` per target, plus `release-manifest.json` and `provenance.jsonl` for the whole release. The final job checks all 27 assets, removes the incomplete label and leaves the release in draft. Publication is a separate manual decision.

Each target builds each client once with the pinned Rust toolchain, locked dependencies and [cargo-auditable](https://github.com/rust-secure-code/cargo-auditable). It strips symbols, packages the executable and licenses, extracts the ZIP and compares its members with the staged files. It verifies macOS signatures, checks the embedded inventory again and runs `cargo audit bin` on each extracted executable. It checks Desktop's `--version` command and compares the CLI's `about` report with the expected version, build number, commit, target and release profile.

[Public Actions artifacts are downloadable by readers](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts). Each successful native job uploads directly to the run's [draft release](https://docs.github.com/en/rest/releases/releases#list-releases) and checks GitHub's SHA-256 against its local copy. Pull requests have read access only. Only the tag jobs creating, uploading to and checking the draft receive `contents: write`. No production signing credentials are used.

The native jobs pass the verified digests to an isolated tag job. Only this job can request an identity token and write attestations. It creates a single SLSA build provenance statement covering all 25 native files and the deterministic release manifest. **The attestation is public even while the release is a draft.** GitHub and the public Sigstore transparency log retain the filenames, digests and provenance. The statement includes the digest of each SBOM. The package and SBOM contents stay in the draft.

A fresh runner downloads the 25 assets without executing them, checks their hashes, executable architectures and SBOM bindings and verifies the signed subject list. It tests each ZIP with the correct workflow, an incorrect workflow and an altered copy. Only a successful review adds the manifest and signed bundle to the draft. Publishing through GitHub triggers a second, read-only check of the public files. Inspect the **verify-published** job after publication. If any bytes change, including through future publisher signing, regenerate the packages, SBOMs, checksums and provenance on a new reviewed tag. Deleting a draft cannot retract a public transparency record.

**If a job fails**, the draft may be incomplete. Never publish a partial set. Inspect the failed job and draft before retrying. For a transient failure, remove only the failed run's incomplete draft, keep the same tag and rerun **all** jobs as the owner. For a source fix, merge it through review, bump the version and push a new tag. Avoid moving or reusing an existing tag.

## Keep a local set for inspection

Use a clean checkout of the reviewed revision on each target OS. Install the [workspace build prerequisites](../.github/workflows/rust.yml), Git and Python 3.9 or newer. On Ubuntu also install `binutils mesa-vulkan-drivers xvfb xauth xdotool`. For ARM64 Linux add `dbus-daemon gnome-keyring openssl`. On Windows ARM64 use a disposable Windows 11 VM account with a graphical session. Confirm `rustc --print host-tuple` matches the target in the table above, without `.zip`. From the repository root in Bash or Git Bash, use an unused build number.

```sh
bash tests/install-release-tools.sh
export PATH="$PWD/target/release-tools/bin:$PATH"
python3 -B tests/test_release_candidate.py
python3 -B tests/test_release_tag.py
python3 -B tests/test_release_provenance.py
export MOOSEOFT_BUILD_NUMBER=55.1
python3 -B tests/release_candidate.py
cd "target/candidates/$(rustc --print host-tuple)-$MOOSEOFT_BUILD_NUMBER"
```

The [runner](../tests/release_candidate.py) keeps a ZIP and a [CycloneDX 1.6](https://cyclonedx.org/docs/1.6/json/) `.cdx.json` file per client, plus `SHA256SUMS`. The SBOM's `metadata.component` names the ZIP and records its SHA-256, target and source revision. The executable has a separate file hash under `components`. Keep all five files together. A local rebuild can have different bytes even at the same revision. Never reuse a previous checksum or SBOM after signing or repackaging.

The [installer](../tests/install-release-tools.sh) puts the tools under `target/release-tools`. The published cargo-auditable 0.7.8 lock predates [serde_json](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) and [rustix](https://rustsec.org/advisories/RUSTSEC-2026-0486.html) fixes, so the installer pins the source archive, updates those dependencies and verifies the resulting lock digest before compiling. It uses a [pinned RustSec revision](https://github.com/rustsec/rustsec/commit/5e1cc17be066e5cc1381c8c0cef20f003a0a3ee3) because the cargo-audit 0.23.0 lock includes yanked and affected dependencies.

When updating pins, inspect the lockfile changes and check each tool's lock with `cargo audit --deny unsound --deny yanked --file PATH`. Return to published locks when they pass. Investigate digest changes before replacing a pin.

## Test the downloaded clients together

Use a fresh account in an ARM64 Linux session or a Windows 11 ARM64 VM. Verify both ZIPs first. Extract them to separate directories. Run the CLI’s `about` command and match **Target** to the ZIP suffix without `.zip`. To check both executables on Linux use `readelf -h` and look for `AArch64`. On Windows use `dumpbin /headers` in a Visual Studio developer shell and look for `AA64 machine (ARM64)`. A successful launch alone can miss x64 emulation.

1. Launch Desktop with `--home PATH` pointing to a new profile directory. Create a test identity and keep its words out of logs.
2. Encrypt a small synthetic file in Desktop. Run `mooseoft --home PATH decrypt sample.moose --out restored.bin` with that same profile.
3. Compare the original with `restored.bin` using `cmp` on Linux or `fc.exe /b` on Windows. Expect identical bytes.
4. Reverse the direction with `mooseoft --home PATH encrypt restored.bin --out return.moose`. Open it in Desktop, check the sender, save to a new path and repeat the comparison. Discard the test account and files.

## Rehearse recovery

After publishing, check **Actions → Packaged recovery** for the release event. Match the tag, source commit, target and both SHA-256 digests in each job summary against the verified manifest. The workflow runs on a fresh account per target. The original profiles, input files and credential session are removed before the second phase. Only the test archives, their expected content digests and the old public device code pass between phases. The second phase uses the public test words and a new vault passphrase or a fresh native store.

For a repeatable comparison, **Run workflow** replays the v0.1.3 baseline on its three original targets. Pull requests changing the drill or the recovery guides run that same baseline. New publication runs include ARM64 Linux and Windows. The [security policy](../SECURITY.md#release-recovery-evidence) lists the client coverage on each system.

Use the [paper recovery guide](guides/recovery.md) and [company recovery guide](guides/company-recovery.md) to reproduce a failure with a fresh test account and synthetic files. Never copy a personal profile or use real recovery words. Keep only the public build details, pass or fail and a description of the affected step. Discard the account and rerun the failing case after a fix.

## Inspect or rescan an archived download

Compare the ZIP and SBOM hashes with a trusted record from the **same build**. A checksum delivered with a download alone cannot establish the publisher. For a draft download, use the matching target's `SHA256SUMS-<target>` in place of `SHA256SUMS`. In the directory containing both packages and inventories, check the manifest with `sha256sum -c SHA256SUMS` on Linux or Git Bash, or `shasum -a 256 -c SHA256SUMS` on macOS. Stop on any mismatch.

Extract the verified ZIP into an empty directory. Choose the executable inside it and compare its SHA-256 with the corresponding SBOM file entry. The CLI is `mooseoft`, Desktop is `mooseoft-desktop` and Windows adds `.exe`. On macOS, Desktop is `Mooseoft Encrypter.app/Contents/MacOS/Mooseoft Encrypter`.

Run these commands from a trusted directory with the audit tools on `PATH`. They inspect the binary without launching it.

```sh
binary='/path/to/extracted/mooseoft'
rust-audit-info "$binary" | python3 -m json.tool
cargo audit --deny unsound --deny yanked bin --max-binary-size 268435456 "$binary"
```

Repeat on the **original extracted executable** after a new advisory. Allow the scanner to refresh RustSec. Require successful metadata extraction and a successful scan. Check native advisories separately against the vendored versions in the SBOM. Review maintenance warnings under the [dependency policy](../CONTRIBUTING.md#check-dependency-advisories). Report suspected vulnerabilities [privately](../SECURITY.md#reporting-a-vulnerability).

## Interpret the inventory

- Stable Cargo can resolve extra optional crates across a workspace. The embedded names, versions, sources and root must match the locked target graph without development edges. Every package Cargo reports compiling for this client must occur in that graph. The SBOM lists the compiled packages, including build tools and procedural macros. The scanner can also flag resolution-only crates. Check their actual use before assessing impact.
- The CLI must compile the local `compat/rpassword` patch and Desktop must compile `compat/gpui-pre`. The SBOM identifies them as local to the source revision. Registry packages have Cargo package URLs. Raw Cargo messages, environment variables and absolute checkout paths stay out of the SBOM.
- Windows Desktop uses the native `vswhom` helper to locate Visual Studio while building GPUI resources. Its SBOM entry has `scope: excluded` because only the build tool uses it.
- The runner checks Cargo's static link directives against reviewed provider versions for AWS-LC, libdbus, FreeType and the Wayland logging helpers. Recheck the upstream version declarations in the locked crates when updating these mappings. Desktop adds the embedded font, SVGs, icon set and renderer shaders. The package inventory also covers notices and macOS resources. Review new native code and assets when changing build scripts or packaging. The list excludes system libraries and does not establish which individual functions the linker retained.
