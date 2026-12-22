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
- **Secrets tied to the Windows account.** `secrets.dat` is protected with DPAPI. Anyone already running programs as that account, or as administrator, can read it. Between the creation of the secrets (or a change of recovery passphrase) and the first time the daemon starts as a service, the key opens under any account on the computer; what prevents the reading is the permission of the data folder, which the installer gives only to the account that uses the program. Data in `C:\ProgramData` (old installations) or in a folder you chose does not have this protection.
- **Whoever uses the program controls the service (Windows).** The daemon runs as SYSTEM and obeys `config.json`, which the user's account edits. That account can therefore copy folders it could not open. Do not install it for an account you do not trust.
- **Two computers in the same cloud folder.** Block cleanup keeps the finished backups of the other computer, but not one being sent at that very moment. Prefer one remote folder per computer.
- **Secrets tied to the Linux account.** `secrets.dat` is encrypted with the key in `~/.config/bahckup-manager/local.key` (mode 600). Anyone who can read that account's files, or root, can read the key.
