# Synthetic guest download deployment

[open.mooseoft.com](https://open.mooseoft.com/) serves a public test of WebAssembly startup and offline downloads. Keep this Worker limited to generated samples. It has no guest reader, file or key inputs, QR scanner, upload handler, application storage or analytics. It does not qualify a browser for release or resolve [#174](https://github.com/ricn/encrypter/issues/174) or [#176](https://github.com/ricn/encrypter/issues/176).

## Try it

1. Use a disposable download folder. Open the root URL without any query or fragment. Wait for **Ready for offline use**, then disconnect with the tab still open. Reloading needs a connection.
2. Select each **Download** once. Both suggest the same randomly generated name for this tab. The browser may prompt, rename, replace, cancel or fail. The page can confirm only that it issued a request.
3. Check the saved bytes independently. The empty file has zero bytes. The 4 MiB sample contains bytes 0 through 255 repeated 16,384 times. Its SHA-256 is `2b07811057df887086f06a67edc6ebf911de8b6741156e7a2eb1416a4b8b1b2e`.

## Delivery and trust

The browser requests the HTML, a same-origin script for a dedicated worker and a 78-byte Wasm module. Cloudflare sees ordinary startup metadata such as IP address, time, hostname, paths, request headers and browser information. DNS resolvers can see the hostname. A dedicated origin still shares the parent domain. Avoid parent-domain cookies and never put user data in the URL.

The HTML embeds the reviewed app script, styling and desktop mark. The response policy pins the inline script and style. Before creating the Blob worker the app checks MIME types and SHA-256 filenames, then adds a policy blocking connections. The worker runs only the fixed-size [sample generator](sample.wat). The page verifies its result, terminates the worker and enables one request per sample. No service worker is registered. Browser download history and saved files may persist.

These checks catch incomplete or mixed builds. Anyone controlling the origin, DNS, edge configuration or deployment credentials could replace the HTML and its checks together. Verify the source and build independently. Treat any unexpected reporting headers, cookies, injected resources or outbound traffic as a blocker for real inputs.

## Build and check locally

Use a clean checkout, Node with npm, Python 3.12 and a disposable Python environment. Run from the repository root. The following installs tools under the ignored target directory. Nothing from node_modules is shipped. Chrome and Edge use locally installed channels. Skip unavailable channels and record omissions.

```sh
tools="$PWD/target/open-tools"
npm install --prefix "$tools" --ignore-scripts --no-fund --save-exact wabt@1.0.39 wrangler@4.177.0
export PATH="$tools/node_modules/.bin:$PATH"
export WRANGLER_SEND_METRICS=false
python3 -m venv "$tools/venv"
. "$tools/venv/bin/activate"
python3 -m pip install playwright==1.58.0
python3 -m playwright install firefox webkit
python3 -B infra/open/test_build.py
python3 -B infra/open/build.py
python3 -B infra/open/build.py --check
shasum -a 256 target/open-synthetic/SHA256SUMS
wrangler deploy --cwd infra/open --no-autoconfig --dry-run
wrangler dev --cwd infra/open --local --ip 127.0.0.1 --port 8787 --no-live-reload
```

The build refuses an existing output directory. Move a previous `target/open-synthetic` aside before rebuilding. The build normalizes text inputs to UTF-8 with LF line endings. Wrangler's build command compares a fresh compilation byte for byte with every staged file and the SHA-256 inventory outside `site/`. Keep Wrangler's working directory at `infra/open` so its preflight and local state stay there.

In a second terminal at the root, run the browser checks with Python assertions enabled. Each uses a disposable profile and download directory. The HTTP preflight rejects redirects before following them.

```sh
for browser in chrome msedge firefox webkit
do
  target/open-tools/venv/bin/python -B infra/open/check.py "$browser" http://127.0.0.1:8787
done
```

The checks compare served bytes and headers, simulate missing, changed and mistyped assets, probe the connection restriction and compare both offline files. They also check request counts, cookies, local and session storage and service worker registration. The final reporting check runs separately so a provider-added header cannot hide the download result.

## Publish the synthetic site

Use an authorized maintainer session and verify the active zone and dedicated Worker first. On first deployment confirm the hostname and Worker name are unused. For subsequent deployments confirm the existing custom domain belongs to this Worker, record its current version and preserve the matching source and inventory. Stop if Wrangler proposes replacing another route or record. Keep the main site separate and leave previews and workers.dev disabled. Confirm zone-wide Network Error Logging remains off before publication. A Worker rollback cannot change this zone setting.

After local checks, use a temporary Wrangler configuration directory. Keep credentials and logs outside the checkout. The scopes below cover account identification, zone lookup, Worker deployment and domain routing. They can affect other Workers too. Never share credentials with the page or store them in the repository.

```sh
export XDG_CONFIG_HOME="$(mktemp -d)"
export WRANGLER_LOG_PATH="$XDG_CONFIG_HOME/logs"
wrangler login --device --scopes account:read user:read zone:read workers_scripts:write workers_routes:write
wrangler whoami
wrangler deploy --cwd infra/open --no-autoconfig --message "Synthetic download test only - $(git rev-parse --short HEAD)"
wrangler deployments list --cwd infra/open
```

Record the version ID and manifest hash. Check that the [custom domain](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/) serves a valid certificate and redirects HTTP to HTTPS. Repeat the browser loop against `https://open.mooseoft.com`. Verify unknown paths and `/_headers` return 404 and an empty POST to the root returns 405. Confirm the main site is unchanged. Run `wrangler logout` in the same temporary environment when finished and discard that directory. There is no automatic production deployment.

## Recover

If the first version is unsafe, remove only the `open.mooseoft.com` custom domain from `mooseoft-open-synthetic` under Workers & Pages → Settings → Domains & Routes. Verify it no longer serves the affected build. Never point it at the main site.

For later versions use [Cloudflare rollback](https://developers.cloudflare.com/workers/versions-and-deployments/rollbacks/) to restore the previous verified synthetic version. Review the target and confirm the prompt.

```sh
wrangler deployments list --cwd infra/open
wrangler rollback "$previous_version" --cwd infra/open --message "Restore verified synthetic build"
```

Rebuild from the recorded revision in a fresh checkout. Compare its inventory to the preserved one, then repeat HTTPS and browser checks with that build. If the version is unavailable, redeploy the verified checkout through the same preflight. Existing tabs can keep running their loaded code. Close them and reopen after recovery. Deployment rollback does not revert DNS or zone settings.

## First deployment evidence · 30 December 2026

| Item | Observed value |
| --- | --- |
| Source for the deployed assets | `a0d364b83442442ac6138d117989004d38005f65` |
| SHA-256 of `SHA256SUMS` | `d8f16c504955ec74a193a8b2c2227cbae14a256d9fc4c20eb0566f818c642d55` |
| SHA-256 of the HTTPS page | `c432e7f4e13bfebf6073a342629a53aca72570e07a6da120373dd69b5ae4df72` |
| Worker version | `c5dd2148-421a-4d90-aff2-042e2c6d42e4` at 100% on the synthetic Worker only |
| Hosting | TLS 1.3, HTTP 301 to HTTPS, three matching public assets, hidden inventory and header file, unknown path 404, POST 405, no bindings, previews and workers.dev disabled |
| Browsers | Chrome 159.0.8154.113, Edge 159.0.4402.72, Playwright Firefox 146.0.1 and WebKit 26.0 on macOS |
| Recovery drill | Served a changed HTML build on loopback, rebuilt the original from a clean source archive, matched its inventory and rechecked both downloads in Chrome. No public rollback performed. |

All four browsers passed local checks. Against HTTPS they rejected missing or mixed assets, blocked a connection after startup and delivered both exact samples offline. During DNS propagation the test processes connected to the authoritative IP addresses while retaining the hostname and TLS verification. Browser automation used disposable profiles and accepted downloads. It does not cover physical devices, retail Safari, user settings or real guest verification.

**Reporting check resolved on 30 December.** Cloudflare initially added `NEL` and `Report-To` to public responses, causing the live check to fail. With maintainer approval, we disabled [Network Error Logging](https://developers.cloudflare.com/network-error-logging/) for the entire `mooseoft.com` zone and confirmed the saved setting after reloading the dashboard. Across both advertised IPv4 addresses, all 22 responses checked on the apex, `www` and `open` omitted `NEL`, `Report-To` and `Reporting-Endpoints`. This included HTTP redirects, HTTPS assets and rejected requests. All four browsers passed the complete HTTPS check in fresh profiles after this change. The prior policy advertised a seven-day lifetime. Fresh profiles cannot establish when a previously visiting browser discards its cached policy. Recheck before any real guest release.
