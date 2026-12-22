mod models;
mod engine;
mod backup;
mod database;
mod system;
mod i18n;
mod notifications;
mod secrets;
mod tui;
mod atualizacao;

#[cfg(test)]
mod testing_http;

use crate::models::{AppConfig, GlobalSettings};
use crate::i18n::Language;
use std::sync::OnceLock;

#[cfg(not(windows))]
static DAEMON_LOCK: OnceLock<std::fs::File> = OnceLock::new();
#[cfg(windows)]
static DAEMON_LOCK: OnceLock<usize> = OnceLock::new();

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetConsoleWindow() -> *mut std::ffi::c_void;
    fn CreateMutexW(lpMutexAttributes: *mut std::ffi::c_void, bInitialOwner: i32, lpName: *const u16) -> *mut std::ffi::c_void;
    fn GetLastError() -> u32;
    fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn SetForegroundWindow(hwnd: *mut std::ffi::c_void) -> i32;
    fn ShowWindow(hwnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
    fn IsIconic(hwnd: *mut std::ffi::c_void) -> i32;
    fn GetForegroundWindow() -> *mut std::ffi::c_void;
}

// H15: entre soltar o lock do mutex nomeado (para o daemon poder adquiri-lo) e o daemon
// de fato conseguir travá-lo, existe uma janela TOCTOU — uma segunda instância da TUI
// lançada nesse intervalo também vê "daemon não está rodando" e dispara sua própria
// elevação, resultando em um segundo prompt de UAC. Um mutex nomeado do Windows não pode
// ser "transferido" entre processos sem inheritance de handle (complexo e frágil aqui),
// então em vez disso usamos um marcador em arquivo com debounce curto: se alguém já
// disparou uma tentativa de elevação nos últimos 10s, pula — fecha a janela prática
// (múltiplas instâncias lançadas quase juntas) sem eliminar a corrida em nível de SO,
// que de qualquer forma é inofensiva (a segunda instância do daemon só sai com exit(1)).
fn should_skip_daemon_elevation() -> bool {
    let marker = crate::system::get_data_dir().join("daemon_elevation.marker");
    if let Ok(meta) = std::fs::metadata(&marker) {
        if let Ok(modified) = meta.modified() {
            if let Ok(elapsed) = std::time::SystemTime::now().duration_since(modified) {
                if elapsed < std::time::Duration::from_secs(10) {
                    return true;
                }
            }
        }
    }
    let _ = std::fs::write(&marker, b"");
    false
}

/// Devolve o primeiro plano a esta janela depois que o pedido de elevacao do daemon o
/// rouba. O UAC pode demorar, por isso insiste por alguns segundos.
///
/// Nao mexe em janela minimizada: ali o usuario a tirou da frente de proposito, e
/// restaurar seria o programa desfazendo o que ele acabou de fazer.
#[cfg(windows)]
fn bring_console_to_foreground() {
    tokio::spawn(async {
        for _ in 0..5 {
            tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
            unsafe {
                let hwnd = GetConsoleWindow();
                if hwnd.is_null() || IsIconic(hwnd) != 0 {
                    return;
                }
                if GetForegroundWindow() != hwnd {
                    SetForegroundWindow(hwnd);
                }
            }
        }
    });
}

#[cfg(windows)]
fn try_acquire_daemon_lock() -> Option<usize> {
    try_acquire_named_lock("Global\\BahckupManagerDaemonLock")
}

/// Toma o mutex nomeado que garante um daemon só. Separado de quem pergunta para poder
/// ser testado com um nome que o próprio teste escolhe — o nome de verdade pertence ao
/// daemon instalado, que está no ar.
#[cfg(windows)]
fn try_acquire_named_lock(nome: &str) -> Option<usize> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = std::ffi::OsStr::new(nome)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr());
        if handle.is_null() {
            None
        } else if GetLastError() == 183 {
            // ERROR_ALREADY_EXISTS: o mutex já existe e não nos pertence.
            // Fechar o handle recém-criado para não vazar o recurso.
            CloseHandle(handle);
            None
        } else {
            Some(handle as usize)
        }
    }
}

#[cfg(windows)]
fn release_daemon_lock(handle: usize) {
    unsafe {
        CloseHandle(handle as *mut std::ffi::c_void);
    }
}

/// Separates the daemon from the terminal: it would write over the interface, and closing the
/// terminal ends every process of the terminal's group.
#[cfg(not(windows))]
fn detached(command: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    command.process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

#[cfg(not(windows))]
fn release_daemon_lock(_file: std::fs::File) {
    // Drop takes care of closing the file
}

#[cfg(not(windows))]
fn try_acquire_daemon_lock() -> Option<std::fs::File> {
    if let Ok(file) = std::fs::File::create(crate::system::get_data_dir().join("engine.lock")) {
        if fs2::FileExt::try_lock_exclusive(&file).is_ok() {
            return Some(file);
        }
    }
    None
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = crate::system::cleanup_legacy_registry();

    let args: Vec<String> = std::env::args().collect();
    let is_daemon = args.contains(&"--daemon".to_string());

    // O programa e uma interface de terminal, e precisa conseguir trazer a propria janela
    // para a frente quando o usuario tenta abrir uma segunda. Sob um terminal moderno
    // (ConPTY) isso e impossivel: o `GetConsoleWindow` devolve uma pseudo-janela, nao a que
    // aparece na tela, e nao ha API publica ligando uma a outra. O `conhost.exe` aceita um
    // comando para executar e da a ele um console classico, entao nos relancamos por ele
    // uma unica vez. A variavel de ambiente evita o laco — e quem preferir o terminal
    // moderno pode defini-la para desligar este comportamento.
    //
    // Numa sessao SSH nao se relanca: o console novo nasce numa sessao sem area de
    // trabalho, invisivel, e quem digitou `bahman` ve o prompt voltar e mais nada. Medido.
    // Ali o terminal remoto ja e o terminal certo, e a janela que o relancamento buscava
    // nao existe de qualquer forma.
    #[cfg(windows)]
    if !is_daemon
        && std::env::var("BAHMAN_CONSOLE_CLASSICO").is_err()
        && std::env::var("SSH_CONNECTION").is_err()
        && crate::system::sob_conpty()
    {
        // Conferir a vaga antes de relancar: sem isso a segunda instancia abre um
        // console novo so para descobrir que ja ha uma janela e fechar em seguida — o
        // retangulo preto que pisca na tela. A trava e solta logo, para o processo
        // relancado conseguir pega-la.
        match crate::system::acquire_tui_lock() {
            crate::system::TuiInstance::Unica(trava) => drop(trava),
            crate::system::TuiInstance::JaAberta { focada } => {
                if !focada {
                    crate::system::aviso_janela_ja_aberta();
                }
                return Ok(());
            }
        }

        use std::os::windows::process::CommandExt;
        if let Ok(exe) = std::env::current_exe() {
            let relancado = std::process::Command::new(r"C:\Windows\System32\conhost.exe")
                .arg(&exe)
                .args(&args[1..])
                .env("BAHMAN_CONSOLE_CLASSICO", "1")
                .creation_flags(0x0000_0010) // CREATE_NEW_CONSOLE
                .spawn();
            if relancado.is_ok() {
                return Ok(());
            }
            // Se o conhost nao estiver disponivel, seguimos no terminal atual: perde-se o
            // foco automatico entre janelas, nada mais.
        }
    }

    // Uma janela da TUI por vez. Duas janelas abertas se sobrescrevem ao salvar: a última
    // a gravar vence e um job criado na outra some. Mesclar não resolveria — o
    // `secrets.dat` é regravado inteiro a partir da configuração em memória, então o job
    // voltaria sem a chave de criptografia dele, o que é pior que perdê-lo.
    //
    // Vem antes de levantar o daemon de propósito: assim uma segunda janela não dispara
    // mais um pedido de elevação antes de ser barrada.
    let _tui_lock = if is_daemon {
        None
    } else {
        match crate::system::acquire_tui_lock() {
            crate::system::TuiInstance::Unica(trava) => Some(trava),
            crate::system::TuiInstance::JaAberta { focada } => {
                // Quando a janela veio para a frente, ela mesma já é o aviso. Quando não
                // veio, é preciso dizer algo que sobreviva ao fechamento deste console.
                if !focada {
                    crate::system::aviso_janela_ja_aberta();
                }
                return Ok(());
            }
        }
    };

    if !is_daemon {
        // Modo Interativo (TUI)
        // Se o daemon não estiver rodando (conseguimos travar o lockfile), iniciamos ele em background
        if let Some(lock) = try_acquire_daemon_lock() {
            // Solta o lock para o daemon pegar
            release_daemon_lock(lock);

            // H15: fecha a janela prática da corrida TOCTOU descrita acima — se outra
            // instância já disparou uma elevação há pouco, não tenta de novo (só
            // continua para abrir a TUI normalmente).
            if !should_skip_daemon_elevation() {
                // Inicia o daemon elevado (fallback para quando Task Scheduler não existe)
                if let Ok(exe_path) = std::env::current_exe() {
                    for attempt in 0..3 {
                        // B: tokio::time::sleep em vez de std::thread::sleep — não bloqueia
                        // uma worker thread do runtime dentro de uma fn async. Só espera antes
                        // das tentativas de retry (não da primeira), para não alargar
                        // desnecessariamente a janela de corrida acima.
                        if attempt > 0 {
                            tokio::time::sleep(std::time::Duration::from_millis(100 * attempt)).await;
                        }

                        #[cfg(windows)]
                        use std::os::windows::process::CommandExt;
                        #[cfg(windows)]
                        let spawn_result = {
                            // B: escapar aspas simples (' -> '') no path antes de embutir no
                            // literal de string do PowerShell — sem isso, um path de
                            // instalação contendo apóstrofo (ex: "C:\Users\O'Brien\...")
                            // quebra a sintaxe do comando e a elevação do daemon falha.
                            let escaped_path = exe_path.display().to_string().replace('\'', "''");
                            std::process::Command::new("powershell")
                                .arg("-WindowStyle")
                                .arg("Hidden")
                                .arg("-Command")
                                .arg(format!("Start-Process -FilePath '{}' -ArgumentList '--daemon' -Verb RunAs -WindowStyle Hidden", escaped_path))
                                .creation_flags(0x00000008 | 0x00000200)
                                .spawn()
                        };

                        #[cfg(not(windows))]
                        let spawn_result = detached(std::process::Command::new(&exe_path).arg("--daemon")).spawn();

                        match spawn_result {
                            Ok(_) => break,
                            Err(e) if attempt == 2 => {
                                eprintln!("Erro ao iniciar daemon após 3 tentativas: {}", e);
                                crate::system::log_startup_failure("daemon_elevation_spawn", &e.to_string());
                            }
                            Err(_) => continue,
                        }
                    }
                }
            }

            #[cfg(windows)]
            bring_console_to_foreground();
        }
    } else {
        // Modo Daemon (Motor em background)
        #[cfg(windows)]
        unsafe {
            let hwnd = GetConsoleWindow();
            if !hwnd.is_null() {
                ShowWindow(hwnd, 0); // SW_HIDE
            }
        }

        let lock_file = try_acquire_daemon_lock();
        if lock_file.is_none() {
            // Já existe um daemon rodando
            std::process::exit(1);
        }
        // H3: Mantém referência ao lock via OnceLock (sem vazamento intencional)
        let _ = DAEMON_LOCK.set(lock_file.unwrap());
    }

    // 0.5 Panic Hook para TUI (Apenas se não for daemon)
    if !is_daemon {
        let original_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic_info| {
            let _ = crossterm::terminal::disable_raw_mode();
            let _ = crossterm::execute!(
                std::io::stdout(),
                crossterm::terminal::LeaveAlternateScreen,
                crossterm::event::DisableMouseCapture
            );
            original_hook(panic_info);
        }));
    }

    // 1. Inicializar Banco de Dados para Logs
    if let Err(e) = database::init_db() {
        if is_daemon {
            crate::system::log_startup_failure("database_init_db", &e.to_string());
        }
        return Err(e.into());
    }

    // 2. Carregar Configurações (ou criar padrão se não existir)
    let mut logged = false;
    let config = loop {
        let loaded = AppConfig::load_or_create(|| {
            AppConfig {
                global_settings: GlobalSettings {
                    destination: crate::system::destino_padrao(),
                    interval_seconds: 3600,
                    retention_limit: 5,
                    run_delayed_backups: true,
                    language: Language::PtBr,
                    timezone: "Local".to_string(),
                    global_cloud_profile: None,
                    use_vss: false,
                    encryption_key: String::new(),
                    enable_compression: false,
                    notifications: crate::models::NotificationSettings::default(),
                    verify_interval_hours: 0,
                    retention_mode: crate::models::RetentionMode::Simple,
                    gfs_config: crate::models::GFSConfig::default(),
                    last_seen_version: String::new(),
                    debug_log: false,
                    check_updates: true,
                    cloud_folder_name: "BahckupManager".to_string(),
                    upload_mode: crate::models::UploadMode::StagingLocal,
                    ipc_port: 51423,
                    max_concurrent_backups: 3,
                    low_priority_backups: true,
                },
                cloud_profiles: vec![],
                jobs: vec![],
                secrets_needs_unlock: false,
            }
        });
        let e = match loaded {
            Ok(c) => break c,
            Err(e) => e.to_string(),
        };
        if !is_daemon {
            let path = AppConfig::get_config_path();
            return Err(format!("Não foi possível ler {:?} / Could not read it: {}", path, e).into());
        }
        // A synced folder or an antivirus may hold the file at boot: keep trying, because a
        // daemon that quits makes no backups.
        if !logged {
            crate::system::log_startup_failure("config_load", &e);
            logged = true;
        }
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    };
    // Migra segredos em texto puro (versões anteriores a essa funcionalidade) para
    // secrets.dat/secrets.key na primeira execução — é um no-op depois disso.
    let _ = crate::secrets::migrate_if_needed(&config, &crate::system::get_data_dir());

    // O `secrets.key` tem de servir às duas identidades: a do usuário, que usa a TUI, e a
    // do daemon, que roda como SYSTEM para os backups acontecerem sem ninguém logado.
    // Idempotente, chamado pelos dois lados — ver `secrets::garantir_acesso_do_servico`.
    let acesso = crate::secrets::garantir_acesso_do_servico(&crate::system::get_data_dir());
    if is_daemon {
        if acesso == crate::secrets::AcessoDoServico::NaoFoiPossivel
            && crate::system::get_data_dir().join("secrets.dat").exists()
        {
            crate::system::log_startup_failure(
                "secrets_sem_acesso",
                "O daemon não conseguiu abrir os segredos protegidos (chaves de backup e credenciais de nuvem).                  Abra o Bahckup Manager uma vez com a conta de quem instalou para liberar o acesso do serviço.",
            );
        }

        // Troca a tarefa do formato antigo (logon do usuário) para o novo (SYSTEM, no
        // boot). Feito pelo daemon porque ele já roda elevado, e só depois que os segredos
        // ficaram alcançáveis — na ordem inversa o daemon subiria sem conseguir lê-los.
        let pronto = matches!(
            acesso,
            crate::secrets::AcessoDoServico::SemSegredos
                | crate::secrets::AcessoDoServico::JaPronto
                | crate::secrets::AcessoDoServico::PonteCriada
                | crate::secrets::AcessoDoServico::ConvertidoParaOServico
        );
        // Só migra o que já existe: se o usuário desligou "Iniciar com o Windows", criar
        // a tarefa aqui religaria sozinho o que ele desligou.
        if pronto
            && crate::system::tarefa_do_daemon_existe()
            && !crate::system::tarefa_do_daemon_roda_sem_logon()
        {
            match crate::system::set_startup_enabled(true) {
                Ok(()) => eprintln!("Tarefa do daemon atualizada: passa a rodar sem usuário logado."),
                Err(e) => crate::system::log_startup_failure("tarefa_system", &e.to_string()),
            }
        }
    }

    // 3. Execução
    if is_daemon {
        // No modo daemon, apenas roda o motor infinitamente e não abre a TUI
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        // O daemon consome as mensagens e opcionalmente grava em arquivo de log
        let mut debug_enabled = config.global_settings.debug_log;
        
        tokio::spawn(async move {
            engine::start(config, tx).await;
        });

        let log_path = crate::system::get_data_dir().join("daemon.log");
        let mut log_file: Option<std::fs::File> = if debug_enabled {
            std::fs::OpenOptions::new().create(true).append(true).open(&log_path).ok()
        } else {
            None
        };
        let mut last_config_check = std::time::Instant::now();
        
        while let Some(msg) = rx.recv().await {
            // Re-verifica config a cada 30s para detectar toggle
            if last_config_check.elapsed() > std::time::Duration::from_secs(30) {
                if let Ok(cfg) = crate::models::AppConfig::load() {
                    if cfg.global_settings.debug_log != debug_enabled {
                        debug_enabled = cfg.global_settings.debug_log;
                        if debug_enabled {
                            log_file = std::fs::OpenOptions::new().create(true).append(true).open(&log_path).ok();
                        } else {
                            log_file = None;
                        }
                    }
                }
                last_config_check = std::time::Instant::now();
            }
            
            if debug_enabled {
                if let Some(ref mut f) = log_file {
                    use std::io::Write;
                    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
                    let _ = writeln!(f, "[{}] {}", ts, msg);
                }
            }
        }
        
    } else {
        // No modo TUI, apenas inicializa o aplicativo visual.
        // Como o daemon já foi levantado no background ali em cima, ele quem faz os backups.
        // A TUI não precisa mais inicializar o engine::start!
        
        let (_, rx) = tokio::sync::mpsc::unbounded_channel();
        tui::run_tui(rx, config).await?;
    }

    Ok(())
}

#[cfg(test)]
mod testes_de_inicializacao {
    use super::*;

    /// A trava que garante um daemon só. Com ela tomada, uma segunda instância tem de
    /// desistir — é o que impede dois daemons fazendo o mesmo backup ao mesmo tempo.
    #[cfg(windows)]
    #[test]
    fn a_trava_do_daemon_so_deixa_um_processo_entrar() {
        // Namespace Local: criar no Global exige privilégio que um processo comum não tem.
        let nome = r"Local\BahmanTesteTravaDoDaemon";

        let primeira = try_acquire_named_lock(nome).expect("a primeira tentativa tem de conseguir");
        assert!(
            try_acquire_named_lock(nome).is_none(),
            "a segunda instância tem de desistir enquanto a primeira segura a trava"
        );

        release_daemon_lock(primeira);
        let depois = try_acquire_named_lock(nome).expect("solta a trava, a próxima tem de conseguir");
        release_daemon_lock(depois);
    }

    #[cfg(not(windows))]
    #[test]
    fn the_daemon_leaves_the_process_group_of_the_terminal() {
        let mut child = detached(std::process::Command::new("sleep").arg("30")).spawn().unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        // "pid (name) state ppid pgrp ...": the group must be its own.
        let group = stat.rsplit(')').next().unwrap().split_whitespace().nth(2).unwrap().to_string();
        assert_eq!(group, child.id().to_string());
    }

    /// Debounce de 10 s do pedido de elevação: duas janelas da TUI abertas quase juntas
    /// não podem gerar dois prompts de UAC.
    #[test]
    fn o_pedido_de_elevacao_nao_se_repete_dentro_de_dez_segundos() {
        let marcador = crate::system::get_data_dir().join("daemon_elevation.marker");
        let guardado = std::fs::read(&marcador).ok();

        let _ = std::fs::remove_file(&marcador);
        assert!(!should_skip_daemon_elevation(), "sem marcador, a primeira tem de poder elevar");
        assert!(marcador.exists(), "a primeira tem de deixar o marcador");
        assert!(should_skip_daemon_elevation(), "a segunda, logo em seguida, tem de pular");

        // Marcador velho: a janela já fechou e uma nova tentativa é legítima.
        let antigo = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let f = std::fs::File::options().write(true).open(&marcador).unwrap();
        f.set_modified(antigo).unwrap();
        drop(f);
        assert!(!should_skip_daemon_elevation(), "passados 10 s, pode tentar de novo");

        match guardado {
            Some(d) => std::fs::write(&marcador, d).unwrap(),
            None => { let _ = std::fs::remove_file(&marcador); }
        }
    }
}
