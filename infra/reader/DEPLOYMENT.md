# Guest reader deployment rehearsal

**Local testing only.** [#176](https://github.com/ricn/encrypter/issues/176) prepares the two static packages for review. The [release decision](../../docs/guest-release.md) still holds public activation. The existing [download demo](../open/README.md) at `open.mooseoft.com` cannot accept an attachment. Leave its Worker, route and settings unchanged. The new configuration has no route, account ID, bindings, server code, preview URL or workers.dev endpoint. No CI job publishes either package.

## Build and verify

Use the repository root and the [pinned reader environment](README.md#run-the-local-reader), including the checked ZXing-C++ archive. Build the ordinary loopback preview first. For the rehearsal install the [exchange dependencies](../../docs/formats/interop-guest-v1.md#integrated-client-exchange), Playwright 1.58.0 with the three browsers, OpenSSL with `-addext`, Node and npm. The recorded run used Node 26.13.1. Install Wrangler once outside the upload directory.

```sh
tools="$PWD/target/reader-tools"
npm install --prefix "$tools" --ignore-scripts --no-audit --no-fund --save-exact wrangler@4.177.0
export PATH="$tools/node_modules/.bin:$PATH"
export CARGO_NET_OFFLINE=true
python3 -B infra/reader/test_build.py
python3 -B infra/reader/build.py --check
```

For a new trial choose a **fresh** output directory. Staging refuses to overwrite a retained version. If using the retained builds, skip these two build commands and use the checks below.

```sh
python3 -B infra/reader/build.py --stage target/guest-deployment/reader
python3 -B infra/reader/build.py --stage target/guest-deployment/hold --hold
```

Each command prints the SHA-256 of that package’s `SHA256SUMS`. Record it outside the package with the source revision, review decision and deployment version. The [packager](deployment.py) includes the base commit and a digest over sorted relative paths and file hashes so a modified checkout is distinguishable. The candidate records the Rust toolchain, lockfile, Python, CMake, Emscripten and decoder identity. The fallback needs only the Python build sources and Git. For a release repeat from an independently checked out approved commit and compare the results before any upload.

- Only `site/index.html` and `site/_headers` belong in the static asset directory. Cloudflare [applies the header rules](https://developers.cloudflare.com/workers/static-assets/headers/) to asset responses. Retain the matching `wrangler.json`, `provenance.json` and `SHA256SUMS` outside it. Reject extra files, symlinks, missing inputs or changed hashes.
- The candidate embeds the code and both Wasm modules. The HTML, CSS and startup script carry a common revision. The response exposes it in `X-Mooseoft-Reader`. The browser requires the bare root address, a matching revision and a ready verification worker before enabling input. The CSP pins inline code and style, permits local Blob workers and blocks connections, forms and framing. Only explicit Scan requests video. The hold page has no script, worker, camera or inputs.
- A host can observe ordinary startup metadata including IP address, time, hostname, request path and browser headers. Avoid parent-domain cookies, injected scripts, analytics, network error reporting and edge transformations. Never put a reference, key, filename or other share data into a URL. See the [reader trust boundary](../../docs/threat-model.md#trust-in-the-reader-and-local-devices). A compromised distributor could replace the page, policy and any checks it serves. Compare delivered bytes against an independently retained digest.

## Verify the retained pair and exercise rollback

These example digests identify the [30 December test builds](../../docs/guest-release.md#build-identity-and-delivery). For a different revision or toolchain use its separately recorded values. The checks below do not require a login.

```sh
reader=target/guest-deployment/reader
hold=target/guest-deployment/hold
reader_id=e3801a42d39d699b70c03f4cf8ccfe218a3f736735bd8d305c6a8b68c2584717
hold_id=0aa8c7a29c2f6ec0e8207bd213b500ad5d7e3ab7e79121690483a7cff85d1d11
python3 -B infra/reader/build.py --stage "$reader" --check
python3 -B infra/reader/build.py --stage "$hold" --hold --check
python3 -B infra/reader/deployment.py "$reader" "$reader_id"
python3 -B infra/reader/deployment.py "$hold" "$hold_id"
for engine in chrome firefox webkit; do
  python3 -B tests/guest/test_deployment.py "$engine" "$reader" "$reader_id" "$hold" "$hold_id"
done
```

The [drill](../../tests/guest/test_deployment.py) uses a temporary copy, disposable profile, local certificate and Wrangler 4.177.0 in dry-run and local modes. It checks the candidate, switches to the hold page, then restores the exact retained candidate at the same loopback HTTPS address. Every step checks the body, MIME type and headers, rejects unexpected cookies or reporting, checks 404 for private files and unknown paths and expects 405 for POST. A fresh browser confirms the hold page has no input. After restoration the server stops **before** the guest file or key is selected. The browser verifies the synthetic company attachment and downloads exactly 65,537 bytes after approval. Repeat the broader [privacy tests](../../docs/guest-reader-checks.md#reproduce) for browser history and application storage.

## Permission review for a future release

The local configuration needs no cloud credentials. The following is the proposed permission split for the dedicated reader. Live account membership, tokens, zone settings, hostname ownership and publisher approval remain unverified. Confirm effective access against [Cloudflare’s Workers role table](https://developers.cloudflare.com/workers/authorization/workers/) at release time.

| Task | Access to review |
| --- | --- |
| Build, CI and rehearsal | No cloud permissions or deployment secrets. Use the pinned local tools and retain the evidence privately. |
| Create the dedicated Worker | An account administrator with product-level Workers Admin provisions the reviewed Worker once. Verify the name is unused and record its ID. |
| Publish or restore versions | Scope the authorized publisher to Editor on this Worker only. Keep deployments separate from routing and disable [version URLs](https://developers.cloudflare.com/workers/versions-and-deployments/version-urls/) and [workers.dev](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/). |
| Connect or remove the reviewed hostname | A separate routing operator needs Editor on this Worker and Workers Routes Write on the affected zone. Check the existing route and require a reviewed migration if the proposed hostname is occupied. |
| Verify the result | A separate reviewer compares public HTTPS responses to the retained inventory. Record version IDs, reviewers, timestamps and sanitized counts. Keep credentials, traces, camera data and guest inputs out of evidence. |

Before activation resolve #174 and the independent release review. Approve a fixed HTTPS root and update Desktop’s [delivery address](../../apps/desktop/src/guest_delivery.rs), the local-test wording and the guest guide together. Review all resulting hashes again. Confirm certificate, HTTP redirect, no extra routes, no cookies or response injection and network error logging off. Test under the final hostname using synthetic data. A successful local drill cannot establish those live settings.

## Recovery on an approved origin

1. Stop promotion. Identify the affected version, previous approved version and inventory from the independent record. Verify the retained package with `deployment.py` before using it. When trust in the account is in doubt, have the routing operator disable the affected route and investigate first.
2. Use [Workers rollback](https://developers.cloudflare.com/workers/versions-and-deployments/rollbacks/) on the dedicated reader to restore the previous approved version for all traffic. If there is no approved reader version, switch to a verified hold version or disable the route. Keep the synthetic demo separate.
3. Recheck routing, permissions, certificate, reporting and cache settings separately. Purge stale intermediary caches as necessary. Compare the page and headers externally to the saved version, check rejects and offline behavior in a fresh profile and record the outcome. A rollback cannot replace code in already-open tabs, recover disclosed keys or recall files. Close old tabs and reopen after verification.
