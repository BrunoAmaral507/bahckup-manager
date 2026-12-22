//! Menus da TUI exercitados pelo mesmo código que as teclas chamam:
//! `apply_settings_input` (Enter), `apply_settings_toggle` (←/→) e `save_job_form` (F2).
//!
//! Todos `#[ignore]`: gravam `config.json`/`secrets.dat` na pasta de dados, então só rodam
//! com `BAHMAN_E2E_ISOLATED=1` num binário copiado para uma pasta isolada. O `config.json`
//! original dessa pasta é restaurado ao fim de cada teste.

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::models::{AppConfig, BackupFormat, BackupMode, JobVssOption, NotificationProvider, RetentionMode, UploadMode};
use crate::tui::app::state::{JobFormData, SettingsField};
use crate::tui::app::App;

/// Salva os arquivos de configuração da pasta isolada e os devolve ao sair.
pub(super) struct ConfigSnapshot {
    dir: PathBuf,
    files: Vec<(String, Option<Vec<u8>>)>,
}

impl ConfigSnapshot {
    pub(super) fn take(dir: &std::path::Path) -> Self {
        // secrets.key entra junto: sem ela o secrets.dat restaurado não abre. Só um arquivo
        // que realmente não existia é apagado ao fim; se a leitura falhar por outro motivo,
        // o teste para em vez de arriscar apagar credenciais.
        let files = ["config.json", "secrets.dat", "secrets.key"]
            .iter()
            .map(|f| {
                let data = match fs::read(dir.join(f)) {
                    Ok(d) => Some(d),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => panic!("não foi possível guardar {} antes do teste: {}", f, e),
                };
                (f.to_string(), data)
            })
            .collect();
        ConfigSnapshot { dir: dir.to_path_buf(), files }
    }
}

impl Drop for ConfigSnapshot {
    fn drop(&mut self) {
        for (name, data) in &self.files {
            let path = self.dir.join(name);
            match data {
                Some(d) => { let _ = fs::write(&path, d); }
                None => { let _ = fs::remove_file(&path); }
            }
        }
    }
}

fn base_config(dest: &std::path::Path) -> AppConfig {
    let existing = AppConfig::load().ok();
    AppConfig {
        global_settings: global_settings(dest),
        cloud_profiles: existing.map(|c| c.cloud_profiles.clone()).unwrap_or_default(),
        jobs: vec![],
        secrets_needs_unlock: false,
    }
}

fn new_app(dest: &std::path::Path) -> App {
    let config = base_config(dest);
    config.save_merged().unwrap();
    App::new(config)
}

fn select(app: &mut App, field: SettingsField) -> bool {
    match app.visible_settings_fields().iter().position(|f| *f == field) {
        Some(i) => { app.settings.field = i; true }
        None => false,
    }
}

fn enter_text(app: &mut App, field: SettingsField, text: &str) {
    assert!(select(app, field.clone()), "{:?} não aparece no menu", field);
    app.settings.input = text.to_string();
    app.apply_settings_input();
}

fn reload() -> AppConfig {
    AppConfig::load().expect("config.json deveria existir após salvar")
}

macro_rules! isolated {
    ($name:expr) => {{
        let Some(dir) = isolated_data_dir_or_skip($name) else { return; };
        let lock = config_lock();
        let snap = ConfigSnapshot::take(&dir);
        (dir, lock, snap)
    }};
}

#[test]
#[ignore]
fn menu_global_text_fields_persist() {
    let (_dir, _l, _s) = isolated!("menu_global_text_fields_persist");
    let w = workdir();
    let mut app = new_app(&w.path().join("destino"));

    let new_dest = w.path().join("novo-destino").to_string_lossy().to_string();
    enter_text(&mut app, SettingsField::Destination, &new_dest);
    enter_text(&mut app, SettingsField::Interval, "2h");
    enter_text(&mut app, SettingsField::Retention, "7");
    enter_text(&mut app, SettingsField::MaxConcurrentBackups, "4");
    enter_text(&mut app, SettingsField::Timezone, "America/Sao_Paulo");
    enter_text(&mut app, SettingsField::CloudFolderName, "/MinhaPasta/");
    enter_text(&mut app, SettingsField::EncryptionKey, "nova-chave-global");
    enter_text(&mut app, SettingsField::VerifyIntervalHours, "12");
    enter_text(&mut app, SettingsField::IpcPort, "51500");

    let disk = reload().global_settings;
    assert_eq!(disk.destination, new_dest);
    assert_eq!(disk.interval_seconds, 7200);
    assert_eq!(disk.retention_limit, 7);
    assert_eq!(disk.max_concurrent_backups, 4);
    assert_eq!(disk.timezone, "America/Sao_Paulo");
    assert_eq!(disk.cloud_folder_name, "MinhaPasta", "barras nas pontas deveriam ser removidas");
    assert_eq!(disk.encryption_key, "nova-chave-global");
    assert_eq!(disk.verify_interval_hours, 12);
    assert_eq!(disk.ipc_port, 51500);

    // A chave global não pode ficar em texto puro no config.json (vai para secrets.dat).
    let raw = fs::read_to_string(AppConfig::get_config_path()).unwrap();
    assert!(!raw.contains("nova-chave-global"), "chave global gravada em texto puro no config.json");
}

#[test]
#[ignore]
fn menu_global_enter_toggles_persist() {
    let (_dir, _l, _s) = isolated!("menu_global_enter_toggles_persist");
    let w = workdir();
    let mut app = new_app(&w.path().join("destino"));
    let before = app.config.global_settings.clone();

    for field in [
        SettingsField::DelayedBackups,
        SettingsField::Language,
        #[cfg(windows)]
        SettingsField::UseVss,
        SettingsField::LowPriority,
        SettingsField::EnableCompression,
        SettingsField::DebugLog,
        SettingsField::UploadMode,
        SettingsField::NotifProvider,
    ] {
        assert!(select(&mut app, field.clone()), "{:?} não aparece no menu", field);
        app.apply_settings_input();
    }

    let disk = reload().global_settings;
    assert_ne!(disk.run_delayed_backups, before.run_delayed_backups);
    assert_ne!(disk.language, before.language);
    #[cfg(windows)]
    assert_ne!(disk.use_vss, before.use_vss);
    assert_ne!(disk.low_priority_backups, before.low_priority_backups);
    assert_ne!(disk.enable_compression, before.enable_compression);
    assert_ne!(disk.debug_log, before.debug_log);
    assert_ne!(disk.upload_mode, before.upload_mode);
    assert_eq!(disk.notifications.provider, NotificationProvider::Webhook);

    // Com provedor = Webhook, os campos de notificação aparecem e salvam.
    assert!(select(&mut app, SettingsField::NotifOnSuccess));
    app.apply_settings_input();
    enter_text(&mut app, SettingsField::NotifWebhookUrl, "https://exemplo.invalid/hook");
    let disk = reload().global_settings;
    assert_ne!(disk.notifications.on_success, before.notifications.on_success);
    assert_eq!(disk.notifications.webhook_url, "https://exemplo.invalid/hook");

    // Perfil de nuvem global: Enter percorre os perfis cadastrados.
    if !app.config.cloud_profiles.is_empty() {
        assert!(select(&mut app, SettingsField::GlobalCloudProfile));
        app.apply_settings_input();
        assert_eq!(reload().global_settings.global_cloud_profile, Some(app.config.cloud_profiles[0].id.clone()));
    }
}

#[test]
#[ignore]
fn menu_global_invalid_input_keeps_value() {
    let (_dir, _l, _s) = isolated!("menu_global_invalid_input_keeps_value");
    let w = workdir();
    let mut app = new_app(&w.path().join("destino"));
    let before = app.config.global_settings.clone();

    enter_text(&mut app, SettingsField::Retention, "abc");
    enter_text(&mut app, SettingsField::IpcPort, "70000");
    enter_text(&mut app, SettingsField::Interval, "xyz");
    enter_text(&mut app, SettingsField::VerifyIntervalHours, "-1");
    enter_text(&mut app, SettingsField::MaxConcurrentBackups, "0");

    let disk = reload().global_settings;
    assert_eq!(disk.retention_limit, before.retention_limit);
    assert_eq!(disk.ipc_port, before.ipc_port);
    assert_eq!(disk.interval_seconds, before.interval_seconds);
    assert_eq!(disk.verify_interval_hours, before.verify_interval_hours);
    assert_eq!(disk.max_concurrent_backups, 1, "0 deveria virar o mínimo 1");
}

#[test]
#[ignore]
#[cfg(windows)] // usa o campo VSS, que só aparece no Windows
fn menu_global_arrow_toggles_persist() {
    // ←/→ alternam o valor com o toast "Atualizado temporariamente." — o esperado pelo
    // usuário é que a mudança chegue ao daemon (config.json).
    let (_dir, _l, _s) = isolated!("menu_global_arrow_toggles_persist");
    let w = workdir();
    let mut app = new_app(&w.path().join("destino"));
    let before = app.config.global_settings.clone();

    assert!(select(&mut app, SettingsField::UseVss));
    app.apply_settings_toggle(false);
    assert_ne!(app.config.global_settings.use_vss, before.use_vss, "o toggle deveria mudar o valor em memória");
    assert_ne!(reload().global_settings.use_vss, before.use_vss, "←/→ mudou o valor só na memória: config.json não foi salvo");
}

#[test]
#[ignore]
fn menu_global_exposes_retention_mode_and_gfs() {
    let (_dir, _l, _s) = isolated!("menu_global_exposes_retention_mode_and_gfs");
    let w = workdir();
    let mut app = new_app(&w.path().join("destino"));
    assert!(select(&mut app, SettingsField::RetentionMode), "modo de retenção global fora do menu");

    // As quotas GFS aparecem quando o modo GFS é escolhido (Enter alterna e grava).
    app.config.global_settings.retention_mode = crate::models::RetentionMode::Simple;
    app.apply_settings_input();
    assert_eq!(app.config.global_settings.retention_mode, crate::models::RetentionMode::GFS);
    let visible = app.visible_settings_fields();
    let missing: Vec<_> = [SettingsField::GFSDaily, SettingsField::GFSWeekly, SettingsField::GFSMonthly]
        .into_iter()
        .filter(|f| !visible.contains(f))
        .collect();
    assert!(missing.is_empty(), "quotas GFS fora do menu com modo GFS: {:?}", missing);

    for (field, value) in [(SettingsField::GFSDaily, "3"), (SettingsField::GFSWeekly, "2"), (SettingsField::GFSMonthly, "5")] {
        assert!(select(&mut app, field.clone()));
        app.settings.input = value.to_string();
        app.apply_settings_input();
    }
    let disk = AppConfig::load().unwrap().global_settings;
    assert_eq!(disk.retention_mode, crate::models::RetentionMode::GFS);
    assert_eq!((disk.gfs_config.keep_daily, disk.gfs_config.keep_weekly, disk.gfs_config.keep_monthly), (3, 2, 5));
}

fn full_form(src: &std::path::Path, dest: &std::path::Path) -> JobFormData {
    JobFormData {
        name: "MenuJob".to_string(),
        source_path: src.to_string_lossy().to_string(),
        destination_path: dest.to_string_lossy().to_string(),
        backup_format: BackupFormat::Folder,
        backup_mode: BackupMode::DeduplicatedBlock,
        retention_limit: "4".to_string(),
        schedule_mode: crate::models::ScheduleMode::Cron,
        interval_seconds: 1800,
        cron_expression: "0 30 2 * * *".to_string(),
        exclude_rules: "*.tmp, excluir".to_string(),
        use_global_dest: false,
        use_global_interval: false,
        use_global_limit: false,
        cloud_option: crate::models::JobCloudOption::None,
        vss_option: JobVssOption::Disabled,
        use_global_encryption: false,
        encryption_key: "chave-do-form".to_string(),
        use_global_compression: false,
        enable_compression: true,
        enable_notifications: false,
        retention_mode: RetentionMode::GFS,
        gfs_keep_daily: "3".to_string(),
        gfs_keep_weekly: "2".to_string(),
        gfs_keep_monthly: "1".to_string(),
        use_global_cloud_folder: false,
        cloud_folder_name: "PastaDoJob".to_string(),
        use_global_upload_mode: false,
        upload_mode: UploadMode::StagingLocal,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn menu_job_form_create_edit_and_backup() {
    let (_dir, _l, _s) = isolated!("menu_job_form_create_edit_and_backup");
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut app = new_app(&w.path().join("destino-global"));

    // Criar (F2 no formulário vazio preenchido).
    app.job.data = full_form(&src, &dest);
    app.save_job_form(None);
    let saved = reload().jobs.into_iter().find(|j| j.name == "MenuJob").expect("job não foi salvo");
    let _c = CatalogGuard(saved.job_id.clone());
    assert_eq!(saved.backup_mode, BackupMode::DeduplicatedBlock);
    assert_eq!(saved.retention_limit, 4);
    assert_eq!(saved.schedule_mode, crate::models::ScheduleMode::Cron);
    assert_eq!(saved.cron_expression, "0 30 2 * * *");
    assert_eq!(saved.exclude_rules, "*.tmp, excluir");
    assert_eq!(saved.encryption_key, "chave-do-form");
    assert!(saved.enable_compression && !saved.use_global_compression);
    assert_eq!(saved.retention_mode, RetentionMode::GFS);
    assert_eq!((saved.gfs_config.keep_daily, saved.gfs_config.keep_weekly, saved.gfs_config.keep_monthly), (3, 2, 1));
    assert_eq!(saved.cloud_folder_name, "PastaDoJob");
    assert!(saved.next_backup_time.is_some(), "o job salvo deveria ter próximo agendamento");
    let raw = fs::read_to_string(AppConfig::get_config_path()).unwrap();
    assert!(!raw.contains("chave-do-form"), "chave do job gravada em texto puro no config.json");

    // Ida e volta: abrir para editar e salvar sem mudar nada mantém o job igual.
    let idx = app.config.jobs.iter().position(|j| j.job_id == saved.job_id).unwrap();
    app.job.data = JobFormData::from_job(&app.config.jobs[idx]);
    app.save_job_form(Some(idx));
    let same = reload().jobs.into_iter().find(|j| j.job_id == saved.job_id).unwrap();
    assert_eq!(serde_json::to_value(&same.gfs_config).unwrap(), serde_json::to_value(&saved.gfs_config).unwrap());
    assert_eq!((same.name.as_str(), same.retention_limit, same.encryption_key.as_str()), ("MenuJob", 4, "chave-do-form"));

    // Editar com valor inválido: não salva e diz qual campo. Corrigido, salva.
    app.job.data.retention_limit = "abc".to_string();
    app.job.data.name = "MenuJobEditado".to_string();
    assert!(!app.save_job_form(Some(idx)));
    let toast = app.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(toast.contains("Retenção"), "deveria avisar do campo inválido, toast: {:?}", toast);
    assert_eq!(reload().jobs[idx].name, "MenuJob");
    app.job.data.retention_limit = "3".to_string();
    assert!(app.save_job_form(Some(idx)));
    let edited = reload().jobs.into_iter().find(|j| j.job_id == saved.job_id).unwrap();
    assert_eq!(edited.name, "MenuJobEditado");
    assert_eq!(edited.retention_limit, 3);
    assert_eq!(reload().jobs.iter().filter(|j| j.job_id == saved.job_id).count(), 1, "editar não pode duplicar o job");

    // O que o menu gravou é o que o motor usa: backup com o job recarregado do disco.
    let job_from_disk = reload().jobs.into_iter().find(|j| j.job_id == saved.job_id).unwrap();
    let gs = reload().global_settings;
    let r = run(&job_from_disk, &gs).await;
    assert_eq!(r.ok().status, "SUCCESS");
    let restored = restore_latest(&dest, &job_from_disk, &w.path().join("r"), Some("chave-do-form"), true);
    assert_eq!(restored, without(tree_hashes(&src), &["lixo.tmp", "sub/x.tmp", "excluir"]));
}

/// Editing a paused job must not resume it, and editing a late one must not run it at once.
#[test]
#[ignore]
fn editing_a_job_keeps_it_paused_and_never_schedules_it_in_the_past() {
    let (_dir, _l, _s) = isolated!("editing_a_job_keeps_it_paused");
    let _db = db_lock();
    let w = workdir();
    let dest = w.path().join("destino");
    let mut app = new_app(&dest);
    let mut j = job("Pausada", w.path(), &dest, BackupMode::Full, BackupFormat::Folder);
    j.is_enabled = false;
    j.last_backup_time = Some(chrono::Utc::now() - chrono::Duration::days(30));
    app.config.jobs = vec![j];
    app.config.save_merged().unwrap();
    app.job.data = JobFormData::from_job(&app.config.jobs[0]);
    app.job.data.exclude_rules = "*.tmp".into();
    assert!(app.save_job_form(Some(0)));

    let saved = reload().jobs.remove(0);
    assert_eq!(saved.exclude_rules, "*.tmp");
    assert!(!saved.is_enabled);
    assert!(saved.next_backup_time.unwrap() > chrono::Utc::now());
}

/// Trocar o agendamento de um job existente tem de chegar ao disco. `save_merged`
/// preserva os horários que estão no arquivo (quem manda neles é o daemon), e por isso o
/// horário recalculado pelo formulário era descartado em silêncio: o job só passava a
/// obedecer o intervalo novo depois da execução seguinte.
#[test]
#[ignore]
fn menu_job_form_trocar_o_intervalo_reagenda_no_disco() {
    let (_dir, _l, _s) = isolated!("menu_job_form_trocar_o_intervalo");
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut app = new_app(&w.path().join("destino-global"));

    let mut form = full_form(&src, &dest);
    form.name = "JobIntervalo".to_string();
    form.schedule_mode = crate::models::ScheduleMode::Interval;
    form.interval_seconds = 7200;
    app.job.data = form.clone();
    app.save_job_form(None);

    let salvo = reload().jobs.into_iter().find(|j| j.name == "JobIntervalo").expect("job não foi salvo");
    let _c = CatalogGuard(salvo.job_id.clone());
    let longe = salvo.next_backup_time.expect("job novo tem de vir agendado");
    assert!((longe - chrono::Utc::now()).num_seconds() > 3600, "duas horas à frente: {}", longe);

    // O usuário reabre o job e troca para 5 minutos.
    let indice = app.config.jobs.iter().position(|j| j.name == "JobIntervalo").unwrap();
    form.interval_seconds = 300;
    app.job.data = form;
    app.save_job_form(Some(indice));

    let perto = reload()
        .jobs
        .into_iter()
        .find(|j| j.name == "JobIntervalo")
        .unwrap()
        .next_backup_time
        .expect("o job tem de continuar agendado");
    assert_eq!(reload().jobs.iter().filter(|j| j.name == "JobIntervalo").count(), 1, "editar não pode duplicar o job");
    let faltam = (perto - chrono::Utc::now()).num_seconds();
    assert!(
        (60..=400).contains(&faltam),
        "o horário tem de seguir o intervalo novo (5 min), e não o antigo: faltam {}s",
        faltam
    );
}
