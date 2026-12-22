//! O laço do daemon (`engine::start`) rodando de verdade: ele lê o `config.json`,
//! dispara os backups na hora marcada, grava os horários de volta e recarrega o arquivo
//! quando a TUI o altera.
//!
//! Todos `#[ignore]`: gravam `config.json` na pasta de dados e sobem o servidor IPC, então
//! só rodam numa instalação isolada (`BAHMAN_E2E_ISOLATED=1`). O `config.json` original é
//! restaurado ao fim.

use std::time::Duration;

use super::settings::ConfigSnapshot;
use super::*;
use crate::models::AppConfig;

/// Derruba o daemon e espera o que ele ja tinha mandado gravar chegar ao disco.
///
/// `abort()` nao cancela um `spawn_blocking` ja despachado: sem esta espera, uma gravacao
/// atrasada do `config.json` caia DEPOIS do `ConfigSnapshot` restaurar o arquivo. Foi
/// assim que os perfis de nuvem da instalacao de teste sumiram uma vez, levando junto as
/// credenciais das suites de nuvem.
async fn encerrar(daemon: tokio::task::JoinHandle<()>) {
    daemon.abort();
    let _ = daemon.await;
    tokio::time::sleep(Duration::from_millis(600)).await;
}

/// Uma porta de IPC livre: a 51423 do padrão é do daemon de verdade, que está instalado.
fn porta_livre() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

/// Config com os jobs dados, horário de IPC próprio, gravada no disco.
fn gravar(jobs: Vec<crate::models::JobConfig>, dest: &std::path::Path) -> AppConfig {
    let mut gs = global_settings(dest);
    gs.ipc_port = porta_livre();
    gs.interval_seconds = 3600;
    let config = AppConfig {
        global_settings: gs,
        cloud_profiles: vec![],
        jobs,
        secrets_needs_unlock: false,
    };
    config.save_merged().unwrap();
    config
}

/// The daemon starts with locked secrets and the user unlocks them: the backup must use the
/// real key, not the blank one it had in memory.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_reloads_the_key_after_the_secrets_are_unlocked() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_unlock") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut j = job("DaemonDestrava", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.encryption_key = "chave-do-job".into();
    j.next_backup_time = Some(chrono::Utc::now());
    let config = gravar(vec![j.clone()], &dest);

    let key_path = dir.join("secrets.key");
    let good_key = std::fs::read(&key_path).unwrap();
    std::fs::write(&key_path, b"locked").unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(crate::secrets::strip_for_write(&config), tx));
    let locked = esperar_mensagem(&mut rx, "não puderam ser abertos", Duration::from_secs(20)).await;
    std::fs::write(&key_path, good_key).unwrap();
    let started = esperar_mensagem(&mut rx, "Iniciando backup para o job: DaemonDestrava", Duration::from_secs(20)).await;
    let logs = {
        let id = j.job_id.clone();
        let mut logs = vec![];
        for _ in 0..20 {
            let id = id.clone();
            logs = tokio::task::spawn_blocking(move || logs_for(&id, 1)).await.unwrap();
            if !logs.is_empty() { break; }
        }
        logs
    };
    encerrar(daemon).await;

    locked.unwrap_or_else(|v| panic!("the daemon did not pause: {:?}", v));
    started.unwrap_or_else(|v| panic!("the daemon did not resume: {:?}", v));
    assert_eq!(logs[0].status, "SUCCESS");
    let snap = &snapshots(&dest, &j)[0];
    assert!(restore(snap, &w.path().join("plain"), None, false).is_err(), "the backup was written unencrypted");
    restore(snap, &w.path().join("ok"), derive("chave-do-job").as_ref(), false).unwrap();
}

/// Espera até `prazo` por uma mensagem do daemon que contenha `trecho`. Devolve tudo o
/// que chegou, para a mensagem de falha ser útil.
async fn esperar_mensagem(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
    trecho: &str,
    prazo: Duration,
) -> Result<Vec<String>, Vec<String>> {
    let fim = std::time::Instant::now() + prazo;
    let mut vistas = Vec::new();
    while std::time::Instant::now() < fim {
        match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
            Ok(Some(m)) => {
                let achou = m.contains(trecho);
                vistas.push(m);
                if achou {
                    return Ok(vistas);
                }
            }
            Ok(None) => break,
            Err(_) => {}
        }
    }
    Err(vistas)
}

/// Daqui a `segundos`: perto o bastante para o teste não demorar, longe o bastante para
/// o laço (tick de 1 s) não achar que é um backup atrasado.
fn daqui_a(segundos: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now() + chrono::Duration::seconds(segundos)
}

/// O caminho inteiro do daemon: horário chega → backup roda → destino tem os arquivos →
/// o horário do próximo é gravado no `config.json`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_dispara_o_backup_na_hora_marcada_e_reagenda() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_dispara_na_hora") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut j = job("DaemonHora", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.next_backup_time = Some(daqui_a(3));
    let config = gravar(vec![j.clone()], &dest);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config, tx));

    let vistas = esperar_mensagem(&mut rx, "Iniciando backup para o job: DaemonHora", Duration::from_secs(30))
        .await
        .unwrap_or_else(|v| panic!("o daemon não disparou o backup; mensagens: {:?}", v));
    assert!(!vistas.is_empty());

    // O backup roda numa task própria: espera os arquivos aparecerem no destino.
    let fim = std::time::Instant::now() + Duration::from_secs(60);
    let mut copiado = Default::default();
    while std::time::Instant::now() < fim {
        copiado = tree_hashes(&dest);
        if !copiado.is_empty() {
            tokio::time::sleep(Duration::from_secs(2)).await;
            copiado = tree_hashes(&dest);
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    encerrar(daemon).await;

    assert!(!copiado.is_empty(), "o destino continuou vazio: o backup não aconteceu");
    let origem = tree_hashes(&src);
    for (nome, hash) in &origem {
        assert!(
            copiado.values().any(|h| h == hash),
            "o arquivo '{}' da origem não chegou ao destino",
            nome
        );
    }

    let disco = AppConfig::load().unwrap();
    assert!(disco.jobs[0].last_backup_time.is_some(), "o daemon tem de registrar que rodou");
    assert!(
        disco.jobs[0].next_backup_time.unwrap() > chrono::Utc::now(),
        "sem reagendar para a frente o job rodaria de novo no próximo tick"
    );
}

/// O caso de uso do VSS de ponta a ponta: o daemon dispara sozinho, na hora marcada, um job
/// com VSS cuja origem tem um arquivo travado por outro processo (como um banco aberto).
/// Precisa de administrador, como o daemon instalado.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_agendado_com_vss_copia_arquivo_em_uso() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_agendado_vss") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let travado = src.join("em-uso.db");
    std::fs::write(&travado, b"banco aberto por outro programa").unwrap();
    let _trava = super::special::lock_exclusively(&travado);
    let dest = w.path().join("destino");
    let mut j = job("DaemonVss", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.vss_option = crate::models::JobVssOption::Enabled;
    j.next_backup_time = Some(daqui_a(3));
    let config = gravar(vec![j.clone()], &dest);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config, tx));
    let vistas = esperar_mensagem(&mut rx, "VSS criado com sucesso", Duration::from_secs(90)).await;
    // O backup segue depois do VSS; espera o registro final antes de derrubar o daemon.
    let fim = std::time::Instant::now() + Duration::from_secs(120);
    while logs_for(&j.job_id, 1).is_empty() && std::time::Instant::now() < fim {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    encerrar(daemon).await;

    vistas.unwrap_or_else(|v| panic!("o daemon não criou a cópia-sombra (rodar como administrador); mensagens: {:?}", v));
    let log = logs_for(&j.job_id, 1).pop().expect("o daemon não registrou o backup");
    assert_eq!(log.status, "SUCCESS", "{:?}", log.error_message);
    let out = restore(&snapshots(&dest, &j)[0], &w.path().join("r"), None, false).unwrap();
    assert_eq!(std::fs::read(out.join("em-uso.db")).unwrap(), b"banco aberto por outro programa");
}

/// O daemon observa a pasta do `config.json`: um job criado na TUI depois que ele já está
/// no ar tem de ser pego sem reiniciar nada.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_recarrega_o_config_quando_a_tui_salva() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_recarrega_config") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");

    // Começa sem job nenhum.
    let config = gravar(vec![], &dest);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config.clone(), tx));
    tokio::time::sleep(Duration::from_secs(2)).await;

    // A TUI grava um job novo, já com horário logo à frente.
    let mut j = job("DaemonNovo", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.next_backup_time = Some(daqui_a(3));
    let mut novo = config.clone();
    novo.jobs = vec![j];
    novo.save_merged().unwrap();

    let r = esperar_mensagem(&mut rx, "Iniciando backup para o job: DaemonNovo", Duration::from_secs(40)).await;
    encerrar(daemon).await;
    r.unwrap_or_else(|v| panic!("o daemon não pegou o job criado depois que ele subiu; mensagens: {:?}", v));
}

/// The config was changed right after the daemon loaded it, and the file has an old date (a
/// restored copy). Both used to be missed until the next change.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn the_daemon_notices_a_change_whatever_the_date_of_the_file() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_file_date") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let loaded = gravar(vec![], &dest);

    let mut due = job("DaemonData", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(due.job_id.clone());
    due.next_backup_time = Some(daqui_a(3));
    let mut unscheduled = job("DaemonSemHora", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    unscheduled.next_backup_time = None;
    let mut changed = loaded.clone();
    changed.jobs = vec![due, unscheduled];
    changed.save_merged().unwrap();
    let file = std::fs::File::options().write(true).open(AppConfig::get_config_path()).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(86400)).unwrap();
    drop(file);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(loaded, tx));
    let r = esperar_mensagem(&mut rx, "Iniciando backup para o job: DaemonData", Duration::from_secs(15)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    encerrar(daemon).await;
    r.unwrap_or_else(|v| panic!("the change was missed; messages: {:?}", v));
    let disk = AppConfig::load().unwrap();
    assert!(disk.jobs[1].next_backup_time.is_some(), "a new job must get its time written");
}

/// "Executar backups atrasados" desligado: o horário que passou com o daemon fora do ar
/// é reagendado sem rodar. É o caso do PC desligado na hora marcada.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_pula_o_backup_atrasado_quando_a_opcao_esta_desligada() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_pula_atrasado") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut j = job("DaemonAtrasado", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.next_backup_time = Some(chrono::Utc::now() - chrono::Duration::hours(6));
    let config = gravar(vec![j], &dest);
    assert!(!config.global_settings.run_delayed_backups);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config, tx));

    let r = esperar_mensagem(&mut rx, "estava atrasado e foi reagendado sem rodar", Duration::from_secs(20)).await;
    let vistas = r.unwrap_or_else(|v| panic!("o daemon não avisou do backup pulado; mensagens: {:?}", v));

    // O aviso sai antes da gravação (que roda no fim da volta do laço, em spawn_blocking):
    // espera o horário novo chegar ao disco antes de derrubar o daemon.
    let fim = std::time::Instant::now() + Duration::from_secs(15);
    let mut reagendado = None;
    while std::time::Instant::now() < fim {
        reagendado = AppConfig::load().unwrap().jobs[0].next_backup_time;
        if reagendado.is_some_and(|t| t > chrono::Utc::now()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    encerrar(daemon).await;

    assert!(
        !vistas.iter().any(|m| m.contains("Iniciando backup")),
        "o backup atrasado não podia ter rodado: {:?}",
        vistas
    );
    assert!(tree_hashes(&dest).is_empty(), "nada podia ter sido escrito no destino");
    assert!(
        reagendado.is_some_and(|t| t > chrono::Utc::now()),
        "o job tem de sair do atraso no disco, senão o aviso se repete a cada segundo: {:?}",
        reagendado
    );
}

/// Job desligado não roda, por mais que o horário tenha chegado.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_nao_roda_job_pausado() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_job_pausado") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut j = job("DaemonPausado", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.is_enabled = false;
    j.next_backup_time = Some(daqui_a(2));
    let config = gravar(vec![j], &dest);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config, tx));

    let r = esperar_mensagem(&mut rx, "Iniciando backup", Duration::from_secs(12)).await;
    encerrar(daemon).await;

    assert!(r.is_err(), "um job pausado não pode rodar: {:?}", r);
    assert!(tree_hashes(&dest).is_empty(), "nada podia ter sido escrito no destino");
}

/// O cron do job é lido pelo daemon: uma expressão inválida não pode deixar o job parado
/// em silêncio — era o que acontecia antes do aviso.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_avisa_quando_o_cron_do_job_nao_pode_ser_lido() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_cron_invalido") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut j = job("DaemonCron", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.schedule_mode = crate::models::ScheduleMode::Cron;
    j.cron_expression = "isto não é um cron".to_string();
    j.next_backup_time = Some(daqui_a(2));
    let config = gravar(vec![j], &dest);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config, tx));

    let r = esperar_mensagem(&mut rx, "Erro ao interpretar cron", Duration::from_secs(20)).await;
    encerrar(daemon).await;
    r.unwrap_or_else(|v| panic!("o daemon ficou calado sobre o cron inválido; mensagens: {:?}", v));
}


/// Junta as mensagens do daemon até os dois backups terem começado e terminado a cópia,
/// ou até o prazo. A ordem delas é o que o semáforo decide.
async fn mensagens_ate_os_dois_backups(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
    prazo: Duration,
) -> Vec<String> {
    let fim = std::time::Instant::now() + prazo;
    let mut msgs: Vec<String> = Vec::new();
    while std::time::Instant::now() < fim {
        if msgs.iter().filter(|m| m.contains(INICIO)).count() >= 2
            && msgs.iter().filter(|m| m.contains(FIM_DA_COPIA)).count() >= 2
        {
            break;
        }
        match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
            Ok(Some(m)) => msgs.push(m),
            Ok(None) => break,
            Err(_) => {}
        }
    }
    msgs
}

/// O engine manda esta mensagem **depois** de pegar a vaga no semáforo — é por isso que
/// a ordem delas mede o limite de simultâneos.
const INICIO: &str = "Iniciando backup para o job:";
/// Última etapa de um backup: quem chegou aqui já copiou tudo.
const FIM_DA_COPIA: &str = "Aplicando retenção";

fn posicao(msgs: &[String], trecho: &str, ocorrencia: usize) -> Option<usize> {
    msgs.iter()
        .enumerate()
        .filter(|(_, m)| m.contains(trecho))
        .map(|(i, _)| i)
        .nth(ocorrencia)
}

/// Sobe o daemon com dois jobs vencendo no mesmo segundo e devolve as mensagens.
async fn dois_jobs_ao_mesmo_tempo(limite: usize, w: &std::path::Path) -> Vec<String> {
    let src = make_source(w);
    let dest = w.join("destino");
    let mut jobs = Vec::new();
    let mut guardas = Vec::new();
    for n in 0..2 {
        let mut j = job(
            &format!("Simultaneo{}-{}", limite, n),
            &src,
            &dest.join(n.to_string()),
            BackupMode::Full,
            BackupFormat::Folder,
        );
        j.next_backup_time = Some(daqui_a(3));
        guardas.push(CatalogGuard(j.job_id.clone()));
        jobs.push(j);
    }

    let mut gs = global_settings(&dest);
    gs.ipc_port = porta_livre();
    gs.max_concurrent_backups = limite;
    let config = AppConfig {
        global_settings: gs,
        cloud_profiles: vec![],
        jobs,
        secrets_needs_unlock: false,
    };
    config.save_merged().unwrap();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let daemon = tokio::spawn(crate::engine::start(config, tx));
    let msgs = mensagens_ate_os_dois_backups(&mut rx, Duration::from_secs(90)).await;
    encerrar(daemon).await;
    msgs
}

/// Dois jobs vencendo no mesmo segundo, com o limite de simultâneos em 1 e depois em 2.
/// O contraste é a prova: sem ele, um semáforo quebrado passaria despercebido.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn daemon_respeita_o_limite_de_backups_simultaneos() {
    let Some(dir) = isolated_data_dir_or_skip("daemon_limite_simultaneos") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();

    // Limite 1: o segundo backup só pode começar depois que o primeiro terminou de copiar.
    let w1 = workdir();
    let msgs = dois_jobs_ao_mesmo_tempo(1, w1.path()).await;
    let segundo_inicio = posicao(&msgs, INICIO, 1)
        .unwrap_or_else(|| panic!("os dois backups tinham de rodar; mensagens: {:#?}", msgs));
    let primeiro_fim = posicao(&msgs, FIM_DA_COPIA, 0)
        .unwrap_or_else(|| panic!("o primeiro backup não chegou ao fim; mensagens: {:#?}", msgs));
    assert!(
        segundo_inicio > primeiro_fim,
        "com o limite em 1 o segundo backup começou antes de o primeiro acabar; mensagens: {:#?}",
        msgs
    );

    // Limite 2: os dois pegam vaga na mesma passada do laço e começam juntos.
    let w2 = workdir();
    let msgs = dois_jobs_ao_mesmo_tempo(2, w2.path()).await;
    let segundo_inicio = posicao(&msgs, INICIO, 1)
        .unwrap_or_else(|| panic!("os dois backups tinham de rodar; mensagens: {:#?}", msgs));
    let primeiro_fim = posicao(&msgs, FIM_DA_COPIA, 0)
        .unwrap_or_else(|| panic!("o primeiro backup não chegou ao fim; mensagens: {:#?}", msgs));
    assert!(
        segundo_inicio < primeiro_fim,
        "com o limite em 2 os dois tinham de começar juntos; mensagens: {:#?}",
        msgs
    );
}
