# Bahckup Manager

[Português](README.md) · **English** · [Changelog](CHANGELOG.en.md) · [Security](SECURITY.en.md)

A backup manager for Windows and Linux that runs in the terminal. You choose what to copy, where to and when. From then on a background daemon makes the backups by itself, on schedule, even with the interface closed or nobody logged in.

The destination can be a local or network disk, an SFTP or FTP server, an S3-compatible service (such as Cloudflare R2 or MinIO) or Google Drive. In **Blocks** mode each file is split into chunks, and a chunk already stored is not sent again, so repeated files and nearly identical daily backups take little extra space. The chunks are compressed and, when a password is set, encrypted before they leave the machine, so the destination cannot see the content.

The keyboard-driven text interface is where you set up jobs, follow progress, read the history and restore a whole backup or just a few files. Since it needs no graphical window, it works the same on a desktop and on a server over SSH. When a backup finishes or fails, the program can notify you through Telegram or a webhook.

It is for people who look after their own machines and want automatic, encrypted, off-machine backups without paying for a service or relying on a graphical program.

## The idea

The goal was a **light and robust** backup manager: one that does the job without eating the machine's resources while it waits for the next backup.

- **Light.** It is a single executable, with no .NET, Java, Python or embedded browser. When idle the daemon takes a few megabytes of memory: measured on Windows, about 19 MB of working set and 3 MB of private memory. On Windows, backups run by default in the system's background mode, with CPU, disk and memory at the lowest priority, so the program you are using always comes first. You can turn it off in Settings, under **Low-priority backups**.
- **Robust.** The daemon makes the backups, apart from the interface. Closing the terminal, losing the SSH connection or the interface freezing does not interrupt anything. Backups can be verified and tested with a dry-run restore, and every version goes through hundreds of automated tests on Windows and Linux before release.

The name blends *backup* with **bah**, the interjection from Rio Grande do Sul, in southern Brazil, that works for almost anything: surprise, relief, agreement. It stands for the "bah" of relief of someone who loses a file and finds out there was a backup.

## How it works

There are **two processes** from the same executable, `bahman`:

| | What it is | What it does |
|---|---|---|
| **Daemon** | `bahman --daemon`, no window | Runs **every** backup, scheduled or manual |
| **Interface** | `bahman` | Configures, triggers, shows progress and restores |

"Run now" in the interface does not perform the backup there: it sets the time and the daemon picks up the job. That is why the interface does not need administrator rights, and why closing the terminal does not interrupt a backup.

Each job has a source, a destination, a schedule and a mode:

| Mode | What it stores | Encrypted |
|---|---|---|
| **Blocks** (deduplicated) | Unique blocks; files repeated within or across backups take up space only once | **Yes**, if a password is set |
| Full | Everything, as a zip or folder, on every run | No |
| Smart full | Everything, but only when something changed | No |
| Incremental | Only new or changed files, with a complete copy from time to time | No |

**About the encryption password:**

- **Only Blocks (deduplicated) mode encrypts.** In the others, files are written and uploaded in the clear even when a password is set; the program warns in the form and in the log.
- **Use a long passphrase.** The key uses the same salt in every installation, so that the same block can be reused across machines. A short password is easier to guess ([details](SECURITY.en.md#known-limits)).
- **Changing the password does not rewrite existing backups.** The next backup writes everything again with the new password; earlier ones still need the old one, typed in the restore screen. **Keep it:** without the password there is no recovery.

## Features

- **Destinations:** local or network disk, S3 and compatible services (MinIO, Cloudflare R2), SFTP, FTP and Google Drive.
- **Direct upload to the cloud**, or with a local copy first.
- **Files in use** copied through Shadow Copy (VSS), Windows only.
- ZSTD **compression** in Blocks mode and AES-256-GCM **encryption** with Argon2id.
- **Retention** by count or GFS (daily, weekly and monthly), on disk and in the cloud. In Incremental mode the complete copy repeats once in as many backups as retention keeps, and older ones only go when no kept backup needs them.
- **Scheduling** by interval or cron expression (`0 3 * * *`).
- Full or selective **restore**, dry run and integrity check.
- **Notifications** through Telegram and JSON webhook.
- **Updates with confirmation:** the dashboard tells you when a new version is out, and the `U` key downloads and checks the installer. Nothing is downloaded unless you accept, and the notice can be turned off in Settings.
- Interface in Portuguese and English. Shortcuts in [docs/teclas.md](docs/teclas.md) (Portuguese).

## Installing

Installers are on the [Releases](https://github.com/BrunoAmaral507/Bahckup-Manager/releases) page, with a `SHA256SUMS` file to check the download.

### Windows

Run `BahckupManager-X.Y.Z-setup.exe`. Installation asks for administrator rights once; daily use does not.

The executable is not digitally signed, so Windows may show "Windows protected your PC": click **More info → Run anyway**. To check the file first:

```powershell
Get-FileHash .\BahckupManager-X.Y.Z-setup.exe -Algorithm SHA256
```

### Linux

Requires x86_64 and glibc 2.34 or newer (Ubuntu 22.04, Debian 12, RHEL 9, Fedora 35 or later).

```bash
sha256sum -c SHA256SUMS --ignore-missing

# Debian, Ubuntu, Mint
sudo apt install ./bahman_X.Y.Z_amd64.deb
# Fedora, RHEL 9+ (on openSUSE: sudo zypper install)
sudo dnf install ./bahman-X.Y.Z.x86_64.rpm
# Others: standalone executable
tar xzf bahman-X.Y.Z-linux-x86_64.tar.gz
sudo install bahman-X.Y.Z-linux-x86_64/bahman /usr/local/bin/
```

Then run `bahman`. Data is stored in `~/.local/share/bahckup-manager`, and the default destination is `~/Backups`.

- **Start with the system**, in Settings, creates a `systemd --user` unit and enables *linger*, so the daemon runs while you are logged out.
- **There is no VSS on Linux:** a file held open by another program is copied as it is. For databases, back up a dump.

### Headless server

The program runs entirely in the terminal, including over SSH:

1. Install the package as above and run `bahman`.
2. The folder picker does not open without a desktop: select the field, press `Enter` and type the path.
3. In Settings (`c`), turn on **Start with the system** and check:

   ```bash
   systemctl --user status bahckup-manager
   loginctl show-user $USER -p Linger    # should print Linger=yes
   ```

   If it prints `Linger=no`, run `sudo loginctl enable-linger $USER`.

The daemon can only read what your user can read: anything else is left out and the backup shows as `PARTIAL`. Without systemd, "Start with the system" does not work, and on Alpine the executable does not run (musl).

### Google Drive

Requires an *OAuth Client ID* of type "Desktop app", created by you in the Google Cloud Console. The program does not ship Google credentials of its own.

Something not working? See [docs/problemas-comuns.md](docs/problemas-comuns.md) (Portuguese).

## Building

You need stable Rust ([rustup](https://rustup.rs)) and a C compiler: on Windows, Visual Studio Build Tools; on Linux, `build-essential` (on Fedora, `gcc gcc-c++ make`).

```bash
git clone https://github.com/BrunoAmaral507/Bahckup-Manager.git
cd Bahckup-Manager
cargo build --release --locked     # target/release/bahman
```

**Windows installer**, with [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```powershell
./scripts/build-installer.ps1      # installer/BahckupManagerSetup.exe
```

**Linux packages**, after building:

```bash
cargo install cargo-deb cargo-generate-rpm --locked
cargo deb --no-build               # target/debian/
cargo generate-rpm                 # target/generate-rpm/
```

The executable only runs on systems whose glibc is the same or newer than that of the machine that built it. Release builds are made on Ubuntu 22.04.

**Tests:**

```bash
cargo test --bin bahman            # quick
bash scripts/testa-tudo.sh         # daemon, VSS, large file, local FTP, SFTP and S3
```

CI runs both sets on every push, on Windows and Linux, and no Release goes out without them.

## Repository layout

```
├── src/
│   ├── main.rs             # entry point: interface or daemon
│   ├── engine.rs           # daemon scheduler
│   ├── database.rs         # history (SQLite)
│   ├── system.rs           # data folder and start with the system
│   ├── atualizacao.rs      # new version notice
│   ├── notifications.rs    # webhook and Telegram
│   ├── i18n.rs             # Portuguese and English texts
│   ├── models/             # configuration, cloud profiles and status
│   ├── secrets/            # password vault and recovery passphrase
│   ├── backup/             # backup, restore, deduplication, encryption, VSS
│   └── tui/                # terminal interface
├── installer/              # Windows installer (Inno Setup) and icon
├── scripts/                # build, make the installer and run the tests
├── docs/                   # internal documentation (Portuguese)
└── .github/workflows/      # CI and Release publishing
```

In `docs/` (Portuguese): [architecture](docs/arquitetura.md), [decisions](docs/decisoes/), [roadmap](docs/roadmap.md), [product](docs/PRODUCT.md), [visual design](docs/DESIGN.md), [manual tests](docs/TESTING.md) and [project standards](docs/PADROES_DO_PROJETO.md).

## Origin and licenses

The code in this repository is original, under the [MIT](LICENSE) license. No third-party code was copied into it.

The executable includes third-party libraries, fetched by Cargo and used unmodified, under permissive licenses (MIT, Apache-2.0, BSD and similar). The main ones: [ratatui](https://github.com/ratatui/ratatui) (interface), [tokio](https://github.com/tokio-rs/tokio) (async runtime), [Apache OpenDAL](https://github.com/apache/opendal) (S3, Google Drive and FTP), [russh](https://github.com/Eugeny/russh) (SFTP), [SQLite](https://www.sqlite.org) (history) and [Zstandard](https://github.com/facebook/zstd) (compression). The main ones are listed in [NOTICE](NOTICE), and the license texts of all of them are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

---

## Made with AI assistance

This project was developed with the help of Claude, by Anthropic (Opus 5, Opus 5.5 and Sonnet 5 models), in writing and reviewing code, automated tests and documentation. What the program does, the decisions and the final review are human.
