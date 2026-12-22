use std::time::Duration;
use chrono::Utc;
use crate::models::AppConfig;
use notify::{Watcher, RecursiveMode, EventKind};

/// Reagenda `job` e avisa quando o cron não pôde ser interpretado. Sem o aviso o job
/// fica com `next_backup_time: None` e simplesmente para de rodar, calado.
///
/// O cálculo em si é o de `JobConfig::update_next_time`: este módulo tinha uma segunda
/// cópia dos mesmos quatro ramos de fuso horário, que podiam divergir sem ninguém ver.
fn reagendar(
    job: &mut crate::models::JobConfig,
    global: &crate::models::GlobalSettings,
    now: chrono::DateTime<Utc>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) {
    job.update_next_time(now, global.interval_seconds, &global.timezone);
    if job.next_backup_time.is_none() {
        let _ = tx.send(format!(
            "Erro ao interpretar cron '{}' do job '{}': o job não será reagendado.",
            job.cron_expression, job.name
        ));
    }
}

/// Um atraso de mais de um minuto não vem do tick de 1 s do laço: é horário que passou
/// com o daemon fora do ar. Só esse caso obedece a "Executar backups atrasados".
fn pular_por_atraso(
    now: chrono::DateTime<Utc>,
    next: chrono::DateTime<Utc>,
    run_delayed_backups: bool,
) -> bool {
    !run_delayed_backups && (now - next).num_seconds() > 60
}

/// A verificação periódica de integridade só existe para o modo deduplicado, e `0` horas
/// desliga.
fn deve_verificar(
    job: &crate::models::JobConfig,
    now: chrono::DateTime<Utc>,
    intervalo_horas: u32,
) -> bool {
    if !job.is_enabled
        || job.backup_mode != crate::models::BackupMode::DeduplicatedBlock
        || intervalo_horas == 0
    {
        return false;
    }
    match job.last_verify_time {
        Some(last) => (now - last).num_hours() >= intervalo_horas as i64,
        None => true, // nunca verificou
    }
}

pub async fn start(mut config: AppConfig, tx: tokio::sync::mpsc::UnboundedSender<String>) {
    let mut run_dir = crate::system::get_data_dir();
    run_dir.push("run");
    if let Ok(entries) = std::fs::read_dir(&run_dir) {
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|s| s.to_str()) == Some("status") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    let ipc_port = config.global_settings.ipc_port;
    tokio::spawn(async move {
        crate::models::status::start_ipc_server(ipc_port).await;
    });

    let running_jobs = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::<String>::new()));
    let max_concurrent = config.global_settings.max_concurrent_backups.max(1);
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(max_concurrent));

    struct JobRunningGuard {
        job_id: String,
        running_jobs: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    }
    impl Drop for JobRunningGuard {
        fn drop(&mut self) {
            if let Ok(mut set) = self.running_jobs.lock() {
                set.remove(&self.job_id);
            }
            crate::models::JobStatus::clear(&self.job_id);
        }
    }

    let mut last_modified = std::time::SystemTime::now();
    // Avisa uma vez só, não a cada segundo, enquanto os segredos estiverem fora de alcance.
    let mut avisou_segredos = false;
    let segredos_cache = crate::secrets::DekCache::new();

    let (tx_notify, mut rx_notify) = tokio::sync::mpsc::unbounded_channel();
    let mut watcher_opt = match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                let _ = tx_notify.send(());
            }
        }
    }) {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("Falha ao inicializar watcher: {}. Fallback para polling.", e);
            None
        }
    };

    let config_path = crate::models::AppConfig::get_config_path();
    if let Some(watcher) = &mut watcher_opt {
        if let Some(parent) = std::path::Path::new(&config_path).parent() {
            let _ = watcher.watch(parent, RecursiveMode::NonRecursive);
        }
    }
    loop {
        // 1. Dormir por 1 segundo (mantido para o tick de agendamento)
        tokio::time::sleep(Duration::from_secs(1)).await;
        
        // 1.5 Recarregar configurações do arquivo apenas se houve evento do notify ou fallback
        let mut config_changed = watcher_opt.is_none();
        while rx_notify.try_recv().is_ok() {
            config_changed = true;
        }

        if config_changed {
            if let Ok(meta) = std::fs::metadata(&config_path) {
                if let Ok(modified) = meta.modified() {
                    if modified > last_modified {
                        if let Ok(mut new_config) = AppConfig::load() {
                            // H2: Garantir que jobs novos (sem next_backup_time) sejam agendados
                            let tz = &new_config.global_settings.timezone;
                            let global_interval = new_config.global_settings.interval_seconds;
                            for job in &mut new_config.jobs {
                                if job.is_enabled && job.next_backup_time.is_none() {
                                    job.update_next_time(Utc::now(), global_interval, tz);
                                }
                            }
                            config = new_config;
                            last_modified = modified;
                        }
                    }
                }
            }
        }

        let now = Utc::now();
        let mut needs_save = false;

        // Segredos fora de alcance (daemon numa identidade que ainda não tem embrulho
        // próprio): não dá para rodar. A chave de criptografia e as credenciais de nuvem
        // viriam vazias, e o backup sairia SEM criptografia — pior que não sair.
        if !crate::secrets::segredos_acessiveis(&crate::system::get_data_dir(), &segredos_cache) {
            if !avisou_segredos {
                let _ = tx.send(
                    "Os segredos protegidos (chaves de backup e credenciais de nuvem) não puderam ser abertos;                      nenhum backup será executado até isso ser resolvido. Abra o Bahckup Manager com a conta de                      quem instalou para liberar o acesso do serviço."
                        .to_string(),
                );
                avisou_segredos = true;
            }
            continue;
        }
        if avisou_segredos {
            // The config in memory was loaded while the secrets were locked: its encryption key
            // is blank, and running with it would write unencrypted backups.
            match AppConfig::load() {
                Ok(c) => config = c,
                Err(_) => continue,
            }
            let _ = tx.send("Segredos protegidos acessíveis de novo; backups retomados.".to_string());
            avisou_segredos = false;
        }
        
        // 2. Iterar sobre a lista de jobs
        for job in &mut config.jobs {
            if job.is_enabled {
                if let Some(next) = job.next_backup_time {
                    if next <= now {
                        // H: "Executar backups atrasados" nunca era consultado — o
                        // backup perdido (PC desligado na hora marcada) rodava de
                        // qualquer jeito, com o ajuste desligado ou não. Um atraso de
                        // mais de um minuto não vem do tick de 1s deste laço: é horário
                        // que passou com o daemon fora do ar.
                        if pular_por_atraso(now, next, config.global_settings.run_delayed_backups) {
                            let _ = tx.send(format!(
                                "Job '{}' estava atrasado e foi reagendado sem rodar (backups atrasados desativados).",
                                job.name
                            ));
                            reagendar(job, &config.global_settings, now, &tx);
                            needs_save = true;
                            continue;
                        }

                        let is_running = {
                            if let Ok(mut set) = running_jobs.lock() {
                                if set.contains(&job.job_id) {
                                    true
                                } else {
                                    set.insert(job.job_id.clone());
                                    false
                                }
                            } else { false }
                        };

                        // Evitar disparo duplo: jogar o próximo agendamento pra frente e salvar
                        job.last_backup_time = Some(now);
                        
                        reagendar(job, &config.global_settings, now, &tx);
                        needs_save = true;

                        if is_running {
                            continue;
                        }
                        
                        let job_clone = job.clone();
                        let tx_clone = tx.clone();
                        let global_settings = config.global_settings.clone();
                        let running_jobs_clone = running_jobs.clone();
                        let job_id_str = job.job_id.clone();
                        let sem_clone = semaphore.clone();
                        tokio::spawn(async move {
                            let _permit = sem_clone.acquire().await.ok();
                            let _guard = JobRunningGuard {
                                job_id: job_id_str,
                                running_jobs: running_jobs_clone,
                            };
                            let _ = tx_clone.send(format!("Iniciando backup para o job: {}", job_clone.name));
                            match crate::backup::execute_backup(&job_clone, &global_settings, &tx_clone).await {
                                Ok(outcome) if job_clone.enable_notifications => {
                                    // H: liga a notificação de sucesso, que só existia
                                    // comentada — "Notificar em Sucesso" nunca disparava
                                    // para um backup normal, só para a verificação
                                    // periódica de integridade.
                                    match outcome.status {
                                        "SUCCESS" => {
                                            if let Err(e) = crate::notifications::notify_success(
                                                &global_settings.notifications,
                                                &job_clone.name,
                                                outcome.size_bytes,
                                                outcome.duration_ms,
                                            ).await {
                                                // H: uma notificação perdida não aparecia
                                                // em lugar nenhum. Agora pelo menos entra
                                                // no log do daemon.
                                                let _ = tx_clone.send(format!("Aviso: notificação de sucesso do job '{}' não foi entregue: {}", job_clone.name, e));
                                            }
                                        }
                                        "PARTIAL" => {
                                            if let Err(e) = crate::notifications::notify_error(
                                                &global_settings.notifications,
                                                &job_clone.name,
                                                &format!("{} arquivo(s) não foram incluídos neste backup", outcome.partial_failures),
                                            ).await {
                                                let _ = tx_clone.send(format!("Aviso: notificação de falha parcial do job '{}' não foi entregue: {}", job_clone.name, e));
                                            }
                                        }
                                        _ => {} // "SKIPPED": nada mudou, não notifica
                                    }
                                }
                                Ok(_) => {} // notificações desativadas para este job
                                Err(e) => {
                                    let err_msg = format!("Erro ao executar backup: {}", e);
                                    let _ = tx_clone.send(err_msg.clone());
                                    // H4: Log de erro no DB com tratamento explícito via spawn_blocking
                                    let job_id = job_clone.job_id.clone();
                                    let err_str = e.to_string();
                                    let err_str_db = err_str.clone();
                                    let tx_clone_db = tx_clone.clone();
                                    let _ = tokio::task::spawn_blocking(move || {
                                        if let Err(db_err) = crate::database::log_execution(&job_id, "ERROR", Some(&err_str_db)) {
                                            let _ = tx_clone_db.send(format!("Falha ao registrar erro no DB: {}", db_err));
                                        }
                                    }).await;

                                    // Notificação de erro via sistema extensível
                                    if job_clone.enable_notifications {
                                        if let Err(ne) = crate::notifications::notify_error(
                                            &global_settings.notifications,
                                            &job_clone.name,
                                            &err_str,
                                        ).await {
                                            let _ = tx_clone.send(format!("Aviso: notificação de erro do job '{}' não foi entregue: {}", job_clone.name, ne));
                                        }
                                    }
                                }
                            }
                        });
                    }
                }
            }

            // Verificação periódica de integridade
            if deve_verificar(job, now, config.global_settings.verify_interval_hours) {
                {
                    job.last_verify_time = Some(now);
                    needs_save = true;

                    let job_clone = job.clone();
                    let tx_clone = tx.clone();
                    let global_settings = config.global_settings.clone();
                    tokio::spawn(async move {
                        let job_clone2 = job_clone.clone();
                        let tx_clone2 = tx_clone.clone();
                        let global_settings2 = global_settings.clone();
                        match tokio::task::spawn_blocking(move || {
                            crate::backup::verify::verify_job_integrity(&job_clone2, &global_settings2, &tx_clone2)
                        }).await.unwrap_or_else(|e| Err(e.to_string())) {
                            Ok(report) => {
                                if job_clone.enable_notifications {
                                    if let Err(e) = crate::notifications::notify_verify(
                                        &global_settings.notifications,
                                        &report,
                                    ).await {
                                        let _ = tx_clone.send(format!("Aviso: notificação de verificação do job '{}' não foi entregue: {}", job_clone.name, e));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = tx_clone.send(format!("Erro na verificação de integridade: {}", e));
                            }
                        }
                    });
                }
            }
        }
        
        if needs_save {
            // H4: Log falha ao salvar config em vez de silenciar
            // H: grava só os horários de agendamento, relendo o arquivo sob a trava. Com
            // `save()` (config inteiro vindo da memória) o daemon desfazia uma alteração
            // que o usuário tivesse acabado de salvar na TUI e ainda não recarregada.
            let jobs_clone = config.jobs.clone();
            let save_result = tokio::task::spawn_blocking(move || {
                crate::models::AppConfig::save_schedule_times(&jobs_clone).map_err(|e| e.to_string())
            }).await.unwrap_or_else(|e| Err(e.to_string()));
            if let Err(e) = save_result {
                let _ = tx.send(format!("Erro ao salvar config após backup: {}", e));
            }
            if let Ok(meta) = std::fs::metadata(crate::models::AppConfig::get_config_path()) {
                if let Ok(modified) = meta.modified() {
                    last_modified = modified;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BackupMode, GlobalSettings, JobConfig, ScheduleMode};

    fn job() -> JobConfig {
        serde_json::from_str(
            r#"{"job_id":"j1","name":"Job","source_path":"","destination_path":"",
                "backup_format":"Folder","retention_limit":3,"interval_seconds":3600,
                "is_enabled":true,"use_global_interval":false,"use_global_destination":false,
                "use_global_limit":true,"last_backup_time":null,"next_backup_time":null}"#,
        )
        .unwrap()
    }

    fn global() -> GlobalSettings {
        serde_json::from_str(
            r#"{"destination":"D:\b","interval_seconds":600,"retention_limit":3,
                "run_delayed_backups":true}"#,
        )
        .unwrap()
    }

    fn canal() -> (
        tokio::sync::mpsc::UnboundedSender<String>,
        tokio::sync::mpsc::UnboundedReceiver<String>,
    ) {
        tokio::sync::mpsc::unbounded_channel()
    }

    // ---- reagendar ----------------------------------------------------------------

    #[test]
    fn reagendar_por_intervalo_usa_os_segundos_do_job() {
        let (tx, mut rx) = canal();
        let mut j = job();
        j.interval_seconds = 120;
        let agora = Utc::now();

        reagendar(&mut j, &global(), agora, &tx);

        assert_eq!((j.next_backup_time.unwrap() - agora).num_seconds(), 120);
        assert!(rx.try_recv().is_err(), "não deve avisar nada no caminho feliz");
    }

    #[test]
    fn reagendar_por_intervalo_usa_o_global_quando_o_job_pede() {
        let (tx, _rx) = canal();
        let mut j = job();
        j.use_global_interval = true;
        j.interval_seconds = 120;
        let agora = Utc::now();

        reagendar(&mut j, &global(), agora, &tx);

        assert_eq!((j.next_backup_time.unwrap() - agora).num_seconds(), 600);
    }

    #[test]
    fn reagendar_por_cron_cai_na_proxima_hora_cheia_em_utc() {
        let (tx, _rx) = canal();
        let mut j = job();
        j.schedule_mode = ScheduleMode::Cron;
        j.cron_expression = "0 0 * * * *".to_string();
        let mut g = global();
        g.timezone = "UTC".to_string();
        // 10:30:00Z — a próxima hora cheia é 11:00:00Z, 30 min adiante.
        let agora = chrono::DateTime::parse_from_rfc3339("2026-03-10T10:30:00Z")
            .unwrap()
            .with_timezone(&Utc);

        reagendar(&mut j, &g, agora, &tx);

        let proximo = j.next_backup_time.unwrap();
        assert_eq!(proximo.to_rfc3339(), "2026-03-10T11:00:00+00:00");
    }

    #[test]
    fn reagendar_por_cron_respeita_o_fuso_nomeado() {
        let (tx, _rx) = canal();
        let mut j = job();
        j.schedule_mode = ScheduleMode::Cron;
        // Todo dia às 03:00 no fuso configurado.
        j.cron_expression = "0 0 3 * * *".to_string();

        let mut sp = global();
        sp.timezone = "America/Sao_Paulo".to_string(); // UTC-3 o ano todo
        let mut utc = global();
        utc.timezone = "UTC".to_string();

        let mut j_utc = j.clone();
        reagendar(&mut j, &sp, Utc::now(), &tx);
        reagendar(&mut j_utc, &utc, Utc::now(), &tx);

        let em_sp = j.next_backup_time.unwrap();
        let em_utc = j_utc.next_backup_time.unwrap();
        assert_eq!(em_sp.format("%H:%M").to_string(), "06:00", "03:00 em SP é 06:00Z");
        assert_eq!(em_utc.format("%H:%M").to_string(), "03:00");
        assert_ne!(em_sp, em_utc, "o fuso tem de mudar o horário calculado");
    }

    #[test]
    fn reagendar_com_fuso_desconhecido_nao_deixa_o_job_sem_horario() {
        let (tx, _rx) = canal();
        let mut j = job();
        j.schedule_mode = ScheduleMode::Cron;
        j.cron_expression = "0 0 * * * *".to_string();
        let mut g = global();
        g.timezone = "Marte/Olympus".to_string();

        reagendar(&mut j, &g, Utc::now(), &tx);

        assert!(j.next_backup_time.is_some(), "fuso inválido deve cair no local, não sumir");
    }

    #[test]
    fn reagendar_com_cron_invalido_avisa_em_vez_de_parar_calado() {
        let (tx, mut rx) = canal();
        let mut j = job();
        j.schedule_mode = ScheduleMode::Cron;
        j.cron_expression = "isso nao e um cron".to_string();

        reagendar(&mut j, &global(), Utc::now(), &tx);

        assert!(j.next_backup_time.is_none());
        let aviso = rx.try_recv().expect("tinha de avisar que o cron é inválido");
        assert!(aviso.contains("cron") && aviso.contains("Job"), "aviso pouco útil: {}", aviso);
    }

    // ---- pular_por_atraso ---------------------------------------------------------

    #[test]
    fn atraso_de_um_tick_nao_conta_como_atrasado() {
        let agora = Utc::now();
        // 1 s de atraso é o próprio tick do laço, não backup perdido.
        let previsto = agora - chrono::Duration::seconds(1);
        assert!(!pular_por_atraso(agora, previsto, false));
        assert!(!pular_por_atraso(agora, previsto, true));
    }

    #[test]
    fn atraso_longo_so_e_pulado_com_a_opcao_desligada() {
        let agora = Utc::now();
        let previsto = agora - chrono::Duration::minutes(30);
        assert!(pular_por_atraso(agora, previsto, false), "opção desligada: deve pular");
        assert!(!pular_por_atraso(agora, previsto, true), "opção ligada: deve rodar");
    }

    #[test]
    fn a_fronteira_do_atraso_e_estritamente_acima_de_60_s() {
        let agora = Utc::now();
        assert!(!pular_por_atraso(agora, agora - chrono::Duration::seconds(60), false));
        assert!(pular_por_atraso(agora, agora - chrono::Duration::seconds(61), false));
    }

    // ---- deve_verificar -----------------------------------------------------------

    #[test]
    fn verificacao_so_vale_para_o_modo_deduplicado() {
        let agora = Utc::now();
        let mut j = job();
        j.backup_mode = BackupMode::Full;
        assert!(!deve_verificar(&j, agora, 12));
        j.backup_mode = BackupMode::DeduplicatedBlock;
        assert!(deve_verificar(&j, agora, 12), "nunca verificado: deve verificar");
    }

    #[test]
    fn intervalo_zero_desliga_a_verificacao() {
        let mut j = job();
        j.backup_mode = BackupMode::DeduplicatedBlock;
        assert!(!deve_verificar(&j, Utc::now(), 0));
    }

    #[test]
    fn job_desligado_nao_verifica() {
        let mut j = job();
        j.backup_mode = BackupMode::DeduplicatedBlock;
        j.is_enabled = false;
        assert!(!deve_verificar(&j, Utc::now(), 12));
    }

    #[test]
    fn verifica_de_novo_so_depois_do_intervalo() {
        let agora = Utc::now();
        let mut j = job();
        j.backup_mode = BackupMode::DeduplicatedBlock;

        j.last_verify_time = Some(agora - chrono::Duration::hours(11));
        assert!(!deve_verificar(&j, agora, 12), "11 h de 12 h: ainda não");

        j.last_verify_time = Some(agora - chrono::Duration::hours(12));
        assert!(deve_verificar(&j, agora, 12), "12 h cheias: verifica");
    }
}
