# Guest reader deployment and cutover runbook

This runbook covers deploying the static guest reader Worker (`mooseoft-guest-reader`) to `https://open.mooseoft.com/` for the closed beta, verifying the live HTTPS origin with [`check_live.py`](check_live.py), rolling back immediately, and running the offline loopback rehearsal.

The staged `wrangler.json` intentionally has no route, account ID, bindings, server code, preview URL, or `workers.dev` endpoint (`not_found_handling: "none"`). For **closed beta only**, [`.github/workflows/guest-reader-beta.yml`](../../.github/workflows/guest-reader-beta.yml) automates building and deploying `mooseoft-guest-reader` from `main` using a `main`-restricted GitHub Environment. **Production GA keeps the no-CI-credentials rule:** formal GA release gates ([#174](https://github.com/ricn/encrypter/issues/174), [#188](https://github.com/ricn/encrypter/issues/188), [#189](https://github.com/ricn/encrypter/issues/189), and the [release record](../../docs/guest-release.md)) still require manual, separated-role publishing with no CI deployment secrets (remove the `guest-reader-beta` environment secrets before GA).

## Closed-beta CI deploy (recommended)

[`.github/workflows/guest-reader-beta.yml`](../../.github/workflows/guest-reader-beta.yml) runs on pushes to `main` that touch reader inputs and on manual **Run workflow** (`target: reader` or `target: hold`):

- **No PR access to secrets:** the workflow has no `pull_request` trigger, enforces `github.repository == 'ricn/encrypter' && github.ref == 'refs/heads/main'`, uses minimal `contents: read` permissions, and isolates credentials inside GitHub Environment `guest-reader-beta`.
- **Safe before setup:** while `CLOUDFLARE_API_TOKEN` or `CLOUDFLARE_ACCOUNT_ID` is unset, the workflow skips cleanly with a notice and exits green.
- **Automatic `--hold` bootstrap:** on the very first deploy (when `mooseoft-guest-reader` has no existing deployments), [`ci_deploy.py`](ci_deploy.py) detects the empty Worker and deploys `--hold` before the reader so `wrangler rollback` always has an inert fallback.
- **No route changes in CI:** Custom Domains stay outside CI; `wrangler.json` remains unrouted.
- **Cutover-aware live check:** [`ci_deploy.py`](ci_deploy.py) runs [`check_live.py`](check_live.py) against `https://open.mooseoft.com/` only once the domain emits `X-Mooseoft-Reader`, so deploys succeed before the one-time dashboard cutover and verify automatically afterward.

### One-time setup (phone-friendly)

Because `ricn/encrypter` is a **public** repository, GitHub Environments, environment secrets, and branch protection rules (`main` only) work on all GitHub plans, including GitHub Free.

1. **Create a scoped Cloudflare API token:** in Cloudflare Dashboard → **My Profile → API Tokens → Create Token → Create Custom Token**:
   - Permission: **Account → Workers Scripts → Edit** (only this permission is needed; no Zone or Routes scope).
   - Account Resources: **Include → your `mooseoft.com` account**.
   - Copy the token, and copy your 32-character **Account ID** from **Workers & Pages → Overview**.
2. **Create the `guest-reader-beta` GitHub Environment:** in GitHub → **`ricn/encrypter` → Settings → Environments → New environment**:
   - Name: `guest-reader-beta`.
   - **Deployment branches and tags:** select **Selected branches and tags** → add `main`.
   - **Environment secrets:** add `CLOUDFLARE_API_TOKEN` (the token) and `CLOUDFLARE_ACCOUNT_ID` (the 32-char Account ID).
3. **Run the initial deploy:** in GitHub → **Actions → Guest reader beta deploy → Run workflow** (`Branch: main`, `target: reader`). It builds with pinned Emscripten `7.0.5`, ZXing-C++ `3.2.3`, and Wrangler `4.177.0`, deploys `--hold` first and the reader second, and skips live verification until cutover.
4. **Move `open.mooseoft.com` once in Cloudflare Dashboard:**
   - **Workers & Pages → `mooseoft-open-synthetic` → Settings → Domains & Routes** → remove `open.mooseoft.com`.
   - **Workers & Pages → `mooseoft-guest-reader` → Settings → Domains & Routes** → add Custom Domain `open.mooseoft.com` and wait for **Active** (confirm zone-wide **Network Error Logging** stays **Off** and `workers.dev`/Preview URLs stay disabled).
5. **Confirm live origin:** tap **Run workflow** again (`target: reader`, `verify_live: true`) to verify `https://open.mooseoft.com/` with `check_live.py`. If Cloudflare returns stale cached bytes from `mooseoft-open-synthetic`, purge `https://open.mooseoft.com/` under **Caching → Configuration → Custom Purge** and re-run.

### Emergency `--hold` from GitHub Actions

To replace the live reader with the inert script-free, input-free hold page without a terminal, open **Actions → Guest reader beta deploy → Run workflow**, choose `target: hold`, and run. It skips Wasm compilation, deploys `--hold` in seconds, and runs `check_live.py` against `https://open.mooseoft.com/`.

---

## Manual Wrangler CLI deployment (local / GA path)

Use the manual path below for local publishing, incident rollback from a workstation, or separated-role GA publishing without CI credentials.

### Prerequisites

Run from a clean repository checkout on the approved commit using the [pinned reader environment](README.md#run-the-local-reader) (pinned Rust toolchain with `wasm32-unknown-emscripten`, Emscripten `7.0.5`, CMake 3.21+, Python 3.12, and the verified ZXing-C++ `3.2.3` archive under `target/`). Install pinned Wrangler `4.177.0` from the checked-in lockfile outside any upload directory:

```sh
tools="$PWD/target/reader-tools"
mkdir -p "$tools"
cp infra/reader/tools/package.json infra/reader/tools/package-lock.json "$tools/"
npm ci --prefix "$tools" --ignore-scripts --no-audit --no-fund
export PATH="$tools/node_modules/.bin:$PATH"
export WRANGLER_SEND_METRICS=false
export CARGO_NET_OFFLINE=true
```

Authenticate Wrangler in a temporary config directory outside the repository and confirm the account and zone before touching Cloudflare:

```sh
export XDG_CONFIG_HOME="$(mktemp -d)"
export WRANGLER_LOG_PATH="$XDG_CONFIG_HOME/logs"
wrangler login --device --scopes account:read user:read zone:read workers_scripts:write workers_routes:write
wrangler whoami
```

Confirm in the Cloudflare Dashboard before deploying:

- `wrangler whoami` shows the expected Cloudflare account for `mooseoft.com`.
- The `mooseoft.com` zone is active and zone-wide **Network Error Logging (NEL)** remains **Off** (a Worker rollback does not change zone settings).
- `open.mooseoft.com` is currently attached only as a Custom Domain on `mooseoft-open-synthetic` ([synthetic demo](../open/README.md)); leave `mooseoft.com` and `www.mooseoft.com` untouched.

### 1. Stage `--hold` and the real reader bundle

Choose **fresh** output directories (`--stage` refuses to overwrite existing bundles) and run the offline tests before staging:

```sh
python3 -B infra/reader/test_build.py
python3 -B infra/reader/test_check_live.py
python3 -B infra/reader/test_ci_deploy.py

hold=target/guest-deployment/hold
reader=target/guest-deployment/reader
hold_id="$(python3 -B infra/reader/build.py --stage "$hold" --hold)"
reader_id="$(python3 -B infra/reader/build.py --stage "$reader")"
printf 'commit=%s\nhold_id=%s\nreader_id=%s\n' "$(git rev-parse HEAD)" "$hold_id" "$reader_id"

python3 -B infra/reader/build.py --stage "$hold" --hold --check
python3 -B infra/reader/build.py --stage "$reader" --check
python3 -B infra/reader/deployment.py "$hold" "$hold_id"
python3 -B infra/reader/deployment.py "$reader" "$reader_id"
```

Record `commit`, `hold_id`, and `reader_id` outside the bundle. Each staged directory keeps only `site/index.html` and `site/_headers` inside `./site`, while `wrangler.json`, `provenance.json`, and `SHA256SUMS` remain outside `./site`. Keep `$hold` and `$reader` unmodified so `deployment.py` and `check_live.py` can re-verify them at any time.

- The reader embeds both Wasm modules, workers, script, CSS, and SVG mark in one `index.html` bound by `X-Mooseoft-Reader`. The browser requires bare root `/`, a matching revision, and a ready verifier worker before enabling input.
- The `--hold` page (`X-Mooseoft-Reader: hold-v1`) has no script, worker, camera permission, or inputs.
- Cloudflare [applies `site/_headers`](https://developers.cloudflare.com/workers/static-assets/headers/) to asset responses without serving `/_headers`.

### 2. Deploy `--hold` first to `mooseoft-guest-reader`

Deploy the inert `--hold` bundle first from a temporary copy (so Wrangler's local `.wrangler/` state never alters the retained `$hold` directory). Having `--hold` deployed as an earlier version ensures `wrangler rollback` always has an instant script-free, input-free fallback:

```sh
deploy_hold="$XDG_CONFIG_HOME/deploy-hold"
cp -R "$hold" "$deploy_hold"
python3 -B infra/reader/deployment.py "$deploy_hold" "$hold_id"
wrangler deploy --cwd "$deploy_hold" --no-autoconfig --config wrangler.json \
  --message "Guest hold v1 - $(git rev-parse --short HEAD)"
wrangler deployments list --cwd "$deploy_hold" --config wrangler.json
```

Record the deployed Worker version UUID as `hold_version`.

### 3. Deploy the real reader bundle to `mooseoft-guest-reader`

Deploy the verified reader bundle from a separate temporary copy:

```sh
deploy_reader="$XDG_CONFIG_HOME/deploy-reader"
cp -R "$reader" "$deploy_reader"
python3 -B infra/reader/deployment.py "$deploy_reader" "$reader_id"
wrangler deploy --cwd "$deploy_reader" --no-autoconfig --config wrangler.json \
  --message "Guest beta reader - $(git rev-parse --short HEAD)"
wrangler deployments list --cwd "$deploy_reader" --config wrangler.json
```

Record the new Worker version UUID as `reader_version`. Confirm in Cloudflare Dashboard → **Workers & Pages** → **`mooseoft-guest-reader`** → **Settings** that `workers.dev`, Preview URLs, and Observability remain disabled.

### 4. Move the `open.mooseoft.com` Custom Domain

Because `open.mooseoft.com` is currently bound as a Custom Domain on `mooseoft-open-synthetic`, switch it cleanly in the Cloudflare Dashboard (keeping `wrangler.json` unrouted):

1. Open **Workers & Pages** → **`mooseoft-open-synthetic`** → **Settings** → **Domains & Routes** and remove the `open.mooseoft.com` Custom Domain.
2. Open **Workers & Pages** → **`mooseoft-guest-reader`** → **Settings** → **Domains & Routes**, add `open.mooseoft.com` as a **Custom Domain**, and wait until its certificate status shows **Active**.
3. Never point `open.mooseoft.com` at the main website Worker, and do not place the reader on a subpath (the reader enforces `location.href === location.origin + "/"`).

### 5. Verify `https://open.mooseoft.com/` with `check_live.py`

Run [`infra/reader/check_live.py`](check_live.py) against the live origin using the retained `$reader` bundle and recorded `$reader_id`:

```sh
python3 -B infra/reader/check_live.py "$reader" \
  --https-url https://open.mooseoft.com/ \
  --sha256 "$reader_id"
```

`check_live.py` verifies:

- `GET http://open.mooseoft.com/` returns `301` to `https://open.mooseoft.com/` with no reader body and no forbidden headers.
- `GET https://open.mooseoft.com/` returns `200`, `Content-Type: text/html`, no unexpected `Content-Encoding`, and exact `index.html` bytes and SHA-256 matching `site/index.html`.
- Every security header in `site/_headers` matches verbatim (single value, no duplicates).
- Forbidden headers (`NEL`, `Report-To`, `Reporting-Endpoints`, `Set-Cookie`, `Link`, `Refresh`) are absent across HTTP redirects, HTTPS responses, `404` probes, and `405` responses.
- `/_headers`, `/wrangler.json`, `/provenance.json`, `/SHA256SUMS`, `/unknown`, and `/nonexistent/subpath` all return `404` without leaking reader or header contents.
- `POST /` returns `405`.

**Cache note:** Cloudflare can emit `cf-cache-status: HIT` on static assets even with `Cache-Control: no-store, no-transform`. If `check_live.py` reports a digest mismatch immediately after cutover (serving cached `mooseoft-open-synthetic` bytes), purge `https://open.mooseoft.com/` under Cloudflare **Caching → Configuration → Custom Purge** and re-run `check_live.py`.

After live verification succeeds, sign out and discard the temporary Wrangler config directory:

```sh
wrangler logout
rm -rf "$XDG_CONFIG_HOME"
```

### 6. Instant rollback (`wrangler rollback`)

To immediately replace the live reader with the pre-deployed inert `--hold` page (or restore a previously verified reader version), run [Workers rollback](https://developers.cloudflare.com/workers/versions-and-deployments/rollbacks/) against `mooseoft-guest-reader` and confirm with `check_live.py`:

```sh
# If starting in a fresh shell, log in with a temporary XDG_CONFIG_HOME first:
# export XDG_CONFIG_HOME="$(mktemp -d)"
# export WRANGLER_LOG_PATH="$XDG_CONFIG_HOME/logs"
# wrangler login --device --scopes account:read user:read zone:read workers_scripts:write

wrangler deployments list --name mooseoft-guest-reader
wrangler rollback "$hold_version" --name mooseoft-guest-reader \
  --message "Rollback open.mooseoft.com to inert hold-v1"

python3 -B infra/reader/check_live.py "$hold" \
  --https-url https://open.mooseoft.com/ \
  --sha256 "$hold_id"
```

To restore a verified reader build after investigating, roll back to `$reader_version` and re-run `check_live.py "$reader" --https-url https://open.mooseoft.com/ --sha256 "$reader_id"`. If account trust is in doubt, detach the `open.mooseoft.com` Custom Domain from `mooseoft-guest-reader` first. Purge `https://open.mooseoft.com/` in Cloudflare cache if stale bytes remain after rollback.

A rollback cannot replace code in already-open browser tabs, recover disclosed keys, or recall downloaded files. Close existing tabs and reopen after verification.

## Local rehearsal (offline loopback HTTPS)

The [isolated drill](../../tests/guest/test_deployment.py) rehearses reader → hold → restored reader on loopback HTTPS with no Cloudflare login, using Playwright 1.58.0, OpenSSL with `-addext`, and Wrangler `4.177.0`:

```sh
for engine in chrome firefox webkit; do
  python3 -B tests/guest/test_deployment.py "$engine" "$reader" "$reader_id" "$hold" "$hold_id"
done
```

Every step checks the body, MIME type, headers, forbidden headers, `404` exclusions, and `POST /` `405`. A fresh browser confirms the hold page has no input. After restoring the reader, the local server stops **before** selecting a synthetic attachment or key, and the browser verifies and downloads the exact 65,537-byte test file offline. Repeat the broader [privacy tests](../../docs/guest-reader-checks.md#reproduce) for browser history and application storage.

## Permission review for a future release

For production GA, keep **no CI deployment secrets** and retire the closed-beta `guest-reader-beta` GitHub Environment credentials. Confirm effective access against [Cloudflare’s Workers role table](https://developers.cloudflare.com/workers/authorization/workers/) before GA sign-off.

| Task | Access to review |
| --- | --- |
| Build, CI and rehearsal | No cloud permissions or deployment secrets for GA. Use the pinned local tools and retain the evidence privately. |
| Create the dedicated Worker | An account administrator with product-level Workers Admin provisions the reviewed Worker once. Verify the name is unused and record its ID. |
| Publish or restore versions | Scope the authorized publisher to Editor on this Worker only. Keep deployments separate from routing and disable [version URLs](https://developers.cloudflare.com/workers/versions-and-deployments/version-urls/) and [workers.dev](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/). |
| Connect or remove the reviewed hostname | A separate routing operator needs Editor on this Worker and Workers Routes Write on the affected zone. Check the existing route and require a reviewed migration if the proposed hostname is occupied. |
| Verify the result | A separate reviewer compares public HTTPS responses to the retained inventory using `check_live.py`. Record version IDs, reviewers, timestamps and sanitized counts. Keep credentials, traces, camera data and guest inputs out of evidence. |
