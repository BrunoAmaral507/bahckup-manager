# Changelog

[Português](CHANGELOG.md) · **English**

## 1.0.1 — 2026-12

Updating from the program is simpler on Linux.

- On Debian, Ubuntu and Fedora, **[Enter] Install** closes the interface and installs the new version right there in the terminal; `sudo` asks for your password. Before, the program only showed the command for you to copy.
- If you close the program after downloading an update, the `U` key reuses the downloaded file instead of downloading it again. This also applies on Windows.

## 1.0.0 — 2026-12

First public version, for Windows and Linux.

- A daemon makes the backups on schedule, even with nobody logged in, and the terminal interface configures, triggers and restores.
- You can choose between **Full** (zip or folder), **Smart Full**, **Incremental** and **Blocks** modes; the last one stores repeated data only once.
- In **Blocks** mode, the **Encryption Key** protects backups with AES-256-GCM. The password can be changed: each backup opens with the password in use when it was made.
- Backups go to local or network disk, S3 and compatible services (MinIO, Cloudflare R2), SFTP, FTP and Google Drive.
- **Use VSS** copies files held open by other programs (Windows only).
- Retention removes old backups by count or GFS, on disk and in the cloud.
- You can restore everything or only chosen files, dry-run a backup and check integrity.
- Success and error notices arrive through Telegram or webhook.
- Cloud passwords are protected on the computer, and the **Secrets Recovery Passphrase** lets you take them to another machine.
- `Ctrl+O` opens the system folder picker.
- The dashboard tells you when a new version is out, and the `U` key asks whether you want to update, then downloads and checks the file. To turn the notice off, use **Notify of New Version** in Settings.
- The interface is available in Portuguese and English.
