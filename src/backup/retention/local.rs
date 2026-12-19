use std::fs;
use std::path::{Path, PathBuf};
use crate::models::JobConfig;
use super::parse_date_from_name;

pub fn apply_simple_retention(job: &JobConfig, base_dest: &str, global_settings: &crate::models::GlobalSettings, tx: &tokio::sync::mpsc::UnboundedSender<String>, cloud_folder: &str) {
    let limit = if job.use_global_limit {
        global_settings.retention_limit
    } else {
        job.retention_limit
    };
    
    let mut backups = Vec::new();
    
    // Ler da raiz
    if let Ok(entries) = fs::read_dir(base_dest) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{}_", job.name)) && name != "blocks" {
                if let Some(dt) = parse_date_from_name(&name, &job.name, &global_settings.timezone, "") {
                    backups.push((entry.path(), dt));
                }
            }
        }
    }
    
    // Ler da subpasta
    if !cloud_folder.is_empty() {
        let sub_path = Path::new(base_dest).join(cloud_folder);
        if let Ok(entries) = fs::read_dir(sub_path) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(&format!("{}_", job.name)) {
                    if let Some(dt) = parse_date_from_name(&name, &job.name, &global_settings.timezone, "") {
                        backups.push((entry.path(), dt));
                    }
                }
            }
        }
    }
    
    if backups.len() as u32 > limit {
        let _ = tx.send(format!("Aplicando retenção simples (limite {}). Total: {}", limit, backups.len()));
        backups.sort_by_key(|k| k.1); // Antigo -> Novo
        let excedente = backups.len() - limit as usize;
        for (path, _) in backups.iter().take(excedente) {
            delete_backup(path, tx);
        }
    }
}

pub fn apply_gfs_retention(job: &JobConfig, base_dest: &str, global_settings: &crate::models::GlobalSettings, tx: &tokio::sync::mpsc::UnboundedSender<String>, cloud_folder: &str) {
    let gfs = if job.use_global_limit {
        &global_settings.gfs_config
    } else {
        &job.gfs_config
    };

    let mut backups = Vec::new();
    
    // Ler da raiz
    if let Ok(entries) = fs::read_dir(base_dest) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{}_", job.name)) && name != "blocks" {
                if let Some(dt) = parse_date_from_name(&name, &job.name, &global_settings.timezone, "") {
                    backups.push((entry.path(), dt));
                }
            }
        }
    }
    
    // Ler da subpasta
    if !cloud_folder.is_empty() {
        let sub_path = Path::new(base_dest).join(cloud_folder);
        if let Ok(entries) = fs::read_dir(sub_path) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(&format!("{}_", job.name)) {
                    if let Some(dt) = parse_date_from_name(&name, &job.name, &global_settings.timezone, "") {
                        backups.push((entry.path(), dt));
                    }
                }
            }
        }
    }

    if backups.is_empty() { return; }

    let _ = tx.send(format!("Aplicando retenção GFS (D:{}/W:{}/M:{}). Total backups: {}", gfs.keep_daily, gfs.keep_weekly, gfs.keep_monthly, backups.len()));

    // M: algoritmo centralizado em retention/mod.rs (era copiado 3x: aqui, na nuvem via
    // opendal/SFTP e no FTP nativo).
    let to_keep = super::compute_gfs_keep_set(&backups, gfs, &global_settings.timezone);

    // Deletar os que não estão no set to_keep
    for (path, _) in backups {
        if !to_keep.contains(&path) {
            delete_backup(&path, tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        BackupFormat, BackupMode, GFSConfig, GlobalSettings, JobCloudOption, JobConfig,
        JobVssOption, NotificationSettings, RetentionMode, ScheduleMode, UploadMode,
    };

    fn make_job(name: &str, retention_limit: u32) -> JobConfig {
        JobConfig {
            job_id: "test-job".to_string(),
            name: name.to_string(),
            source_path: "C:\\fake\\source".to_string(),
            destination_path: "C:\\fake\\dest".to_string(),
            backup_format: BackupFormat::Folder,
            backup_mode: BackupMode::Full,
            retention_limit,
            interval_seconds: 3600,
            is_enabled: true,
            enable_notifications: false,
            use_global_interval: true,
            use_global_destination: false,
            use_global_limit: true,
            use_global_cloud_folder: true,
            cloud_folder_name: "BahckupManager".to_string(),
            cloud_option: JobCloudOption::None,
            use_global_upload_mode: true,
            upload_mode: UploadMode::StagingLocal,
            vss_option: JobVssOption::Global,
            use_global_encryption: true,
            encryption_key: String::new(),
            retention_mode: RetentionMode::Simple,
            gfs_config: GFSConfig { keep_daily: 7, keep_weekly: 4, keep_monthly: 12 },
            use_global_compression: true,
            enable_compression: false,
            last_backup_time: None,
            next_backup_time: None,
            schedule_mode: ScheduleMode::Interval,
            cron_expression: String::new(),
            exclude_rules: String::new(),
            last_verify_time: None,
        }
    }

    fn make_global_settings(retention_limit: u32) -> GlobalSettings {
        GlobalSettings {
            destination: String::new(),
            interval_seconds: 3600,
            retention_limit,
            run_delayed_backups: false,
            language: crate::i18n::Language::PtBr,
            timezone: "UTC".to_string(),
            global_cloud_profile: None,
            ipc_port: 51423,
            use_vss: false,
            encryption_key: String::new(),
            enable_compression: false,
            notifications: NotificationSettings::default(),
            verify_interval_hours: 0,
            retention_mode: RetentionMode::Simple,
            gfs_config: GFSConfig { keep_daily: 7, keep_weekly: 4, keep_monthly: 12 },
            last_seen_version: String::new(),
            debug_log: false,
            check_updates: true,
            cloud_folder_name: "BahckupManager".to_string(),
            upload_mode: UploadMode::StagingLocal,
            max_concurrent_backups: 3,
            low_priority_backups: true,
        }
    }

    /// Cria uma pasta de backup vazia com o nome no formato usado pelo engine:
    /// "{job_name}_{YYYYMMDD_HHMMSS}"
    fn make_backup_dir(base: &Path, job_name: &str, y: i32, m: u32, d: u32, h: u32, mi: u32, s: u32) -> PathBuf {
        let name = format!("{}_{:04}{:02}{:02}_{:02}{:02}{:02}", job_name, y, m, d, h, mi, s);
        let path = base.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>) {
        while rx.try_recv().is_ok() {}
    }

    #[test]
    fn simple_retention_keeps_only_the_newest_n() {
        let temp = tempfile::tempdir().unwrap();
        let job = make_job("TestJob", 2);
        let gs = make_global_settings(2);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let d1 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 1, 12, 0, 0);
        let d2 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 2, 12, 0, 0);
        let d3 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 3, 12, 0, 0);

        apply_simple_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(!d1.exists(), "backup mais antigo deveria ter sido removido");
        assert!(d2.exists(), "backup do meio deveria permanecer (dentro do limite de 2)");
        assert!(d3.exists(), "backup mais novo deveria permanecer");
    }

    #[test]
    fn simple_retention_under_limit_deletes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let job = make_job("TestJob", 5);
        let gs = make_global_settings(5);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let d1 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 1, 12, 0, 0);
        let d2 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 2, 12, 0, 0);

        apply_simple_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(d1.exists());
        assert!(d2.exists());
    }

    #[test]
    fn simple_retention_ignores_backups_from_other_jobs() {
        let temp = tempfile::tempdir().unwrap();
        let job = make_job("TestJob", 1);
        let gs = make_global_settings(1);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let mine_old = make_backup_dir(temp.path(), "TestJob", 2026, 1, 1, 12, 0, 0);
        let mine_new = make_backup_dir(temp.path(), "TestJob", 2026, 1, 2, 12, 0, 0);
        let other = make_backup_dir(temp.path(), "OutroJob", 2026, 1, 1, 12, 0, 0);

        apply_simple_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(!mine_old.exists());
        assert!(mine_new.exists());
        assert!(other.exists(), "backup de outro job nunca deve ser tocado");
    }

    #[test]
    fn simple_retention_never_deletes_blocks_dir() {
        let temp = tempfile::tempdir().unwrap();
        let job = make_job("TestJob", 0);
        let gs = make_global_settings(0);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        // "blocks" começa com o nome do job só coincidentemente? Não, mas o guard
        // `name != "blocks"` existe justamente para o caso de deduplicação, onde
        // a pasta "blocks" fica na raiz do destino junto dos backups.
        let blocks_dir = temp.path().join("blocks");
        fs::create_dir_all(&blocks_dir).unwrap();

        apply_simple_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(blocks_dir.exists(), "a pasta 'blocks' nao deve ser confundida com um backup e apagada");
    }

    #[test]
    fn gfs_retention_keeps_one_per_day_within_daily_quota() {
        let temp = tempfile::tempdir().unwrap();
        let mut job = make_job("TestJob", 0);
        job.retention_mode = RetentionMode::GFS;
        job.gfs_config = GFSConfig { keep_daily: 2, keep_weekly: 0, keep_monthly: 0 };
        let mut gs = make_global_settings(0);
        gs.gfs_config = job.gfs_config.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        // Dois backups no mesmo dia (2026-01-03): só o mais novo do dia deve contar
        // para a cota diária; o outro precisa ser coberto por weekly/monthly ou apagado.
        let day3_morning = make_backup_dir(temp.path(), "TestJob", 2026, 1, 3, 8, 0, 0);
        let day3_evening = make_backup_dir(temp.path(), "TestJob", 2026, 1, 3, 20, 0, 0);
        let day2 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 2, 12, 0, 0);
        let day1 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 1, 12, 0, 0);

        apply_gfs_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(day3_evening.exists(), "backup mais novo do dia 3 deve ser mantido (slot diario)");
        assert!(!day3_morning.exists(), "segundo backup do mesmo dia nao deve ocupar outro slot diario");
        assert!(day2.exists(), "dia 2 deve ocupar o segundo slot diario (keep_daily=2)");
        assert!(!day1.exists(), "dia 1 excede a cota diaria e nao tem cota semanal/mensal");
    }

    #[test]
    fn gfs_retention_zero_quotas_deletes_everything() {
        let temp = tempfile::tempdir().unwrap();
        let mut job = make_job("TestJob", 0);
        job.retention_mode = RetentionMode::GFS;
        job.gfs_config = GFSConfig { keep_daily: 0, keep_weekly: 0, keep_monthly: 0 };
        let mut gs = make_global_settings(0);
        gs.gfs_config = job.gfs_config.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let d1 = make_backup_dir(temp.path(), "TestJob", 2026, 1, 1, 12, 0, 0);

        apply_gfs_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(!d1.exists());
    }

    #[test]
    fn gfs_retention_monthly_slot_keeps_backup_outside_daily_weekly_window() {
        let temp = tempfile::tempdir().unwrap();
        let mut job = make_job("TestJob", 0);
        job.retention_mode = RetentionMode::GFS;
        // Sem cota diária/semanal, só mensal: deve sobrar 1 backup por mês.
        job.gfs_config = GFSConfig { keep_daily: 0, keep_weekly: 0, keep_monthly: 1 };
        let mut gs = make_global_settings(0);
        gs.gfs_config = job.gfs_config.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let newest_in_month = make_backup_dir(temp.path(), "TestJob", 2026, 1, 20, 12, 0, 0);
        let older_in_month = make_backup_dir(temp.path(), "TestJob", 2026, 1, 10, 12, 0, 0);
        let previous_month = make_backup_dir(temp.path(), "TestJob", 2025, 12, 15, 12, 0, 0);

        apply_gfs_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "");
        drain(&mut rx);

        assert!(newest_in_month.exists(), "backup mais novo do mes deve ocupar o slot mensal");
        assert!(!older_in_month.exists(), "segundo backup do mesmo mes nao deve sobrar");
        assert!(!previous_month.exists(), "mes anterior excede keep_monthly=1");
    }

    #[test]
    fn simple_retention_reads_from_cloud_folder_subdirectory() {
        let temp = tempfile::tempdir().unwrap();
        let job = make_job("TestJob", 1);
        let gs = make_global_settings(1);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let sub = temp.path().join("BahckupManager");
        fs::create_dir_all(&sub).unwrap();
        let old = make_backup_dir(&sub, "TestJob", 2026, 1, 1, 12, 0, 0);
        let new = make_backup_dir(&sub, "TestJob", 2026, 1, 2, 12, 0, 0);

        apply_simple_retention(&job, temp.path().to_str().unwrap(), &gs, &tx, "BahckupManager");
        drain(&mut rx);

        assert!(!old.exists());
        assert!(new.exists());
    }
}

fn delete_backup(path: &PathBuf, tx: &tokio::sync::mpsc::UnboundedSender<String>) {
    let _ = tx.send(format!("Removendo backup antigo: {:?}", path));
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(e) = result {
        let _ = tx.send(format!("Aviso: Falha ao remover {:?}: {}", path, e));
    }
}
