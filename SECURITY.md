# Security

Mooseoft Encrypter is a pre-release application for offline file encryption. Keep a separate backup and [test recovery](docs/guides/recovery.md) before relying on an archive as your only copy. The [model-assisted reviews](docs/audits/README.md#published-reviews) cover commits `96f34ef`, `a7d9a11` and `80bf463`. The protocol and application have not had an independent human security audit.

## Release recovery evidence

The [packaged recovery workflow](.github/workflows/packaged-recovery.yml) verifies downloaded CLI and Desktop ZIPs against the release workflow, tag, source revision and attested manifest before running them. Each passing [run](https://github.com/ricn/encrypter/actions/workflows/packaged-recovery.yml) records the release commit, ZIP digests, operating systems, credential stores and client coverage. Check the release tag in the summary. Pull request and manual runs use the v0.1.6 baseline on x86-64 and ARM64 Linux and Windows. Manual runs can also include Apple Silicon. Publication runs test the new release on all five targets.

The CLI exercises the portable vault and each native store on a disposable hosted account. The test removes the original profiles and starts a fresh credential session before recovering files and collections with employee and company paper. It also checks denial, cancellation, an occupied destination, interruption after enrollment and reconciliation of the replacement device.

Linux exercises the packaged Desktop in both directions on a private display. A test file chooser supplies paths. Windows exercises Desktop file encryption and CLI recovery. On macOS the Desktop check covers launch with `--version` only. These automated checks do not measure usability or simulate physical disk loss. [Rehearsal instructions](docs/release-candidates.md#rehearse-recovery)

## Reporting a vulnerability

Open the repository’s Security Advisories page and select **Report a vulnerability** when the button is available. The form sends the report privately to the maintainers. [Security Advisories](https://github.com/ricn/encrypter/security/advisories)

If the form is unavailable, use the prefilled issue to ask the maintainer for a private contact. The issue may become public. Submit only the prefilled text and wait for a private channel before sending details. [Request a private contact](https://github.com/ricn/encrypter/issues/new?title=Security+contact+request&body=How+can+I+reach+the+maintainer+privately%3F)

Include the operating system, the CLI or desktop build, what you expected Mooseoft to protect, and what you observed. Describe the affected workflow using disposable identities and synthetic files. Keep real recovery words, passphrases, profiles and customer archives out of the report.

## Responding to secret alerts

GitHub push protection checks supported credentials before accepting a push. The [Gitleaks workflow](.github/workflows/secret-scan.yml) also scans Git history for credentials and three Mooseoft recovery phrase formats. Use the [local scanning instructions](CONTRIBUTING.md#scan-for-committed-secrets) and synthetic tests when changing the rules. Never push a live secret to test detection.

The repository administrator should monitor [secret scanning alerts](https://github.com/ricn/encrypter/security/secret-scanning). GitHub also notifies commit authors of new detections, but skips author notifications for historical scans. For email delivery, select **Watch → Custom → Security alerts** and enable email for watched repositories. [Notification settings](https://docs.github.com/en/code-security/how-tos/manage-security-alerts/manage-secret-scanning-alerts/monitoring-alerts)

1. If a push is blocked, remove the value from every affected local commit before retrying. Investigate uncertain matches privately. Keep the value out of tickets, screenshots and logs.
2. Revoke an exposed credential at the issuer, replace it wherever used and check for unauthorized access. Removing a commit alone cannot revoke a credential. For exposed recovery words, follow the [steps after exposure](docs/guides/recovery.md#if-someone-else-has-the-words) and assume historical archives addressed to that paper key may be readable.
3. Record the response in the private alert and resolve it after checking the replacement. For a confirmed false positive, document the reason without copying the matched value. Keep exceptions narrow and retain the detection tests.

Maintainers can check the repository settings independently of personal push protection with an authenticated GitHub CLI.

```sh
gh api repos/ricn/encrypter --jq '.security_and_analysis | {secret_scanning, secret_scanning_push_protection}'
python3 -B tests/secret_scan.py "$(command -v gitleaks)"
```

Both settings should report `enabled`. The test uses disposable samples, checks redaction and expects Gitleaks on `PATH`.

## What Mooseoft protects

A signed archive binds the contents, original name, sender’s device, and intended audience. Both clients verify the complete input, both signatures, and the reader’s signed role before exporting plaintext. A valid signature from an unfamiliar sender requires explicit review. An invalid signature or missing role blocks export. An observer can see the outer filename, format, recipient slot count, ciphertext size, and delivery metadata. [Threat model](docs/threat-model.md) · [Verification and export](ARCHITECTURE.md#opening-and-export)

Anyone with an identity’s 24 recovery words can authorize a replacement device and open any surviving archive addressed to its paper key. On an enrolled work profile, the company’s recovery identity can also open new archives. Keep recovery paper private and a separate backup of the ciphertext. An offline policy change or retirement cannot recall a copy someone already holds. [Paper recovery](docs/guides/recovery.md) · [Company recovery](docs/guides/company-recovery.md)

For the cryptographic constructions and compatibility vectors, see the [identity](docs/formats/identity-v1.md) and [package](docs/formats/package-v1.md) specifications. The NemoChonk report records the [Linux interoperability checks](docs/audits/2026-12-19-model-96f34ef.md#verification) and [remaining platform checks](docs/audits/2026-12-19-model-96f34ef.md#open-questions-and-follow-up) for v0.1.2.
