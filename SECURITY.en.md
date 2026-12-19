# Security

[Português](SECURITY.md) · **English**

## Reporting a vulnerability

Please do not open a public issue. Use **Security → Report a vulnerability** in this repository (GitHub private reporting). Include the version, the steps to reproduce and what an attacker could achieve.

I reply as soon as I can. A confirmed vulnerability gets a fix, a new version and a notice published once the fix is available.

## Supported versions

Only the latest version.

## In scope

- Backup encryption and protection of secrets (`src/backup/encryption.rs`, `src/secrets/`).
- Restoring files that came from the cloud: paths escaping the destination folder, malicious zips.
- Cloud and notification credentials written to disk or logs.
- The elevated daemon and the local port it uses to talk to the interface.

## Known limits

These are design decisions, not vulnerabilities to report:

- **Only Blocks (deduplicated) mode is encrypted.** Full, smart full and incremental modes write and upload files in the clear.
- **Fixed salt in the backup key.** This is what lets the same block be reused across machines. The cost: someone holding encrypted blocks can try a password dictionary against every installation at once. Use a long passphrase.
- **Secrets tied to the Windows account.** `secrets.dat` is protected with DPAPI. Anyone already running programs as that account, or as administrator, can read it. Between the creation of the secrets (or a change of recovery passphrase) and the first time the daemon starts as a service, another account on the same computer can too.
- **Secrets tied to the Linux account.** `secrets.dat` is encrypted with the key in `~/.config/bahckup-manager/local.key` (mode 600). Anyone who can read that account's files, or root, can read the key.
