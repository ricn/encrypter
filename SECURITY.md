# Security

Mooseoft Encrypter is a pre-release application for offline file encryption. Use disposable data when evaluating it. The published assessments are model-assisted reviews of specific revisions. Independent protocol review and recovery drills on packaged builds remain open. [Published reviews and their scope](docs/audits/README.md#published-reviews)

## Reporting a vulnerability

Open the repository’s Security Advisories page and select **Report a vulnerability** when the button is available. The form sends the report privately to the maintainers. [Security Advisories](https://github.com/ricn/encrypter/security/advisories)

If the form is unavailable, use the prefilled issue to ask the maintainer for a private contact. The issue may become public. Submit only the prefilled text and wait for a private channel before sending details. [Request a private contact](https://github.com/ricn/encrypter/issues/new?title=Security+contact+request&body=How+can+I+reach+the+maintainer+privately%3F)

Include the operating system, the CLI or desktop build, what you expected Mooseoft to protect, and what you observed. Describe the affected workflow using disposable identities and synthetic files. Keep real recovery words, passphrases, profiles and customer archives out of the report.

## What Mooseoft protects

A signed archive binds the contents, original name, sender’s device, and intended audience. Both clients verify the complete input, both signatures, and the reader’s signed role before exporting plaintext. A valid signature from an unfamiliar sender requires explicit review. An invalid signature or missing role blocks export. An observer can see the outer filename, format, recipient slot count, ciphertext size, and delivery metadata. [Threat model](docs/threat-model.md) · [Verification and export](ARCHITECTURE.md#opening-and-export)

Anyone with an identity’s 24 recovery words can authorize a replacement device and open any surviving archive addressed to its paper key. On an enrolled work profile, the company’s recovery identity can also open new archives. Keep recovery paper private and a separate backup of the ciphertext. An offline policy change or retirement cannot recall a copy someone already holds. [Paper recovery](docs/guides/recovery.md) · [Company recovery](docs/guides/company-recovery.md)

For the cryptographic constructions and compatibility vectors, see the identity and package specifications. The December review records which interoperability tests ran and what evidence is still needed for a production decision. [Identity format](docs/formats/identity-v1.md) · [Package format](docs/formats/package-v1.md) · [Release evidence](docs/audits/2026-12-03-offline-clients.md#evidence-still-needed-for-a-production-decision)
