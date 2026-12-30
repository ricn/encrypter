# Mooseoft Encrypter documentation

## Use Mooseoft

| Guide | What you can do |
| --- | --- |
| [Verify a download](release-candidates.md#verify-a-download-before-opening-it) | Check a package against the expected repository, release workflow, tag and commit before opening it. |
| [Desktop app](guides/desktop.md) | Build and open the app, set up an identity, and use the File desk to protect or share a document. |
| [Command-line client](guides/cli.md) | Install the CLI, try a file round trip, share folders, and use pipes and exit codes. |
| [Identities and contacts](guides/identities-and-contacts.md) | Choose a profile, find its files, and keep a colleague’s device verified. |
| [Paper recovery](guides/recovery.md) | Open an archive with 24 words, replace a lost device, or move to a new identity after exposure. |
| [Company recovery](guides/company-recovery.md) | Issue and install an offline policy, test recovery, and change custodians. |
| [Managed recovery](guides/managed-recovery.md) | Provision work computers before sign-in, distribute renewals and monitor both deadlines. |
| [Guest reader in a local test](guides/guest-reader.md) | Check a synthetic attachment and locate the downloaded original. Guest sharing is on hold for release. |

## Understand the implementation

| Reference | What it covers |
| --- | --- |
| [Architecture](../ARCHITECTURE.md) | The two clients, the four shared crates, and the decisions made when creating or opening an archive. |
| [Threat model](threat-model.md) | What the offline design protects and which risks depend on the device, clock, backups, and recipients. |
| [Guest sharing feasibility](guest-feasibility.md) | Browser verification measurements, the guest download decision and remaining device tests. |
| [Guest release decision](guest-release.md) | Identify the tested build, follow the evidence for all 28 checks and see the remaining release work. |
| [Guest attachment v1 draft](formats/guest-v1.md) | Proposed framing, guest credentials, signed access, recovery and open design questions. |
| [Guest v1 input rules](formats/guest-inputs-v1.md) | QR scanning limits, executable file exclusions and checks at preview, publication and read time. |
| [Guest v1 compatibility checks](formats/interop-guest-v1.md) | Reproduce the candidate fixtures and check who can reach review with each credential. |
| [Identity format](formats/identity-v1.md) | Recovery derivation, device membership, contact cards, and company policy records. |
| [Passphrase vault](formats/vault-upgrades.md) | Retained v1 settings and a plan for upgrading local credentials. |
| [Package format](formats/package-v1.md) | The encrypted envelope, signed payload, collection rules, and interoperability fixtures. |
| [Desktop design](desktop-design.md) | Interaction and accessibility guidance for contributors working on the desktop app. |

## Contribute or review

Start with the [contributor guide](../CONTRIBUTING.md) for builds, tests, and pull requests. The [workspace instructions](../AGENTS.md) cover crate ownership and test-first changes.

For security work, read the [security and reporting policy](../SECURITY.md). The [audit guide](audits/README.md) links to the published review and explains how to contribute one.
