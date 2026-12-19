//! Consulta, ao abrir a TUI, se o GitHub tem uma versão mais nova. Só baixa quando o
//! usuário confirma na janela (`tui/screens/update.rs`). O daemon nunca consulta nem baixa.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::OnceLock;

static VERSAO_NOVA: OnceLock<String> = OnceLock::new();

/// A versão mais nova encontrada, se houver.
pub fn disponivel() -> Option<&'static str> {
    VERSAO_NOVA.get().map(String::as_str)
}

/// Consulta numa thread à parte; sem rede ou com erro, simplesmente não avisa.
pub fn verificar_em_segundo_plano() {
    std::thread::spawn(|| {
        if let Some(v) = consultar() {
            let _ = VERSAO_NOVA.set(v);
        }
    });
}

/// Para testes de tela: finge que a consulta achou esta versão.
#[cfg(test)]
pub fn simular(versao: &str) {
    let _ = VERSAO_NOVA.set(versao.to_string());
}

fn consultar() -> Option<String> {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let resposta: serde_json::Value = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .user_agent(concat!("bahman/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .ok()?;
    mais_nova(env!("CARGO_PKG_VERSION"), resposta["tag_name"].as_str()?)
}

/// `Some(versão da tag)` se ela for maior que a atual. Tags fora de `vX.Y.Z` (pré-lançamentos
/// como `v1.1.0-beta`) são ignoradas.
fn mais_nova(atual: &str, tag: &str) -> Option<String> {
    fn partes(v: &str) -> Option<(u64, u64, u64)> {
        let mut it = v.trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
        let r = (it.next()??, it.next()??, it.next()??);
        it.next().is_none().then_some(r)
    }
    let nova = partes(tag)?;
    (nova > partes(atual)?).then(|| tag.trim_start_matches('v').to_string())
}

/// How this copy was installed, which decides what an update can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Package {
    WindowsSetup,
    Deb,
    Rpm,
    /// Portable executable or .tar.gz: nothing knows how to replace it, so only link to the page.
    Manual,
}

impl Package {
    pub fn detect() -> Self {
        let Ok(exe) = std::env::current_exe() else { return Self::Manual };
        if cfg!(windows) {
            // Inno Setup leaves its uninstaller next to the executable.
            let installed = exe.parent().is_some_and(|d| d.join("unins000.exe").exists());
            return if installed { Self::WindowsSetup } else { Self::Manual };
        }
        if exe != Path::new("/usr/bin/bahman") {
            return Self::Manual;
        }
        if Path::new("/var/lib/dpkg/info/bahman.list").exists() {
            return Self::Deb;
        }
        let rpm = std::process::Command::new("rpm").args(["-q", "bahman"]).output();
        if rpm.is_ok_and(|o| o.status.success()) { Self::Rpm } else { Self::Manual }
    }

    /// Names published by `.github/workflows/release.yml`.
    fn file_name(self, version: &str) -> Option<String> {
        match self {
            Self::WindowsSetup => Some(format!("BahckupManager-{version}-setup.exe")),
            Self::Deb => Some(format!("bahman_{version}_amd64.deb")),
            Self::Rpm => Some(format!("bahman-{version}.x86_64.rpm")),
            Self::Manual => None,
        }
    }

    /// Run in the terminal after the interface closes, so sudo asks for the password itself:
    /// the program never handles it. Without sudo (a root-only server) apt runs directly.
    pub fn install_command(self, file: &Path, restart_daemon: bool) -> String {
        let installer = match self {
            Self::Deb => "apt",
            _ if Path::new("/usr/bin/zypper").exists() => "zypper",
            _ => "dnf",
        };
        let restart = if restart_daemon { " && systemctl --user restart bahckup-manager" } else { "" };
        let sudo = if Path::new("/usr/bin/sudo").exists() { "sudo " } else { "" };
        format!("{sudo}{installer} install '{}'{restart}", file.display())
    }
}

pub fn release_page(version: &str) -> String {
    format!("{}/releases/tag/v{version}", env!("CARGO_PKG_REPOSITORY"))
}

/// Downloads the package for this version and checks it against the Release's SHA256SUMS.
pub fn download(package: Package, version: &str, percent: &AtomicU8, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let name = package.file_name(version).ok_or("sem pacote para esta instalação")?;
    let base = format!("{}/releases/download/v{version}", env!("CARGO_PKG_REPOSITORY"));
    let hash = expected_hash(&format!("{base}/SHA256SUMS"), &name)?;
    let dir = download_dir()?;
    let dest = dir.join(&name);
    // Downloaded before, e.g. the user closed the program instead of installing.
    if file_hash(&dest).as_deref() == Some(hash.as_str()) {
        percent.store(100, Ordering::Relaxed);
        return Ok(dest);
    }
    // Leftovers from earlier updates.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fetch_verified(&format!("{base}/{name}"), &hash, &dest, percent, cancel)?;
    Ok(dest)
}

/// Private to the user: in a folder others can write to, someone could swap the file between
/// the check and the installation, which runs as administrator.
fn download_dir() -> Result<PathBuf, String> {
    let base = if cfg!(windows) {
        std::env::temp_dir()
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")).ok_or("sem HOME")?
    };
    Ok(base.join("bahckup-manager-update"))
}

fn get(url: &str) -> Result<reqwest::blocking::Response, String> {
    reqwest::blocking::Client::builder()
        .https_only(!cfg!(test))
        .user_agent(concat!("bahman/", env!("CARGO_PKG_VERSION")))
        .build()
        .and_then(|c| c.get(url).send())
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())
}

fn expected_hash(url: &str, name: &str) -> Result<String, String> {
    let sums = get(url)?.text().map_err(|e| e.to_string())?;
    sums.lines()
        .filter_map(|l| l.split_once("  "))
        .find(|(_, n)| n.trim() == name)
        .map(|(h, _)| h.to_lowercase())
        .ok_or_else(|| format!("{name} não está no SHA256SUMS"))
}

fn file_hash(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    // An installer is a few MB: reading it whole is fine.
    Some(Sha256::digest(std::fs::read(path).ok()?).iter().map(|b| format!("{b:02x}")).collect())
}

/// The file only exists under its final name after the hash matches.
fn fetch_verified(url: &str, hash: &str, dest: &Path, percent: &AtomicU8, cancel: &AtomicBool) -> Result<(), String> {
    let partial = dest.with_extension("part");
    let result = (|| {
        use sha2::{Digest, Sha256};
        let mut response = get(url)?;
        let total = response.content_length().unwrap_or(0);
        let mut file = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelado".to_string());
            }
            let n = response.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            hasher.update(&buffer[..n]);
            done += n as u64;
            if let Some(p) = (done * 100).checked_div(total) {
                percent.store(p.min(100) as u8, Ordering::Relaxed);
            }
        }
        file.sync_all().map_err(|e| e.to_string())?;
        let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != hash {
            return Err("a soma SHA-256 não confere; o arquivo foi apagado".to_string());
        }
        Ok(())
    })();
    // The handle is closed here; Windows refuses to rename or delete an open file.
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
        return result;
    }
    std::fs::rename(&partial, dest).map_err(|e| e.to_string())
}

/// Opens the installer. Returns after the user answers the administrator prompt, with an
/// error if they refuse it.
#[cfg(windows)]
pub fn launch_setup(file: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let ok = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Start-Process -FilePath $env:BAHMAN_SETUP -ErrorAction Stop"])
        .env("BAHMAN_SETUP", file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if ok { Ok(()) } else { Err("o instalador não foi autorizado".to_string()) }
}

#[cfg(not(windows))]
pub fn launch_setup(_file: &Path) -> Result<(), String> {
    Err("só no Windows".to_string())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testing_http::servidor_de_um_pedido;

    /// SHA-256 of "conteudo".
    fn hash_de(texto: &str) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(texto.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn baixar(hash: &str, cancelado: bool) -> (Result<(), String>, tempfile::TempDir, u8) {
        let (porta, _rx) = servidor_de_um_pedido("200 OK", "conteudo");
        let dir = tempfile::tempdir().unwrap();
        let pct = AtomicU8::new(0);
        let r = fetch_verified(&format!("http://127.0.0.1:{porta}/x"), hash, &dir.path().join("setup.exe"), &pct, &AtomicBool::new(cancelado));
        (r, dir, pct.into_inner())
    }

    #[test]
    fn download_com_soma_certa_fica_no_disco() {
        let (r, dir, pct) = baixar(&hash_de("conteudo"), false);
        r.unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("setup.exe")).unwrap(), "conteudo");
        assert_eq!(pct, 100);
    }

    #[test]
    fn already_downloaded_file_is_recognized_by_its_hash() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bahman.deb");
        assert_eq!(file_hash(&file), None);
        std::fs::write(&file, "conteudo").unwrap();
        assert_eq!(file_hash(&file), Some(hash_de("conteudo")));
    }

    #[test]
    fn download_adulterado_ou_cancelado_nao_deixa_arquivo() {
        for (hash, cancelado) in [(hash_de("outro"), false), (hash_de("conteudo"), true)] {
            let (r, dir, _) = baixar(&hash, cancelado);
            assert!(r.is_err());
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "sobrou arquivo não conferido");
        }
    }

    #[test]
    fn a_soma_vem_da_linha_do_arquivo_certo() {
        let sums = "aa11  bahman-1.1.0.x86_64.rpm\nBB22  bahman_1.1.0_amd64.deb\n";
        let (porta, _rx) = servidor_de_um_pedido("200 OK", sums);
        let nome = Package::Deb.file_name("1.1.0").unwrap();
        assert_eq!(expected_hash(&format!("http://127.0.0.1:{porta}/S"), &nome).unwrap(), "bb22");
        let (porta, _rx) = servidor_de_um_pedido("200 OK", sums);
        assert!(expected_hash(&format!("http://127.0.0.1:{porta}/S"), "bahman").is_err());
    }

    /// Renaming a file in the workflow without changing it here would break every update.
    #[test]
    fn os_nomes_sao_os_que_o_workflow_publica() {
        let notas = include_str!("../scripts/release_notes.py");
        for p in [Package::WindowsSetup, Package::Deb, Package::Rpm] {
            assert!(notas.contains(&p.file_name("{version}").unwrap()), "{p:?}");
        }
    }

    #[test]
    fn compara_numeros_e_nao_texto() {
        assert_eq!(mais_nova("1.0.0", "v1.1.0").as_deref(), Some("1.1.0"));
        assert_eq!(mais_nova("1.9.0", "v1.10.0").as_deref(), Some("1.10.0"));
        assert_eq!(mais_nova("1.0.0", "v2.0.0").as_deref(), Some("2.0.0"));
    }

    #[test]
    fn mesma_versao_ou_anterior_nao_avisa() {
        assert_eq!(mais_nova("1.0.0", "v1.0.0"), None);
        assert_eq!(mais_nova("1.2.0", "v1.1.9"), None);
    }

    #[test]
    fn tag_fora_do_padrao_nao_avisa() {
        assert_eq!(mais_nova("1.0.0", "v1.1.0-beta"), None);
        assert_eq!(mais_nova("1.0.0", "nightly"), None);
        assert_eq!(mais_nova("1.0.0", "v1.1"), None);
    }
}
