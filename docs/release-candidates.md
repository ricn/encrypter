# Audit a release candidate

The [release-candidate workflow](../.github/workflows/release-candidate.yml) packages the CLI and Desktop on Linux, macOS and Windows. **Keep the packages for testing with disposable data.** The macOS signatures are ad hoc. Windows and Linux packages are unsigned. [Publisher signing](https://github.com/ricn/encrypter/issues/56) and [recovery drills](https://github.com/ricn/encrypter/issues/58) remain open.

## Linux requirements

For the x86-64 CLI and Desktop ZIPs after v0.1.2, use Ubuntu 24.04 LTS or a compatible system with glibc 2.39 or newer. Check with `ldd --version`. Desktop also needs X11 or Wayland and Vulkan. The older v0.1.2 Desktop ZIP needs glibc 2.43.

## Verify a download before opening it

Starting with v0.1.2, a [GitHub artifact attestation](https://docs.github.com/en/actions/concepts/security/artifact-attestations) ties each final ZIP, its CycloneDX SBOM and its platform checksum file to the release workflow and source commit. It establishes build origin. It cannot guarantee the software is secure or establish an operating system publisher identity.

Use a current [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) with GitHub access. Get the expected tag and full commit ID from the independently reviewed merge on `main`. In Bash or Git Bash, set `REVIEWED_SHA` to that commit and `FILE` to the downloaded ZIP path. Run this before extracting or executing the download.

```sh
tag=v0.1.2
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

Pull requests changing the workflow, its scripts or the macOS bundler run offline checks, audit native builds and exercise both clients. Linux builds on a fresh Ubuntu 24.04 runner, checks the glibc versions in both extracted executables, verifies the CLI build report and checks for a visible Desktop window on a private X display. Pull requests keep these ZIPs on the runner. The same checks run before a tag build uploads anything from Linux. Ordinary branch pushes do not trigger packaging.

1. Set the workspace version in `Cargo.toml`, refresh `Cargo.lock` if needed and merge through the normal checks. Both clients must have the same version. Wait for the checks on the intended `main` commit to pass.
2. As the repository owner, push one new version tag pointing at that commit. Use `v` followed by the exact Cargo version, for example `v0.1.0` or `v0.2.0-rc.1`. Creating a local tag alone does not start GitHub Actions.

   ```sh
   git fetch origin main
   git tag -a v0.1.0 "${REVIEWED_SHA:?Set REVIEWED_SHA to the reviewed commit}" -m "Mooseoft Encrypter 0.1.0"
   git push origin refs/tags/v0.1.0
   ```

3. Open **Actions → Release candidate**. The workflow checks the tag against the checked-out commit, its ancestry on `main` and both Cargo versions. It ignores tag updates and deletions. The first write creates an unpublished draft marked **Incomplete build**. Existing releases and drafts for that tag block creation.
4. After the run passes, review the draft in **Releases**. Expect two ZIPs, two CycloneDX SBOMs and one `SHA256SUMS-<target>` per platform, plus `release-manifest.json` and `provenance.jsonl` for the whole release. The final job checks all 17 assets, removes the incomplete label and leaves the release in draft. Publication is a separate manual decision.

Each platform builds each client once with the pinned Rust toolchain, locked dependencies and [cargo-auditable](https://github.com/rust-secure-code/cargo-auditable). It strips symbols, packages the executable and licenses, extracts the ZIP and compares its members with the staged files. It verifies macOS signatures, checks the embedded inventory again and runs `cargo audit bin` on each extracted executable. It checks Desktop's `--version` command and compares the CLI's `about` report with the expected version, build number, commit, target and release profile.

[Public Actions artifacts are downloadable by readers](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts). Each successful platform uploads directly to the run's [draft release](https://docs.github.com/en/rest/releases/releases#list-releases) and checks GitHub's SHA-256 against its local copy. Pull requests have read access only. Only the tag jobs creating, uploading to and checking the draft receive `contents: write`. No production signing credentials are used.

The native jobs pass the verified digests to an isolated tag job. Only this job can request an identity token and write attestations. It creates a single SLSA build provenance statement covering all 15 native files and the deterministic release manifest. **The attestation is public even while the release is a draft.** GitHub and the public Sigstore transparency log retain the filenames, digests and provenance. The statement includes the digest of each SBOM. The package and SBOM contents stay in the draft.

A fresh runner downloads the 15 assets without executing them, checks their hashes and SBOM bindings and verifies the signed subject list. It tests each ZIP with the correct workflow, an incorrect workflow and an altered copy. Only a successful review adds the manifest and signed bundle to the draft. Publishing through GitHub triggers a second, read-only check of the public files. Inspect the **verify-published** job after publication. If any bytes change, including through future publisher signing, regenerate the packages, SBOMs, checksums and provenance on a new reviewed tag. Deleting a draft cannot retract a public transparency record.

**If a job fails**, the draft may be incomplete. Never publish a partial set. Inspect the failed job and draft before retrying. For a transient failure, remove only the failed run's incomplete draft, keep the same tag and rerun **all** jobs as the owner. For a source fix, merge it through review, bump the version and push a new tag. Avoid moving or reusing an existing tag.

## Keep a local set for inspection

Use a clean checkout of the reviewed revision on each target OS. Install the [workspace build prerequisites](../.github/workflows/rust.yml), Git and Python 3.9 or newer. On Ubuntu also install `binutils mesa-vulkan-drivers xvfb xauth xdotool` for the executable and window checks. From the repository root in Bash or Git Bash, use an unused build number.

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
