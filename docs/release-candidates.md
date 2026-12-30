# Audit a release candidate

The [release-candidate workflow](../.github/workflows/release-candidate.yml) packages the CLI and Desktop on Linux, macOS and Windows. The macOS signatures are ad hoc. Windows and Linux packages are unsigned. [Publisher signing](https://github.com/ricn/encrypter/issues/56) remains open. [Recovery drills](#rehearse-recovery) run against published downloads.

## Choose a download

Open [Releases](https://github.com/ricn/encrypter/releases) and choose a version. Releases through v0.1.3 offer ZIPs only. For later versions, choose a [Desktop installer](#install-update-or-remove-desktop) or a portable ZIP. Installers contain Desktop only. The installer uses the same target as its Desktop ZIP with `.dmg`, `-Setup.exe`, `.deb`, `.rpm` or `.pkg.tar.zst` in place of `.zip`.

The CLI ZIP starts with `mooseoft-` followed by the version number. The Desktop ZIP starts with `mooseoft-desktop-`. Match the suffix to your system. For both clients, use the same version, build number and target.

| System | CPU | ZIP suffix |
| --- | --- | --- |
| Linux | ARM64 | `aarch64-unknown-linux-gnu.zip` |
| Linux | x86-64 | `x86_64-unknown-linux-gnu.zip` |
| Windows 11 | ARM64 | `aarch64-pc-windows-msvc.zip` |
| Windows | x64 | `x86_64-pc-windows-msvc.zip` |
| macOS | Apple Silicon | `aarch64-apple-darwin.zip` |

On Linux run `uname -m`. On Windows see **Settings → System → About → System type**. On macOS check **About This Mac** for an Apple chip. Linux and Windows ARM64 packages are new after v0.1.3. Earlier versions have only x86-64 packages for those systems.

## Linux requirements

For downloads after v0.1.2 on either architecture, use Ubuntu 24.04 LTS or a compatible system with glibc 2.39 or newer. Check with `ldd --version`. Desktop also needs an X11 or Wayland session, a working Vulkan driver and a desktop portal with a file chooser. For native credentials, enable a Secret Service provider in your session. A passphrase vault is also available. The older v0.1.2 Desktop ZIP needs glibc 2.43.

## Verify a download before opening it

Starting with v0.1.2, a [GitHub artifact attestation](https://docs.github.com/en/actions/concepts/security/artifact-attestations) ties each download, its CycloneDX SBOM and its target checksum file to the release workflow and source commit. It establishes build origin. It cannot guarantee the software is secure or establish an operating system publisher identity.

Use a current [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) with GitHub access. Check the release tag against the expected commit on `main` and record its full commit ID. In Bash or Git Bash, set `REVIEWED_SHA` to that commit and `FILE` to the downloaded ZIP or installer path. Run this before extracting or executing the download.

```sh
tag=v0.1.3  # Replace with the exact tag for your download.
gh attestation verify "${FILE:?Set FILE to the download path}" \
  --repo ricn/encrypter \
  --signer-workflow ricn/encrypter/.github/workflows/release-candidate.yml \
  --source-ref "refs/tags/$tag" \
  --source-digest "${REVIEWED_SHA:?Set REVIEWED_SHA to the reviewed commit}" \
  --deny-self-hosted-runners
```

Stop on any error or missing proof. An installer’s SBOM appends `.cdx.json` to its full filename. A ZIP’s SBOM replaces `.zip` with `.cdx.json`. Repeat verification for the matching SBOM, `SHA256SUMS-<target>` and `release-manifest.json`. Check the filename and SHA-256 against the verified manifest. The same command works on Windows PowerShell with literal values and the flags on one line. Earlier drafts have no retroactive proof.

For offline verification, save `provenance.jsonl` from the release. On a trusted connected machine, run `gh attestation trusted-root > trusted-root.jsonl`. Transfer that root independently and add `--bundle provenance.jsonl --custom-trusted-root trusted-root.jsonl` to the same verification command. Prefer the online check when available because it also checks the current repository identity.

## Install, update or remove Desktop

[Verify the download](#verify-a-download-before-opening-it) first. Close the app before upgrading. Keep your recovery words and a separate backup. The installers leave profiles, credential stores and user archives in place. They do not update a separately installed CLI.

| System | Installation and upgrade | Removal |
| --- | --- | --- |
| macOS, Apple Silicon | Open the `.dmg`, drag **Mooseoft Encrypter** to **Applications**, replace an earlier copy if present and eject the image. | Move the app from Applications to Trash. |
| Windows x64 or Windows 11 ARM64 | Run the matching `-Setup.exe` as your user. Use the same account and install folder for upgrades. Launch **Mooseoft Encrypter** from Start. | Use **Settings → Apps → Installed apps → Mooseoft Encrypter → Uninstall**. |
| Ubuntu 24.04 or compatible Debian system | `sudo apt install "./$FILE"` for the `.deb` | `sudo apt remove mooseoft-desktop` |
| Fedora 44 or compatible RPM system | `sudo dnf install "./$FILE"` for the `.rpm` | `sudo dnf remove mooseoft-desktop` |
| Arch Linux, Arch Linux ARM or Omarchy | `sudo pacman -U "./$FILE"` for the `.pkg.tar.zst` | `sudo pacman -R mooseoft-desktop` |

For the Linux commands, work in the download directory and set `FILE` to the verified filename without a directory prefix. Launch **Mooseoft Encrypter** from the applications menu or run `/usr/bin/mooseoft-desktop`. A [launcher from a portable ZIP](guides/desktop.md#build-and-launch) can take precedence. Download and verify each new version before repeating the installation command. These packages do not add a repository or an AUR entry. The Arch format is tested with pacman on both architectures. Omarchy’s desktop session needs its own check.

## Create a draft from a version tag

The [guest release hold](guest-release.md) applies to both clients and shared libraries. The [build check](../tests/release_candidate.py) refuses compiled workspace artifacts with `guest-candidate` enabled, including cached dependencies. Keep the local reader and opt-in test binaries out of release packages. Any future activation requires a recorded decision and a reviewed change to this check.

Pull requests changing the workflow, its scripts or the macOS bundler audit all five targets, including Apple Silicon. Pull requests keep all downloads on the runners. Ordinary branch pushes do not trigger packaging.

The workflow checks the Rust host against the expected target, then checks each extracted executable header before launching that client. Linux also checks glibc requirements and looks for a visible Desktop window on a private X display. On ARM64 Linux and Windows 11, the extracted Desktop encrypts synthetic input and the extracted CLI must restore the exact bytes with the same temporary profile. The test uses a private Secret Service session on Linux and the disposable runner account on Windows. A failed exchange blocks upload.

1. Set the workspace version in `Cargo.toml`, refresh `Cargo.lock` if needed and merge through the normal checks. Both clients must have the same version. Wait for the checks on the intended `main` commit to pass.
2. As the repository owner, push one new version tag pointing at that commit. Use `v` followed by the exact Cargo version, for example `v0.1.0` or `v0.2.0-rc.1`. Creating a local tag alone does not start GitHub Actions.

   ```sh
   git fetch origin main
   git tag -a v0.1.0 "${REVIEWED_SHA:?Set REVIEWED_SHA to the reviewed commit}" -m "Mooseoft Encrypter 0.1.0"
   git push origin refs/tags/v0.1.0
   ```

3. Open **Actions → Release candidate**. The workflow checks the tag against the checked-out commit, its ancestry on `main` and both Cargo versions. It ignores tag updates and deletions. One Apple Silicon runner checks the workspace, disposable Keychain and machine policy, then builds and audits both Mac clients and tests the disk image. The workflow creates no draft if the Mac is unavailable or any of these checks fail. The first write creates an unpublished draft marked **Incomplete build**. Existing releases and drafts for that tag block creation. The Mac uploads its verified packages to the draft before Linux and Windows start their four parallel jobs.
4. After the run passes, review the draft in **Releases**. Expect 10 ZIPs, nine installers, 19 CycloneDX SBOMs and five `SHA256SUMS-<target>` files, plus `release-manifest.json` and `provenance.jsonl` for the whole release. The final job checks all 45 assets, removes the incomplete label and leaves the release in draft. Publication is a separate manual decision.

Each target builds each client once with the pinned Rust toolchain, locked dependencies and [cargo-auditable](https://github.com/rust-secure-code/cargo-auditable). It strips symbols, packages the executable and licenses, extracts the ZIP and compares its members with the staged files. It verifies macOS signatures, checks the embedded inventory again and runs `cargo audit bin` on each extracted executable. It checks Desktop's `--version` command and compares the CLI's `about` report with the expected version, build number, commit, target and release profile.

The installers reuse the verified Desktop ZIP payload. macOS mounts the image read-only and tests copying, replacing and removing the signed app in a temporary Applications directory. Windows runs per-user Setup and the uninstaller on a disposable account. Linux uses clean Ubuntu, Fedora and Arch containers on each architecture. Windows and Linux first install a test package labeled `0.0.0` with a marker in place of the executable. The candidate must replace the marker with the exact audited binary. This exercises the installer transaction. It does not simulate an older profile format.

Each check compares installed files with the audited payload and runs the installed executable. The CLI must decrypt an archive created before the upgrade both after upgrading and after removal, with the original identity and credential. On Linux and Windows the installed Desktop must also encrypt a file the CLI can decrypt. For a manual check, repeat with the previous release in a fresh account, verify the launcher and file chooser in the target desktop session, and confirm the same device code and decrypted bytes after each step.

[Public Actions artifacts are downloadable by readers](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts). Each successful native job uploads directly to the run's [draft release](https://docs.github.com/en/rest/releases/releases#list-releases) and checks GitHub's SHA-256 against its local copy. Pull requests have read access only. Only the tag jobs creating, uploading to and checking the draft receive `contents: write`. No production signing credentials are used.

The native jobs pass the verified digests to an isolated tag job. Only this job can request an identity token and write attestations. It creates a single SLSA build provenance statement covering all 43 native files and the deterministic release manifest. **The attestation is public even while the release is a draft.** GitHub and the public Sigstore transparency log retain the filenames, digests and provenance. The statement includes the digest of each SBOM. The package and SBOM contents stay in the draft.

A fresh runner downloads the 43 assets without executing them, checks their hashes, executable architectures and SBOM bindings and verifies the signed subject list. It tests each ZIP and installer with the correct workflow, an incorrect workflow and an altered copy. Only a successful review adds the manifest and signed bundle to the draft. Publishing through GitHub triggers a second, read-only check of the public files. Inspect the **verify-published** job after publication. If any bytes change, including through future publisher signing, regenerate the packages, SBOMs, checksums and provenance on a new reviewed tag. Deleting a draft cannot retract a public transparency record.

**If a job fails**, the draft may be incomplete. Never publish a partial set. Inspect the failed job and draft before retrying. For a transient failure, remove only the failed run's incomplete draft, keep the same tag and rerun **all** jobs as the owner. For a source fix, merge it through review, bump the version and push a new tag. Avoid moving or reusing an existing tag.

## Keep a local set for inspection

Use a clean checkout of the reviewed revision on each target OS. Install the [workspace build prerequisites](../.github/workflows/rust.yml), Git and Python 3.9 or newer. On Linux provide Docker access for disposable package tests. On Ubuntu also install `binutils mesa-vulkan-drivers xvfb xauth xdotool`. For ARM64 Linux add `dbus-daemon gnome-keyring openssl`. Windows installer tests require a disposable GitHub-hosted Windows runner with a graphical session. Use the pull request workflow for a full Windows build. Use `--audit-only` for a local Windows binary audit. Confirm `rustc --print host-tuple` matches the target in the table above, without `.zip`. From the repository root in Bash or Git Bash, use an unused build number.

```sh
bash tests/install-release-tools.sh
export PATH="$PWD/target/release-tools/bin:$PATH"
python3 -B tests/test_release_candidate.py
python3 -B tests/test_release_installers.py
python3 -B tests/test_release_tag.py
python3 -B tests/test_release_provenance.py
export MOOSEOFT_BUILD_NUMBER=55.1
python3 -B tests/release_candidate.py
cd "target/candidates/$(rustc --print host-tuple)-$MOOSEOFT_BUILD_NUMBER"
```

The [runner](../tests/release_candidate.py) keeps both ZIPs, the target’s installers, one [CycloneDX 1.6](https://cyclonedx.org/docs/1.6/json/) `.cdx.json` file per download and `SHA256SUMS`. Each SBOM’s `metadata.component` names its download and records its SHA-256, target and source revision. The executable has a separate file hash under `components`. Keep the complete set together. A local rebuild can have different bytes even at the same revision. Never reuse a previous checksum or SBOM after signing or repackaging.

The [installer](../tests/install-release-tools.sh) puts the tools under `target/release-tools`. Linux uses [nFPM](https://nfpm.goreleaser.com/) for all three formats. Windows uses a portable [Inno Setup](https://jrsoftware.org/isinfo.php) compiler. The script checks the pinned SHA-256 of each tool archive before use. macOS uses the system disk image tools.

The published cargo-auditable 0.7.8 lock predates [serde_json](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) and [rustix](https://rustsec.org/advisories/RUSTSEC-2026-0486.html) fixes, so the installer pins the source archive, updates those dependencies and verifies the resulting lock digest before compiling. It uses a [pinned RustSec revision](https://github.com/rustsec/rustsec/commit/5e1cc17be066e5cc1381c8c0cef20f003a0a3ee3) because the cargo-audit 0.23.0 lock includes yanked and affected dependencies.

When updating pins, inspect the lockfile changes and check each tool's lock with `cargo audit --deny unsound --deny yanked --file PATH`. Return to published locks when they pass. Investigate digest changes before replacing a pin.

## Test the downloaded clients together

Use a fresh account in an ARM64 Linux session or a Windows 11 ARM64 VM. Verify both ZIPs first. Extract them to separate directories. Run the CLI’s `about` command and match **Target** to the ZIP suffix without `.zip`. To check both executables on Linux use `readelf -h` and look for `AArch64`. On Windows use `dumpbin /headers` in a Visual Studio developer shell and look for `AA64 machine (ARM64)`. A successful launch alone can miss x64 emulation.

1. Launch Desktop with `--home PATH` pointing to a new profile directory. Create a test identity and keep its words out of logs.
2. Encrypt a small synthetic file in Desktop. Run `mooseoft --home PATH decrypt sample.moose --out restored.bin` with that same profile.
3. Compare the original with `restored.bin` using `cmp` on Linux or `fc.exe /b` on Windows. Expect identical bytes.
4. Reverse the direction with `mooseoft --home PATH encrypt restored.bin --out return.moose`. Open it in Desktop, check the sender, save to a new path and repeat the comparison. Discard the test account and files.

## Rehearse recovery

After publishing, check **Actions → Packaged recovery** for the release event. Match the tag, source commit, target and both SHA-256 digests in each job summary against the verified manifest. The workflow runs on a fresh account per target. The original profiles, input files and credential session are removed before the second phase. Only the test archives, their expected content digests and the old public device code pass between phases. The second phase uses the public test words and a new vault passphrase or a fresh native store.

For a repeatable comparison, **Run workflow** replays the v0.1.6 baseline on all five targets. Pull requests changing the drill or the recovery guides run the same checks. Publication runs test the newly published release. The [security policy](../SECURITY.md#release-recovery-evidence) lists the client coverage on each system.

Use the [paper recovery guide](guides/recovery.md) and [company recovery guide](guides/company-recovery.md) to reproduce a failure with a fresh test account and synthetic files. Never copy a personal profile or use real recovery words. Keep only the public build details, pass or fail and a description of the affected step. Discard the account and rerun the failing case after a fix.

## Inspect or rescan an archived download

Compare the download and SBOM hashes with a trusted record from the **same build**. A checksum delivered with a download alone cannot establish the publisher. For a draft download, use the matching target's `SHA256SUMS-<target>` in place of `SHA256SUMS`. In the directory containing all downloads and inventories for that target, check the manifest with `sha256sum -c SHA256SUMS` on Linux or Git Bash, or `shasum -a 256 -c SHA256SUMS` on macOS. Stop on any mismatch.

Extract the verified ZIP into an empty directory. Choose the executable inside it and compare its SHA-256 with the corresponding SBOM file entry. The CLI is `mooseoft`, Desktop is `mooseoft-desktop` and Windows adds `.exe`. On macOS, Desktop is `Mooseoft Encrypter.app/Contents/MacOS/Mooseoft Encrypter`.

Run these commands from a trusted directory with the audit tools on `PATH`. They inspect the binary without launching it.

```sh
binary='/path/to/extracted/mooseoft'
rust-audit-info "$binary" | python3 -m json.tool
cargo audit --deny unsound --deny yanked bin --max-binary-size 268435456 "$binary"
```

Repeat on the **original extracted executable** after a new advisory. Allow the scanner to refresh RustSec. Require successful metadata extraction and a successful scan. Check native advisories separately against the vendored versions in the SBOM. Review maintenance warnings under the [dependency policy](../CONTRIBUTING.md#check-dependency-advisories). Report suspected vulnerabilities [privately](../SECURITY.md#reporting-a-vulnerability).

## Interpret the inventory

- Stable Cargo metadata can include optional dependencies used by other targets or workspace members. The [release tool patch](../compat/cargo-auditable/client-tree.patch) uses the selected client's locked `cargo tree` for the native target, including normal dependencies, build dependencies and procedural macros. The installer verifies the patched source digest. Remove the patch once stable Cargo supplies the build graph directly to cargo-auditable.
- The [packager](../tests/release_candidate.py) independently checks Cargo's compiler records, including cached artifacts. Every compiled package must be in the locked target resolution. The embedded names, versions, sources and root must match the compiled set exactly. Missing, extra or duplicate packages fail the build. Packages resolved but never compiled stay out of both the binary inventory and the SBOM. The extracted binary still has to pass the complete RustSec scan.
- The CLI must compile the local `compat/rpassword` patch. Desktop has no local patches. Its compiled GPUI and Kit crates, including the `gpui-pre-macros` procedural macro, have crates.io package URLs. The old `gpui-pre` forwarding crate is gone. Raw Cargo messages, environment variables and absolute checkout paths stay out of the SBOM.
- Windows Desktop uses the native `vswhom` helper to locate Visual Studio while building GPUI resources. Its SBOM entry has `scope: excluded` because only the build tool uses it.
- The runner checks Cargo's static link directives against reviewed provider versions for AWS-LC, libdbus, FreeType and the Wayland logging helpers. Recheck the upstream version declarations in the locked crates when updating these mappings. On Apple Silicon, Desktop must link the `device_camera` library built from [camera.m](../apps/desktop/src/device_code/camera.m). The inventory records it with the Desktop version. Desktop adds the embedded font, SVGs, icon set and renderer shaders. The package inventory also covers notices, macOS resources, the Linux desktop entry and the Inno Setup runtime in Windows installers. Review new native code and assets when changing build scripts or packaging. The list excludes system libraries and does not establish which individual functions the linker retained.
