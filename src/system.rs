#![allow(dead_code)]
use std::path::Path;

// ============================
// BOOT.JSON - Custom paths
// ============================

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct BootConfig {
    pub config_path: Option<String>,
    pub log_path: Option<String>,
}

impl BootConfig {
    const BOOT_FILE: &'static str = "boot.json";

    pub fn get_boot_path() -> std::path::PathBuf {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                return exe_dir.join(Self::BOOT_FILE);
            }
        }
        std::path::PathBuf::from(Self::BOOT_FILE)
    }

    pub fn load() -> Option<Self> {
        let path = Self::get_boot_path();
        if path.exists() {
            let content = std::fs::read_to_string(&path).ok()?;
            serde_json::from_str(&content).ok()
        } else {
            None
        }
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(Self::get_boot_path(), json)?;
        Ok(())
    }
}
/// `true` se `dir` está dentro de "Arquivos de Programas".
///
/// Instalações novas vão para lá (ver `installer/setup.iss`): a pasta antiga,
/// `C:\BahckupManager`, herda a permissão padrão da raiz de `C:\`, que deixa **qualquer
/// usuário logado** alterar os arquivos de dentro — inclusive o próprio `bahman.exe`, que
/// o Agendador de Tarefas roda elevado a cada logon, e o `boot.json` lido ao lado dele.
fn is_under_program_files(dir: &Path) -> bool {
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|pf| dir.starts_with(std::path::Path::new(&pf)))
}

/// Pasta onde ficam `config.json`, `secrets.dat`, `history.db` e os catálogos.
///
/// Ordem: `boot.json` → subpasta `dados` em uso → pasta do executável →
/// `%ProgramData%\BahckupManager` em uso → subpasta `dados` recém-criada → `%ProgramData%`.
/// A ordem exata e o porquê de cada degrau estão em `escolher_pasta_de_dados`.
///
/// A pasta do executável continua valendo sempre que já existe um `config.json` lá (toda
/// instalação feita até aqui, e `cargo run` em desenvolvimento) — ninguém perde dado ao
/// atualizar. Só quando o programa está em "Arquivos de Programas" e ainda não tem
/// configuração ao lado é que os dados vão para `%ProgramData%`, porque ali o executável
/// fica protegido e a TUI (que roda sem elevação) ainda precisa de um lugar para gravar.
/// A regra dá a mesma resposta para a TUI e para o daemon, que é o essencial: os dois
/// precisam ler e gravar exatamente os mesmos arquivos.
/// H33: o daemon roda com janela oculta (sem console visível) e, quando disparado
/// pelo Agendador de Tarefas, não há terminal nenhum de onde ler stderr — sem isso,
/// uma falha de inicialização (banco de dados corrompido, elevação recusada, porta IPC
/// ocupada) fica completamente invisível para o usuário.
pub fn log_startup_failure(context: &str, detail: &str) {
    let log_path = get_data_dir().join("startup_errors.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        use std::io::Write;
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "[{}] {}: {}", ts, context, detail);
    }
}

/// Subpasta gravavel dentro da pasta do programa.
///
/// Existe para o usuario ter tudo num lugar so sem reabrir o buraco que o
/// `Permissions: users-modify` na pasta do programa abria: ali qualquer usuario logado
/// trocava o `bahman.exe` que a tarefa agendada roda elevado. Numa **subpasta** gravavel
/// ninguem substitui o executavel, e o programa nao carrega nada de dentro dela.
const DATA_SUBDIR: &str = "data";

/// Nome que a subpasta teve antes. Continua sendo aceito porque quem trocou so o
/// executavel, sem passar pelo instalador, nao teve a pasta renomeada — e abrir numa
/// pasta vazia pareceria perda de toda a configuracao.
const DATA_SUBDIR_ANTERIOR: &str = "dados";

/// Escolhe a pasta de dados a partir de caminhos, sem consultar o ambiente.
///
/// Separada de `get_data_dir` para a ordem poder ser testada. A ordem e o que importa aqui:
/// errar nela nao quebra nada visivelmente — o programa abre numa pasta vazia, mostra
/// "nenhuma tarefa" e o usuario acha que perdeu tudo.
fn escolher_pasta_de_dados(
    exe_dir: &Path,
    program_data: Option<&Path>,
    sob_program_files: bool,
) -> std::path::PathBuf {
    let data = exe_dir.join(DATA_SUBDIR);
    let anterior = exe_dir.join(DATA_SUBDIR_ANTERIOR);
    let pd = program_data.map(|p| p.join("BahckupManager"));

    // 1. Ja em uso na subpasta.
    if data.join("config.json").exists() {
        return data;
    }

    // 2. Subpasta com o nome anterior ainda em uso. O instalador renomeia, entao isto
    //    so pega quem trocou o executavel na mao.
    if anterior.join("config.json").exists() {
        return anterior;
    }

    // 3. Tudo ao lado do executavel: instalacao antiga em C:\BahckupManager, pasta de
    //    testes, e `cargo run`. Vem antes das outras para nao mudar nada do que ja existe.
    if exe_dir.join("config.json").exists() {
        return exe_dir.to_path_buf();
    }
    // The installer closes the program folder to other accounts, so a new installation outside
    // Program Files also keeps its data in the subfolder that the installer created.
    if !sob_program_files {
        return if data.is_dir() { data } else { exe_dir.to_path_buf() };
    }

    // 4. Instalacao anterior a subpasta, com os dados em %ProgramData%. Tem de vencer a
    //    subpasta recem-criada e vazia: senao atualizar o programa pareceria apagar tudo.
    if let Some(pd) = &pd {
        if pd.join("config.json").exists() {
            return pd.clone();
        }
    }

    // 5. Instalacao nova: o instalador criou a subpasta gravavel.
    if data.is_dir() {
        return data;
    }

    // 6. Sem subpasta e sem configuracao em lugar nenhum: %ProgramData%, como antes.
    if let Some(pd) = pd {
        return pd;
    }

    exe_dir.to_path_buf()
}

pub fn get_data_dir() -> std::path::PathBuf {
    // 1. Tentar carregar do boot.json se existir
    if let Some(boot) = BootConfig::load() {
        if let Some(path) = boot.config_path {
            return std::path::PathBuf::from(path);
        }
    }

    #[cfg(not(windows))]
    if let Some(dir) = pasta_de_dados_unix() {
        return dir;
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let program_data = std::env::var_os("ProgramData").map(std::path::PathBuf::from);
            let escolhida = escolher_pasta_de_dados(
                exe_dir,
                program_data.as_deref(),
                is_under_program_files(exe_dir),
            );
            if escolhida.is_dir() || std::fs::create_dir_all(&escolhida).is_ok() {
                return escolhida;
            }
            return exe_dir.to_path_buf();
        }
    }

    std::path::PathBuf::from(".")
}

/// Linux/macOS: o executável fica em `/usr/local/bin` ou parecido, onde o usuário não
/// grava. Os dados vão para `$XDG_DATA_HOME/bahckup-manager` (`~/.local/share/...`).
/// Um `config.json` ao lado do executável continua valendo (pasta portátil, `cargo run`,
/// os testes isolados), como no Windows.
#[cfg(not(windows))]
fn pasta_de_dados_unix() -> Option<std::path::PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let xdg = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let dir = escolher_pasta_de_dados_unix(&exe_dir, xdg.as_deref(), home.as_deref())?;
    (dir.is_dir() || std::fs::create_dir_all(&dir).is_ok()).then_some(dir)
}

#[cfg(not(windows))]
fn escolher_pasta_de_dados_unix(exe_dir: &Path, xdg_data: Option<&Path>, home: Option<&Path>) -> Option<std::path::PathBuf> {
    if exe_dir.join("config.json").exists() {
        return Some(exe_dir.to_path_buf());
    }
    let base = xdg_data.map(Path::to_path_buf).or_else(|| home.map(|h| h.join(".local/share")))?;
    Some(base.join("bahckup-manager"))
}

/// Pasta padrão de destino dos backups numa instalação nova.
pub fn destino_padrao() -> String {
    #[cfg(windows)]
    {
        r"C:\Backups".to_string()
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME").map(|h| format!("{}/Backups", h)).unwrap_or_else(|_| "Backups".to_string())
    }
}

#[cfg(all(test, not(windows)))]
mod testes_pasta_unix {
    use super::*;

    #[test]
    fn config_ao_lado_do_executavel_vence() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("config.json"), "{}").unwrap();
        assert_eq!(escolher_pasta_de_dados_unix(d.path(), None, Some(Path::new("/home/x"))).unwrap(), d.path());
    }

    #[test]
    fn sem_config_vai_para_xdg_ou_local_share() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            escolher_pasta_de_dados_unix(d.path(), Some(Path::new("/dados")), Some(Path::new("/home/x"))).unwrap(),
            Path::new("/dados/bahckup-manager")
        );
        assert_eq!(
            escolher_pasta_de_dados_unix(d.path(), None, Some(Path::new("/home/x"))).unwrap(),
            Path::new("/home/x/.local/share/bahckup-manager")
        );
    }
}

// ============================
// TASK SCHEDULER - Start with Windows (elevated)
// ============================

const TASK_NAME: &str = "BahckupManagerDaemon";

// M: `schtasks /Query` (usado antes) só falha se a tarefa não existir — se o usuário
// desabilitar a tarefa manualmente pelo Agendador de Tarefas (sem excluí-la), continuava
// reportando "Sim". Usa `Get-ScheduledTask` (objeto .NET) em vez de tentar re-parsear a
// saída de texto do schtasks, que além disso é localizada (varia com o idioma do
// Windows) — o valor do enum `.State` do PowerShell não muda com o idioma.
#[cfg(windows)]
pub fn is_startup_enabled() -> bool {
    let output = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-ScheduledTask -TaskName '{}' -ErrorAction SilentlyContinue).State", TASK_NAME),
        ])
        .output();

    match output {
        Ok(o) => {
            let state = String::from_utf8_lossy(&o.stdout).trim().to_string();
            !state.is_empty() && state != "Disabled"
        }
        Err(_) => false,
    }
}

/// A tarefa agendada ja esta no formato que roda sem ninguem logado?
///
/// Os dois marcadores: conta SYSTEM e gatilho de inicializacao da maquina. O formato
/// antigo (ONLOGON, conta do usuario) so sobe quando alguem entra na sessao.
#[cfg(windows)]
pub fn tarefa_do_daemon_roda_sem_logon() -> bool {
    // H: comparar com o texto 'SYSTEM' nao funciona — o nome da conta e TRADUZIDO
    // (em portugues vem 'SISTEMA'), e a verificacao nunca casava. O daemon entao
    // recriava a tarefa a cada subida, religando o inicio automatico de quem o tivesse
    // desligado. O SID nao muda com o idioma; `LogonType` e um enum, tambem nao.
    let script = format!(
        "$t = Get-ScheduledTask -TaskName '{}' -ErrorAction SilentlyContinue;          if (-not $t) {{ 'nao'; exit }};          $sid = try {{ (New-Object System.Security.Principal.NTAccount($t.Principal.UserId)).Translate([System.Security.Principal.SecurityIdentifier]).Value }} catch {{ '' }};          $ehSistema = ($sid -eq 'S-1-5-18') -or ($sid -eq '' -and $t.Principal.LogonType -eq 'ServiceAccount');          $noBoot = [bool]($t.Triggers | Where-Object {{ $_.CimClass.CimClassName -eq 'MSFT_TaskBootTrigger' }});          if ($ehSistema -and $noBoot) {{ 'sim' }} else {{ 'nao' }}",
        TASK_NAME
    );
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "sim")
        .unwrap_or(false)
}

/// A tarefa existe, em qualquer formato? Diferente de `is_startup_enabled`, que diz se
/// ela esta HABILITADA. Quem migra o formato precisa saber se ha o que migrar: recriar
/// uma tarefa que o usuario apagou de proposito religaria o inicio automatico sozinho.
#[cfg(windows)]
pub fn tarefa_do_daemon_existe() -> bool {
    let script = format!(
        "if (Get-ScheduledTask -TaskName '{}' -ErrorAction SilentlyContinue) {{ 'sim' }} else {{ 'nao' }}",
        TASK_NAME
    );
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "sim")
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn set_startup_enabled(enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    if enabled {
        let exe_path = std::env::current_exe()?;
        let tr = format!("\"{}\" --daemon", exe_path.to_string_lossy());
        // ONSTART + SYSTEM: o backup deixa de depender de alguem estar logado. Antes era
        // ONLOGON com a conta do usuario — medido: com a sessao encerrada, nenhum backup
        // rodava, e o buraco so aparecia no historico horas depois.
        let status = std::process::Command::new("schtasks")
            .args([
                "/Create", "/TN", TASK_NAME,
                "/TR", &tr,
                "/SC", "ONSTART",
                "/RU", "SYSTEM",
                "/RL", "HIGHEST",
                "/F",
            ])
            .stdout(std::process::Stdio::null())
            // H: o erro do schtasks ia para /dev/null e o usuário recebia só "Falha ao
            // criar tarefa agendada", sem saber o que fazer. A causa quase sempre é a
            // mesma: criar tarefa com /RL HIGHEST exige administrador, e a TUI não é.
            .stderr(std::process::Stdio::piped())
            .output()?;
        if !status.status.success() {
            if !processo_elevado() {
                return Err("Iniciar com o Windows precisa de privilégio de administrador: a tarefa agendada roda o serviço elevado. Abra o programa como administrador uma vez para ligar esta opção.".into());
            }
            let detalhe = String::from_utf8_lossy(&status.stderr).trim().to_string();
            return Err(if detalhe.is_empty() {
                "Falha ao criar tarefa agendada".to_string()
            } else {
                format!("Falha ao criar tarefa agendada: {}", detalhe)
            }
            .into());
        }

        // Ajustar configurações da tarefa agendada via PowerShell
        let _ = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                // Reinicio em caso de falha: o daemon agora roda por semanas sem
                // ninguem olhando, e antes uma queda so era notada quando faltava backup.
                &format!("Set-ScheduledTask -TaskName '{}' -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -Compatibility Win8 -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1))", TASK_NAME)
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        // O gatilho e de inicializacao da maquina: sem isto o daemon so subiria no
        // proximo boot.
        let _ = std::process::Command::new("schtasks")
            .args(["/Run", "/TN", TASK_NAME])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    } else {
        let _ = std::process::Command::new("schtasks")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }

    // Limpar entrada antiga do registry se existir
    let _ = cleanup_legacy_registry();
    
    Ok(())
}

// ============================
// SYSTEMD - Iniciar com o sistema (Linux)
// ============================

#[cfg(not(windows))]
const UNIT_NAME: &str = "bahckup-manager.service";

/// Unidade de usuário: o daemon roda com a conta de quem usa a TUI, a mesma que abre a
/// chave local dos segredos (ver `secrets::dpapi`).
#[cfg(not(windows))]
fn unit_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("systemd/user").join(UNIT_NAME))
}

#[cfg(not(windows))]
fn unit_conteudo(exe: &Path) -> String {
    // Aspas no ExecStart: o caminho pode ter espaço. Restart=on-failure com espera, como
    // o RestartCount da tarefa do Windows.
    format!(
        "[Unit]
Description=Bahckup Manager (daemon de backup)
After=network-online.target

[Service]
ExecStart=\"{}\" --daemon
Restart=on-failure
RestartSec=60

[Install]
WantedBy=default.target
",
        exe.display()
    )
}

#[cfg(not(windows))]
fn systemctl_user(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new("systemctl").arg("--user").args(args).output()
}

#[cfg(not(windows))]
pub fn is_startup_enabled() -> bool {
    systemctl_user(&["is-enabled", UNIT_NAME])
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
        .unwrap_or(false)
}

/// Só o Windows tem a migração do formato antigo da tarefa.
#[cfg(not(windows))]
pub fn tarefa_do_daemon_roda_sem_logon() -> bool {
    true
}

#[cfg(not(windows))]
pub fn tarefa_do_daemon_existe() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_startup_enabled(enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    let unit = unit_path().ok_or("Sem HOME: não há onde gravar a unidade do systemd")?;
    if enabled {
        let exe = std::env::current_exe()?;
        std::fs::create_dir_all(unit.parent().unwrap())?;
        std::fs::write(&unit, unit_conteudo(&exe))?;
        let _ = systemctl_user(&["daemon-reload"]);
        // Sem `--now`: o daemon já está no ar (a TUI o sobe), e um segundo sairia na hora.
        let o = systemctl_user(&["enable", UNIT_NAME])
            .map_err(|e| format!("systemctl não encontrado ({}). Sem systemd, inicie `bahman --daemon` pelo mecanismo de inicialização do sistema.", e))?;
        if !o.status.success() {
            return Err(format!("systemctl --user enable falhou: {}", String::from_utf8_lossy(&o.stderr).trim()).into());
        }
        // Sem "linger" a unidade de usuário só sobe quando alguém faz login. Pode exigir
        // permissão; se falhar, o README explica o comando.
        if let Ok(user) = std::env::var("USER") {
            let _ = std::process::Command::new("loginctl").args(["enable-linger", &user]).output();
        }
    } else {
        let _ = systemctl_user(&["disable", UNIT_NAME]);
        let _ = std::fs::remove_file(&unit);
        let _ = systemctl_user(&["daemon-reload"]);
    }
    Ok(())
}

#[cfg(all(test, not(windows)))]
#[test]
fn unidade_systemd_aponta_para_o_executavel_com_aspas() {
    let u = unit_conteudo(Path::new("/opt/meu app/bahman"));
    assert!(u.contains("ExecStart=\"/opt/meu app/bahman\" --daemon\n"));
    assert!(u.contains("WantedBy=default.target"));
}

pub fn cleanup_legacy_registry() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey_with_flags("Software\\Microsoft\\Windows\\CurrentVersion\\Run", KEY_WRITE) {
            let _ = key.delete_value("Bahman");
            let _ = key.delete_value("BahckupManager");
        }
    }
    Ok(())
}

// ============================
// OPEN FOLDER - Launch Explorer
// ============================

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn SetPriorityClass(hProcess: *mut std::ffi::c_void, dwPriorityClass: u32) -> i32;
    fn GetLastError() -> u32;
}

/// Liga/desliga o modo "segundo plano" do Windows para o processo: CPU, disco e memória com
/// prioridade mínima — um jogo ou outro programa em uso sempre tem preferência. Só o daemon
/// executa backups, então afeta só ele. Retorna `true` se o modo pedido está em vigor.
#[cfg(windows)]
pub fn set_background_mode(enabled: bool) -> bool {
    const PROCESS_MODE_BACKGROUND_BEGIN: u32 = 0x0010_0000;
    const PROCESS_MODE_BACKGROUND_END: u32 = 0x0020_0000;
    const ERROR_PROCESS_MODE_ALREADY_BACKGROUND: u32 = 402;
    const ERROR_PROCESS_MODE_NOT_BACKGROUND: u32 = 403;
    let mode = if enabled { PROCESS_MODE_BACKGROUND_BEGIN } else { PROCESS_MODE_BACKGROUND_END };
    // SAFETY: GetCurrentProcess devolve um pseudo-handle sempre válido; SetPriorityClass
    // não guarda ponteiros.
    unsafe {
        if SetPriorityClass(GetCurrentProcess(), mode) != 0 {
            return true;
        }
        // Já estar no modo pedido (vários jobs seguidos) não é erro.
        matches!(GetLastError(), ERROR_PROCESS_MODE_ALREADY_BACKGROUND | ERROR_PROCESS_MODE_NOT_BACKGROUND)
    }
}

#[cfg(not(windows))]
pub fn set_background_mode(_enabled: bool) -> bool {
    false
}

pub fn open_folder(path: &str) {
    if Path::new(path).exists() {
        open_external(path);
    }
}

/// Opens a folder or a web page with the desktop's default program. Does nothing on a
/// headless server, so the caller must also show the address.
pub fn open_external(target: &str) {
    let program = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    // xdg-open writes to the terminal when it fails, over the interface.
    let _ = std::process::Command::new(program)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}


// ============================
// TIMEZONE HELPERS
// ============================

/// Converte uma string datetime UTC (ISO 8601) para o timezone configurado.
/// Formato de saída: "YYYY-MM-DD HH:MM:SS"
pub fn format_utc_to_tz(utc_str: &str, tz_setting: &str) -> String {
    let parsed = chrono::DateTime::parse_from_rfc3339(utc_str)
        .or_else(|_| chrono::DateTime::parse_from_str(utc_str, "%Y-%m-%dT%H:%M:%S%.f+00:00"))
        .or_else(|_| {
            // Tentar formato sem fuso (assumir UTC)
            chrono::NaiveDateTime::parse_from_str(utc_str, "%Y-%m-%dT%H:%M:%S%.f")
                .map(|naive| naive.and_utc().fixed_offset())
        });

    let dt = match parsed {
        Ok(dt) => dt.with_timezone(&chrono::Utc),
        Err(_) => return utc_str.to_string(), // fallback: retorna original
    };

    if tz_setting.eq_ignore_ascii_case("UTC") {
        return dt.format("%Y-%m-%d %H:%M:%S").to_string();
    }

    if tz_setting.eq_ignore_ascii_case("Local") {
        let local: chrono::DateTime<chrono::Local> = dt.into();
        return local.format("%Y-%m-%d %H:%M:%S").to_string();
    }

    if let Ok(tz) = tz_setting.parse::<chrono_tz::Tz>() {
        return dt.with_timezone(&tz).format("%Y-%m-%d %H:%M:%S").to_string();
    }

    // Fallback para local
    let local: chrono::DateTime<chrono::Local> = dt.into();
    local.format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Retorna timestamp atual formatado no timezone configurado (para nomes de backup).
/// Formato: "YYYYMMDD_HHMMSS"
pub fn now_timestamp_in_tz(tz_setting: &str) -> String {
    if tz_setting.eq_ignore_ascii_case("UTC") {
        return chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
    }

    if tz_setting.eq_ignore_ascii_case("Local") {
        return chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    }

    if let Ok(tz) = tz_setting.parse::<chrono_tz::Tz>() {
        return chrono::Utc::now().with_timezone(&tz).format("%Y%m%d_%H%M%S").to_string();
    }

    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

#[cfg(all(test, windows))]
mod tests {
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQueryInformationProcess(
            process: *mut std::ffi::c_void,
            class: u32,
            info: *mut std::ffi::c_void,
            len: u32,
            ret_len: *mut u32,
        ) -> i32;
    }

    /// Prioridade de I/O do processo (0 = muito baixa, 2 = normal).
    fn io_priority() -> u32 {
        const PROCESS_IO_PRIORITY: u32 = 33;
        let mut value: u32 = 99;
        let status = unsafe {
            NtQueryInformationProcess(
                super::GetCurrentProcess(),
                PROCESS_IO_PRIORITY,
                &mut value as *mut u32 as *mut _,
                4,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, 0, "NtQueryInformationProcess falhou");
        value
    }

    #[test]
    fn background_mode_lowers_and_restores_io_priority() {
        // H: o que se verifica é o modo ligado e desligado, não o valor exato ao
        // desligar. O Windows não empilha `BACKGROUND_BEGIN`: se o processo já estiver
        // em segundo plano ao entrar aqui — e num runner de integração contínua está,
        // medido: a prioridade de partida é 0 —, o nosso BEGIN é um no-op tolerado e o
        // END devolve a prioridade de quem entrou no modo primeiro, não a que lemos.
        // Exigir a ida e volta simétrica era afirmar a contabilidade interna do Windows.
        assert!(super::set_background_mode(true));
        assert!(super::set_background_mode(true), "pedir de novo não pode falhar (vários jobs seguidos)");
        assert_eq!(io_priority(), 0, "modo segundo plano deveria deixar o disco em prioridade muito baixa");

        assert!(super::set_background_mode(false));
        assert_ne!(io_priority(), 0, "ao desligar, o disco não pode continuar em prioridade mínima");
    }
}

// ---------------------------------------------------------------------------------------
// Uma janela da TUI por vez
// ---------------------------------------------------------------------------------------

/// Segura a trava enquanto a TUI estiver aberta. O Windows libera a trava sozinho quando o
/// processo morre — inclusive se travar ou for finalizado à força — então um fechamento
/// anormal não deixa ninguém trancado para fora.
pub struct TuiLock(std::fs::File, std::path::PathBuf);

impl Drop for TuiLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.0);
        let _ = std::fs::remove_file(self.1.join(TUI_WINDOW_FILENAME));
        let _ = std::fs::remove_file(self.1.join(TUI_FOCUS_FILENAME));
    }
}

/// Marcador que o instalador deixa para a TUI mostrar o aviso de primeira execucao.
///
/// Mora na pasta de dados, nao ao lado do executavel: em Arquivos de Programas so
/// administrador grava, e a TUI roda sem elevacao - nao conseguiria apaga-lo, e o aviso
/// voltaria a cada abertura para sempre.
pub fn marcador_primeira_execucao() -> std::path::PathBuf {
    get_data_dir().join(".first_run")
}

const TUI_LOCK_FILENAME: &str = "tui.lock";
/// Guarda o identificador da janela da instância aberta. Fica **fora** do arquivo travado
/// de propósito: no Windows o `LockFileEx` é obrigatório, não consultivo, e a segunda
/// instância não conseguiria ler um arquivo cuja faixa está travada. É o mesmo arranjo que
/// o `config.lock` já usa ao lado do `config.json`.
const TUI_WINDOW_FILENAME: &str = "tui.window";

/// Arquivo que a segunda instancia cria para pedir a primeira que se traga para a frente.
/// E o unico jeito que funciona quando a janela aberta e elevada: o Windows (UIPI) impede
/// um processo comum de mexer na janela de um elevado, mas nao impede o elevado de se
/// trazer para a frente sozinho quando recebe o direito via `AllowSetForegroundWindow`.
const TUI_FOCUS_FILENAME: &str = "tui.focus";

/// Tenta ser a única TUI aberta.
///
/// `Ok(trava)` quando conseguiu. `Err(())` quando já existe outra janela — nesse caso a
/// janela existente foi restaurada e trazida para a frente antes de devolver, para o
/// usuário cair de volta exatamente na tela onde estava.
pub enum TuiInstance {
    /// Conseguimos a vaga: esta e a janela.
    Unica(TuiLock),
    /// Ja havia outra. `focada` diz se conseguimos traze-la para a frente — quando
    /// conseguimos, a propria janela aparecendo ja e o aviso e nao precisa de mais nada.
    JaAberta { focada: bool },
}

pub fn acquire_tui_lock() -> TuiInstance {
    let dir = get_data_dir();
    match acquire_tui_lock_in(&dir) {
        Ok(trava) => TuiInstance::Unica(trava),
        Err(()) => TuiInstance::JaAberta { focada: focus_existing_window(&dir) },
    }
}

/// Caixa de aviso do Windows. Usada so quando nao deu para trazer a janela existente para
/// a frente: um `println!` aqui nao serve, porque o processo sai em seguida e o console
/// fecha junto — quem abriu pelo Explorer nunca chega a ler.
#[cfg(windows)]
pub fn aviso_janela_ja_aberta() {
    use std::os::windows::ffi::OsStrExt;
    let larga = |t: &str| -> Vec<u16> {
        std::ffi::OsStr::new(t).encode_wide().chain(std::iter::once(0)).collect()
    };
    let texto = larga("O Bahckup Manager já está aberto em outra janela.

Ela está piscando na barra de tarefas - clique nela para voltar de onde parou.");
    let titulo = larga("Bahckup Manager");
    unsafe {
        // MB_OK | MB_ICONINFORMATION
        MessageBoxW(std::ptr::null_mut(), texto.as_ptr(), titulo.as_ptr(), 0x40);
    }
}

#[cfg(not(windows))]
pub fn aviso_janela_ja_aberta() {
    eprintln!("O Bahckup Manager ja esta aberto em outra janela.");
}

fn acquire_tui_lock_in(dir: &std::path::Path) -> Result<TuiLock, ()> {
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(TUI_LOCK_FILENAME))
    {
        Ok(f) => f,
        // Sem poder criar a trava (pasta somente leitura), é melhor abrir do que travar o
        // usuário fora do próprio programa.
        Err(_) => return Err(()),
    };

    if fs2::FileExt::try_lock_exclusive(&file).is_err() {
        return Err(());
    }

    let _ = std::fs::write(dir.join(TUI_WINDOW_FILENAME), console_window_id().to_string());

    Ok(TuiLock(file, dir.to_path_buf()))
}

#[cfg(windows)]
fn console_window_id() -> u64 {
    unsafe { GetConsoleWindow() as u64 }
}

#[cfg(not(windows))]
fn console_window_id() -> u64 {
    0
}

/// Traz a janela ja aberta para a frente. `false` quando nao deu.
///
/// O Windows nao deixa um processo qualquer roubar o primeiro plano de outro: sem mais,
/// `SetForegroundWindow` so faz a barra de tarefas piscar. Anexar a nossa fila de entrada
/// a da janela alvo (`AttachThreadInput`) nos poe no mesmo contexto e libera a troca. Nao
/// e infalivel — um processo elevado continua tendo mais direito que um comum — por isso o
/// retorno e conferido em vez de presumido.
/// Tenta trazer `hwnd` para a frente. `true` so quando o primeiro plano passou mesmo a
/// pertencer a thread dona dela.
#[cfg(windows)]
unsafe fn tentar_ativar(hwnd: *mut std::ffi::c_void, alvo: u32, restaurar: bool) -> bool {
    let meu = GetCurrentThreadId();
    let anexado = alvo != meu && AttachThreadInput(meu, alvo, 1) != 0;

    if restaurar {
        ShowWindow(hwnd, 9); // SW_RESTORE
    }
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);

    if anexado {
        AttachThreadInput(meu, alvo, 0);
    }

    // O retorno de `SetForegroundWindow` mente em varios casos; quem decide e o primeiro
    // plano de verdade. Restaurar e assincrono, entao o resultado e conferido por um
    // instante em vez de lido uma vez so.
    for _ in 0..20 {
        let frente = GetForegroundWindow();
        if !frente.is_null() && GetWindowThreadProcessId(frente, std::ptr::null_mut()) == alvo {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    false
}

/// Tenta trazer `hwnd` para a frente. `true` so quando o primeiro plano passou mesmo a
/// pertencer a thread dona dela.
#[cfg(windows)]
unsafe fn trazer_para_frente(hwnd: *mut std::ffi::c_void) -> bool {
    if IsWindow(hwnd) == 0 {
        return false;
    }
    let alvo = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
    if alvo == 0 {
        return false;
    }

    // Ordem importa: restaurar dispara uma ativacao implicita, e feita antes de anexar a
    // fila ela e recusada e queima a unica troca de primeiro plano concedida.
    let estava_minimizada = IsIconic(hwnd) != 0;
    if tentar_ativar(hwnd, alvo, estava_minimizada) {
        return true;
    }

    // O Windows recusa que um processo roube o primeiro plano, mas **restaurar uma janela
    // minimizada e uma ativacao permitida** — na pratica, janela minimizada vinha e janela
    // apenas encoberta nao. Entao, so quando a tentativa direta falha, passamos pelo
    // caminho que ele aceita: minimizar e restaurar. Custa uma piscada, e por isso e a
    // segunda tentativa e nao a primeira.
    if !estava_minimizada {
        ShowWindow(hwnd, 6); // SW_MINIMIZE
        return tentar_ativar(hwnd, alvo, true);
    }
    false
}
/// Estamos rodando dentro de um terminal moderno (ConPTY) em vez do console classico?
///
/// Importa porque sob ConPTY o programa nao tem acesso a janela que o usuario ve — so a
/// uma pseudo-janela — e entao nao consegue se trazer para a frente.
#[cfg(windows)]
pub fn sob_conpty() -> bool {
    unsafe {
        let hwnd = GetConsoleWindow();
        !hwnd.is_null() && classe_da_janela(hwnd) == "PseudoConsoleWindow"
    }
}

#[cfg(not(windows))]
pub fn sob_conpty() -> bool {
    false
}

/// Traz a janela ja aberta para a frente. `false` quando nao deu — e ai quem chamou
/// precisa avisar o usuario de outro jeito.
///
/// **Limite conhecido:** so funciona no console classico do Windows. Sob o Windows
/// Terminal o programa roda em ConPTY, e `GetConsoleWindow` devolve uma pseudo-janela
/// (classe `PseudoConsoleWindow`) que nao e a que aparece na tela; a janela de verdade e
/// do terminal e nao ha API publica que ligue uma a outra. Tentar adivinha-la subindo a
/// arvore de processos foi testado e descartado: trazia para a frente uma janela de pasta
/// do Explorer. Nesses casos a funcao devolve `false` e o usuario recebe um aviso.
#[cfg(windows)]
fn focus_existing_window(dir: &std::path::Path) -> bool {
    let Ok(texto) = std::fs::read_to_string(dir.join(TUI_WINDOW_FILENAME)) else { return false };
    let Ok(id) = texto.lines().next().unwrap_or("").trim().parse::<u64>() else { return false };
    if id == 0 {
        return false;
    }
    unsafe {
        let hwnd = id as *mut std::ffi::c_void;
        if !eh_janela_de_tela(hwnd) {
            return false;
        }
        // Pedir primeiro: nao pisca e e o unico caminho que atravessa a elevacao.
        if pedir_foco(dir, hwnd) {
            return true;
        }
        trazer_para_frente(hwnd)
    }
}

/// Pede a instancia aberta que se traga para a frente, em vez de tentar arrasta-la daqui.
///
/// `AllowSetForegroundWindow` transfere a ela o direito de trocar o primeiro plano — que
/// nos temos por termos acabado de ser abertos pelo usuario e ela nao tem. Em seguida o
/// pedido vai por arquivo, que o laco da TUI confere a cada volta. Devolve `true` so
/// quando o primeiro plano passou mesmo a ser dela.
///
/// Resolve o caso que nenhuma manobra local resolve: janela aberta como administrador e
/// minimizada. Ali o UIPI recusa qualquer `ShowWindow`/`SetForegroundWindow` vindo de um
/// processo comum, mas a propria janela elevada pode se restaurar.
#[cfg(windows)]
unsafe fn pedir_foco(dir: &std::path::Path, hwnd: *mut std::ffi::c_void) -> bool {
    let mut pid: u32 = 0;
    let thread = GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || thread == 0 {
        return false;
    }
    AllowSetForegroundWindow(pid);

    let pedido = dir.join(TUI_FOCUS_FILENAME);
    if std::fs::write(&pedido, "1").is_err() {
        return false;
    }

    // Ate ~2 s, mas saindo assim que der. Se depois de meio segundo o arquivo continuar
    // intacto, do outro lado nao ha quem atenda (versao antiga, ou presa numa operacao) —
    // ai desiste logo em vez de deixar o usuario esperando.
    for volta in 0..40 {
        let frente = GetForegroundWindow();
        if !frente.is_null() && GetWindowThreadProcessId(frente, std::ptr::null_mut()) == thread {
            return true;
        }
        if volta == 10 && pedido.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // Nao deixar o pedido para tras: atendido tarde, a janela saltaria para a frente do
    // nada muito depois de o usuario ter desistido.
    let _ = std::fs::remove_file(&pedido);
    false
}

/// Caminho do arquivo de pedido, calculado uma vez para o laco da TUI nao repetir a
/// descoberta da pasta de dados a cada volta.
pub fn caminho_pedido_de_foco() -> std::path::PathBuf {
    get_data_dir().join(TUI_FOCUS_FILENAME)
}

/// Ha um pedido de foco esperando? Apaga ao ler, de proposito: deixado para tras, o
/// pedido seria atendido de novo a cada volta do laco e a janela ficaria se restaurando
/// sozinha. Separada do efeito na janela para poder ser testada.
fn consumir_pedido_de_foco(pedido: &std::path::Path) -> bool {
    if !pedido.exists() {
        return false;
    }
    let _ = std::fs::remove_file(pedido);
    true
}

/// Atende um pedido de foco deixado por outra instancia. Barato: so um `exists` por volta
/// do laco, e no caso comum o arquivo nao esta la.
#[cfg(windows)]
pub fn atender_pedido_de_foco(pedido: &std::path::Path) {
    if !consumir_pedido_de_foco(pedido) {
        return;
    }
    unsafe {
        let hwnd = GetConsoleWindow();
        if hwnd.is_null() {
            return;
        }
        ShowWindow(hwnd, 9); // SW_RESTORE
        SetForegroundWindow(hwnd);
    }
}

#[cfg(not(windows))]
pub fn atender_pedido_de_foco(_pedido: &std::path::Path) {}

/// Nome da classe da janela. E o unico jeito confiavel de distinguir o console de verdade
/// (`ConsoleWindowClass`) da pseudo-janela do ConPTY (`PseudoConsoleWindow`): as duas sao
/// visiveis, de topo e com titulo, entao nenhum outro teste as separa.
#[cfg(windows)]
unsafe fn classe_da_janela(hwnd: *mut std::ffi::c_void) -> String {
    let mut buf = [0u16; 128];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Janela que o usuario ve: de topo (sem dono), visivel, com titulo e que nao seja a
/// pseudo-janela do ConPTY — mexer nessa ultima faz o terminal restaurar a janela real e
/// desfazer logo em seguida, que e pior que nao fazer nada.
#[cfg(windows)]
unsafe fn eh_janela_de_tela(hwnd: *mut std::ffi::c_void) -> bool {
    IsWindow(hwnd) != 0
        && IsWindowVisible(hwnd) != 0
        && GetWindow(hwnd, 4).is_null() // GW_OWNER
        && GetWindowTextLengthW(hwnd) > 0
        && classe_da_janela(hwnd) != "PseudoConsoleWindow"
}
#[cfg(not(windows))]
fn focus_existing_window(_dir: &std::path::Path) -> bool { false }


// ---------------------------------------------------------------------------------------
// Estado do processo e do daemon
// ---------------------------------------------------------------------------------------

/// Este processo esta rodando elevado?
///
/// Serve para escolher a mensagem certa, nao para decidir permissao — quem decide e o
/// Windows, quando a operacao e tentada. Qualquer erro vira `false`: na duvida dizemos que
/// nao estamos elevados, que leva ao aviso mais util.
#[cfg(windows)]
pub fn processo_elevado() -> bool {
    unsafe {
        let mut token: *mut std::ffi::c_void = std::ptr::null_mut();
        // TOKEN_QUERY
        if OpenProcessToken(GetCurrentProcess(), 0x0008, &mut token) == 0 {
            return false;
        }
        let mut elevado: u32 = 0;
        let mut devolvido: u32 = 0;
        let ok = GetTokenInformation(
            token,
            20, // TokenElevation
            &mut elevado as *mut u32 as *mut std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
            &mut devolvido,
        );
        CloseHandle(token);
        ok != 0 && elevado != 0
    }
}

#[cfg(not(windows))]
pub fn processo_elevado() -> bool {
    false
}

/// O daemon esta no ar?
///
/// Importa porque a TUI nao executa backup: "executar agora" so marca o horario no
/// `config.json` para o daemon pegar. Sem daemon, a tecla nao produz backup nenhum.
///
/// Confere pelo mutex nomeado que o daemon segura enquanto vive. Usa `OpenMutexW`, nao
/// `CreateMutexW`: abrir nao cria nada, nao exige o privilegio de criar objeto global e nao
/// corre o risco de ficar momentaneamente dono do mutex que o daemon usa para se achar.
#[cfg(windows)]
pub fn daemon_esta_rodando() -> bool {
    mutex_existe(r"Global\BahckupManagerDaemonLock")
}

/// Existe um mutex nomeado com este nome? Separado de quem pergunta para poder ser
/// testado com um mutex que o próprio teste cria.
#[cfg(windows)]
fn mutex_existe(nome: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let largo: Vec<u16> = std::ffi::OsStr::new(nome)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        // SYNCHRONIZE: o acesso mais fraco que existe, só para saber se o objeto está lá.
        let handle = OpenMutexW(0x0010_0000, 0, largo.as_ptr());
        if handle.is_null() {
            // ERROR_ACCESS_DENIED: o objeto EXISTE, só não é nosso. Acontece desde que o
            // daemon passou a rodar como SYSTEM: a TUI, sem elevação, não consegue abrir
            // o mutex dele. Tratar isso como "não existe" fazia a TUI concluir que o
            // daemon estava fora do ar e disparar um segundo.
            return GetLastError() == 5;
        }
        CloseHandle(handle);
        true
    }
}

#[cfg(not(windows))]
pub fn daemon_esta_rodando() -> bool {
    std::fs::File::open(get_data_dir().join("engine.lock"))
        .map(|f| fs2::FileExt::try_lock_exclusive(&f).is_err())
        .unwrap_or(false)
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn SetForegroundWindow(hwnd: *mut std::ffi::c_void) -> i32;
    fn ShowWindow(hwnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
    fn IsIconic(hwnd: *mut std::ffi::c_void) -> i32;
    fn IsWindow(hwnd: *mut std::ffi::c_void) -> i32;
    fn GetWindowThreadProcessId(hwnd: *mut std::ffi::c_void, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: *mut std::ffi::c_void) -> i32;
    fn GetWindow(hwnd: *mut std::ffi::c_void, cmd: u32) -> *mut std::ffi::c_void;
    fn GetWindowTextLengthW(hwnd: *mut std::ffi::c_void) -> i32;
    fn GetClassNameW(hwnd: *mut std::ffi::c_void, buf: *mut u16, max: i32) -> i32;
    fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
    fn BringWindowToTop(hwnd: *mut std::ffi::c_void) -> i32;
    fn AllowSetForegroundWindow(pid: u32) -> i32;
    fn GetForegroundWindow() -> *mut std::ffi::c_void;
    fn MessageBoxW(hwnd: *mut std::ffi::c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn GetConsoleWindow() -> *mut std::ffi::c_void;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    fn OpenMutexW(acesso: u32, herdar: i32, nome: *const u16) -> *mut std::ffi::c_void;
}

#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(processo: *mut std::ffi::c_void, acesso: u32, token: *mut *mut std::ffi::c_void) -> i32;
    fn GetTokenInformation(
        token: *mut std::ffi::c_void,
        classe: u32,
        info: *mut std::ffi::c_void,
        tamanho: u32,
        devolvido: *mut u32,
    ) -> i32;
}

#[cfg(test)]
mod pasta_de_dados_tests {
    use super::*;

    fn com_config(dir: &Path) -> &Path {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("config.json"), "{}").unwrap();
        dir
    }

    #[test]
    fn fora_de_arquivos_de_programas_fica_tudo_junto() {
        // `cargo run`, pasta de testes e instalação antiga em C:\BahckupManager.
        let t = tempfile::tempdir().unwrap();
        let escolhida = escolher_pasta_de_dados(t.path(), None, false);
        assert_eq!(escolhida, t.path());
    }

    #[test]
    fn a_new_installation_outside_program_files_uses_the_data_subfolder() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join(DATA_SUBDIR)).unwrap();
        assert_eq!(escolher_pasta_de_dados(t.path(), None, false), t.path().join(DATA_SUBDIR));
        com_config(t.path());
        assert_eq!(escolher_pasta_de_dados(t.path(), None, false), t.path(), "an old installation stays where it is");
    }

    #[test]
    fn instalacao_existente_continua_em_program_data() {
        // O instalador novo cria a subpasta vazia. Se ela vencesse, atualizar o programa
        // abriria numa pasta sem tarefa nenhuma e pareceria perda de dados.
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Arquivos de Programas");
        std::fs::create_dir_all(exe.join(DATA_SUBDIR)).unwrap();
        let pd = t.path().join("ProgramData");
        com_config(&pd.join("BahckupManager"));

        let escolhida = escolher_pasta_de_dados(&exe, Some(&pd), true);
        assert_eq!(escolhida, pd.join("BahckupManager"));
    }

    #[test]
    fn instalacao_nova_usa_a_subpasta() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Arquivos de Programas");
        std::fs::create_dir_all(exe.join(DATA_SUBDIR)).unwrap();
        let pd = t.path().join("ProgramData");
        std::fs::create_dir_all(&pd).unwrap();

        let escolhida = escolher_pasta_de_dados(&exe, Some(&pd), true);
        assert_eq!(escolhida, exe.join(DATA_SUBDIR));
    }

    #[test]
    fn subpasta_com_o_nome_anterior_continua_valendo() {
        // Quem trocou só o executável não teve a pasta renomeada pelo instalador.
        // Ignorá-la abriria numa pasta vazia e pareceria perda de tudo.
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Arquivos de Programas");
        com_config(&exe.join(DATA_SUBDIR_ANTERIOR));

        let escolhida = escolher_pasta_de_dados(&exe, None, true);
        assert_eq!(escolhida, exe.join(DATA_SUBDIR_ANTERIOR));
    }

    #[test]
    fn o_nome_novo_vence_o_anterior() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Arquivos de Programas");
        com_config(&exe.join(DATA_SUBDIR));
        com_config(&exe.join(DATA_SUBDIR_ANTERIOR));

        let escolhida = escolher_pasta_de_dados(&exe, None, true);
        assert_eq!(escolhida, exe.join(DATA_SUBDIR));
    }

    #[test]
    fn subpasta_em_uso_vence_tudo() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Arquivos de Programas");
        com_config(&exe.join(DATA_SUBDIR));
        let pd = t.path().join("ProgramData");
        com_config(&pd.join("BahckupManager"));

        let escolhida = escolher_pasta_de_dados(&exe, Some(&pd), true);
        assert_eq!(escolhida, exe.join(DATA_SUBDIR));
    }

    #[test]
    fn sem_subpasta_e_sem_nada_cai_em_program_data() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Arquivos de Programas");
        std::fs::create_dir_all(&exe).unwrap();
        let pd = t.path().join("ProgramData");

        let escolhida = escolher_pasta_de_dados(&exe, Some(&pd), true);
        assert_eq!(escolhida, pd.join("BahckupManager"));
    }
}

#[cfg(all(test, windows))]
mod mutex_tests {
    use super::*;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(atributos: *mut std::ffi::c_void, dono: i32, nome: *const u16) -> *mut std::ffi::c_void;
    }

    #[test]
    fn ve_o_mutex_enquanto_ele_existe_e_deixa_de_ver_depois() {
        use std::os::windows::ffi::OsStrExt;
        // Namespace Local: criar no Global exige privilégio que um processo comum não tem.
        let nome = r"Local\BahmanTesteMutexExistencia";
        assert!(!mutex_existe(nome), "o mutex não deveria existir antes do teste criar");

        let largo: Vec<u16> = std::ffi::OsStr::new(nome)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 1, largo.as_ptr()) };
        assert!(!handle.is_null(), "não foi possível criar o mutex do teste");

        assert!(mutex_existe(nome), "com o mutex no ar, tem de enxergar");

        unsafe { CloseHandle(handle) };
        // É assim que o daemon some: o processo morre e o Windows solta o mutex sozinho.
        assert!(!mutex_existe(nome), "solto o mutex, não pode mais enxergar");
    }
}

#[cfg(test)]
mod tui_lock_tests {
    use super::*;

    #[test]
    fn pedido_de_foco_e_atendido_uma_vez_so() {
        let dir = tempfile::tempdir().unwrap();
        let pedido = dir.path().join(TUI_FOCUS_FILENAME);

        assert!(!consumir_pedido_de_foco(&pedido), "sem pedido, nada a atender");

        std::fs::write(&pedido, "1").unwrap();
        assert!(consumir_pedido_de_foco(&pedido), "o pedido tem de ser visto");
        assert!(
            !consumir_pedido_de_foco(&pedido),
            "atendido duas vezes: a janela se restauraria sozinha a cada volta do laco"
        );
        assert!(!pedido.exists());
    }

    #[test]
    fn pedido_pendente_nao_sobrevive_ao_fechamento_da_janela() {
        let dir = tempfile::tempdir().unwrap();
        let trava = acquire_tui_lock_in(dir.path()).unwrap();
        let pedido = dir.path().join(TUI_FOCUS_FILENAME);
        std::fs::write(&pedido, "1").unwrap();

        drop(trava);

        // Um pedido esquecido faria a proxima janela saltar para a frente do nada.
        assert!(!pedido.exists());
    }

    #[test]
    fn so_uma_janela_por_vez_e_a_vaga_volta_ao_fechar() {
        let dir = tempfile::tempdir().unwrap();

        let primeira = acquire_tui_lock_in(dir.path()).expect("a primeira janela tem de conseguir");
        assert!(dir.path().join("tui.window").exists(), "a janela aberta precisa deixar seu identificador para a outra achar");

        assert!(
            acquire_tui_lock_in(dir.path()).is_err(),
            "uma segunda janela não pode abrir: as duas se sobrescreveriam ao salvar"
        );

        drop(primeira);
        assert!(
            acquire_tui_lock_in(dir.path()).is_ok(),
            "a trava precisa ser liberada ao fechar, senão o usuário fica trancado para fora"
        );
    }
}
