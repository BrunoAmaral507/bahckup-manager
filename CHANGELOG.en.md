# Changelog

[Português](CHANGELOG.md) · **English**

## 1.1.0 — 2026-12

Data loss fixes. Update as soon as you can.

**Check after updating**

- **If you ever set or changed the Secrets Recovery Passphrase,** open Settings and the cloud profiles and see whether the encryption key and the passwords are still there. A bug could make them unreadable, and **Blocks** backups went on unencrypted. Backups now stop until you type everything again: start with the encryption key.
- **The first backup of each Incremental, Smart Full or Blocks job** copies or checks everything again, once. For Incremental, this rebuilds the base that retention may have deleted.
- **On Windows, only the account that uses the program and administrators can access the data folder.** Other accounts on the same computer can no longer open the interface.

**What changed**

- **Windows Defender no longer quarantines the program.** It took the service for malware because it rewrote its own scheduled task, and the backups stopped. The installer now creates the task once. When you update 1.0.1, the warning may appear one last time, about the old file.
- **Incremental retention** no longer deletes files that another backup needs. It deleted the first backup, the only copy of the files that never changed. The job now makes a complete copy once in as many backups as retention keeps, and only then do the older ones go. With a limit of 5, up to 9 backups are kept and, for a while, two complete copies. **A low limit on a frequent job copies everything many times:** a limit of 3, every hour, is a complete copy every 3 hours.
- **Restoring an Incremental backup** brings every file of that date at once. Before, only the ones copied in that run came back. Files already deleted from the source may come back.
- A restore that fails (wrong password, damaged file, network) leaves the current files as they were.
- Opening and confirming a Settings field without changing it no longer replaces the encryption key or the Telegram token.
- A source with no files, such as a disk that was not mounted, is now an error, and a backup interrupted halfway no longer counts as a backup. Both could push the good ones out of retention.
- Changing the destination, name or cloud of a job makes a complete backup in the new place. Before, the job could answer "no changes" and leave the destination empty.
- Block cleanup deletes nothing if it cannot read every backup, and keeps the blocks that another computer or destination uses in the same cloud folder.
- Blocks that disappeared from the cloud, or stayed in another account, are sent again.
- Changing the Google Drive account, or the FTP or SFTP user, sends everything to the new place. Before, the job could answer "no changes".
- **Two computers in the same cloud folder:** block cleanup waits for the other one to finish sending. Update all of them, because 1.0.1 does not say that it is sending.
- A job with a dot in its name (`site.com`) in zip format no longer writes to the same file every time. The form refuses a repeated name, retention 0 and an invalid cron expression, and accepts the usual 5-field cron (`0 3 * * *`).
- **The program no longer says "saved" when saving failed.** The message gives the reason and the form stays open. An invalid number or interval is no longer replaced silently either.
- When a restore fails, the reason and the missing files stay on screen until you close them.
- **Mark all and delete** only affect the jobs that the search shows, and the confirmation lists their names. Before, searching "test", marking all and deleting erased every job.
- Editing a paused job no longer resumes it or starts a backup right away. `r` on a paused job explains why it does not run.
- **Interval:** from 10 seconds to 10 years. The value 0 ran without stopping, and a huge number crashed the program.
- The service notices every change made in the interface, and a big backup no longer delays the other jobs. On Linux, closing the terminal does not stop the service started by the interface.
- **Settings** opens at once on Windows. Before, it took one or two seconds.
- **Low window:** the settings and the forms scroll with the selection, and the keys always show at the bottom.
- **The background of the interface is now black** instead of gray. On Windows, this removes the black strip that showed at the bottom while making the window taller with the mouse.
- `Ctrl+S` saves the job and the cloud profile, as the footer already said. Before, only `F2` worked.
- If `config.json` cannot be read, the program says so instead of erasing every job.
- **FTP:** accounts that do not start in `/` can restore what they sent, and nested folders work in Blocks mode.
- **Google Drive:** uploads longer than an hour no longer fail. **S3:** files above 78 GB are accepted.
- After unlocking the secrets on another computer, the daemon resumes with the right key.
- **Windows:** other accounts on the computer can no longer change the jobs that the service runs as SYSTEM.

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
