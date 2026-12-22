pub mod local;
pub mod cloud;
pub mod ftp;
pub mod sftp;
pub mod opendal;

pub use cloud::parse_date_from_name;

use chrono::{DateTime, Utc, Datelike};
use crate::models::{JobConfig, RetentionMode, GlobalSettings, CloudSettings, GFSConfig};
use std::collections::HashSet;
use std::hash::Hash;

/// Gera chaves de dia/semana/mês para GFS, convertendo UTC → TZ configurado.
pub fn make_gfs_keys(dt: &DateTime<Utc>, tz_setting: &str) -> (String, String, String) {
    if tz_setting.eq_ignore_ascii_case("Local") {
        let local: chrono::DateTime<chrono::Local> = (*dt).into();
        return (
            format!("{}-{}-{}", local.year(), local.month(), local.day()),
            format!("{}-{}", local.year(), local.iso_week().week()),
            format!("{}-{}", local.year(), local.month()),
        );
    }
    if let Ok(tz) = tz_setting.parse::<chrono_tz::Tz>() {
        let tz_dt = dt.with_timezone(&tz);
        return (
            format!("{}-{}-{}", tz_dt.year(), tz_dt.month(), tz_dt.day()),
            format!("{}-{}", tz_dt.year(), tz_dt.iso_week().week()),
            format!("{}-{}", tz_dt.year(), tz_dt.month()),
        );
    }
    // Fallback UTC
    (
        format!("{}-{}-{}", dt.year(), dt.month(), dt.day()),
        format!("{}-{}", dt.year(), dt.iso_week().week()),
        format!("{}-{}", dt.year(), dt.month()),
    )
}

/// Dado um conjunto de backups (identificador + data), calcula quais devem ser mantidos
/// segundo a política GFS (Grandfather-Father-Son): um por dia até `keep_daily`, um por
/// semana até `keep_weekly`, um por mês até `keep_monthly`, sempre priorizando o mais
/// recente de cada período.
///
/// M: esse algoritmo estava copiado quase verbatim em `retention/local.rs`,
/// `retention/mod.rs::apply_cloud_retention` e `retention/ftp.rs::apply_ftp_retention` —
/// centralizado aqui para que uma correção futura não precise ser replicada nos três
/// lugares (e para que eles nunca fiquem fora de sincronia entre si).
pub fn compute_gfs_keep_set<K: Clone + Hash + Eq>(
    backups: &[(K, DateTime<Utc>)],
    gfs: &GFSConfig,
    tz_setting: &str,
) -> HashSet<K> {
    let mut sorted: Vec<&(K, DateTime<Utc>)> = backups.iter().collect();
    sorted.sort_by_key(|(_, dt)| *dt);
    sorted.reverse(); // Mais novo -> mais antigo

    let mut to_keep = HashSet::new();
    let mut daily_kept = 0;
    let mut weekly_kept = 0;
    let mut monthly_kept = 0;
    let mut kept_days = HashSet::new();
    let mut kept_weeks = HashSet::new();
    let mut kept_months = HashSet::new();

    for (id, dt) in sorted {
        let (day_key, week_key, month_key) = make_gfs_keys(dt, tz_setting);
        let mut keep_this = false;

        if daily_kept < gfs.keep_daily && !kept_days.contains(&day_key) {
            keep_this = true;
            daily_kept += 1;
            kept_days.insert(day_key);
        }
        if weekly_kept < gfs.keep_weekly && !kept_weeks.contains(&week_key) {
            keep_this = true;
            weekly_kept += 1;
            kept_weeks.insert(week_key);
        }
        if monthly_kept < gfs.keep_monthly && !kept_months.contains(&month_key) {
            keep_this = true;
            monthly_kept += 1;
            kept_months.insert(month_key);
        }

        if keep_this {
            to_keep.insert(id.clone());
        }
    }

    to_keep
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn compute_gfs_keep_set_keeps_newest_per_day_within_quota() {
        let gfs = GFSConfig { keep_daily: 2, keep_weekly: 0, keep_monthly: 0 };
        let backups = vec![
            ("day3_morning".to_string(), Utc.with_ymd_and_hms(2026, 1, 3, 8, 0, 0).unwrap()),
            ("day3_evening".to_string(), Utc.with_ymd_and_hms(2026, 1, 3, 20, 0, 0).unwrap()),
            ("day2".to_string(), Utc.with_ymd_and_hms(2026, 1, 2, 12, 0, 0).unwrap()),
            ("day1".to_string(), Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap()),
        ];

        let keep = compute_gfs_keep_set(&backups, &gfs, "UTC");

        assert!(keep.contains("day3_evening"));
        assert!(!keep.contains("day3_morning"));
        assert!(keep.contains("day2"));
        assert!(!keep.contains("day1"));
    }

    #[test]
    fn compute_gfs_keep_set_zero_quotas_keeps_nothing() {
        let gfs = GFSConfig { keep_daily: 0, keep_weekly: 0, keep_monthly: 0 };
        let backups = vec![("a".to_string(), Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap())];
        assert!(compute_gfs_keep_set(&backups, &gfs, "UTC").is_empty());
    }

    #[test]
    fn compute_gfs_keep_set_monthly_slot_keeps_newest_of_month() {
        let gfs = GFSConfig { keep_daily: 0, keep_weekly: 0, keep_monthly: 1 };
        let backups = vec![
            ("newest_in_month".to_string(), Utc.with_ymd_and_hms(2026, 1, 20, 12, 0, 0).unwrap()),
            ("older_in_month".to_string(), Utc.with_ymd_and_hms(2026, 1, 10, 12, 0, 0).unwrap()),
            ("previous_month".to_string(), Utc.with_ymd_and_hms(2025, 12, 15, 12, 0, 0).unwrap()),
        ];

        let keep = compute_gfs_keep_set(&backups, &gfs, "UTC");

        assert!(keep.contains("newest_in_month"));
        assert!(!keep.contains("older_in_month"));
        assert!(!keep.contains("previous_month"));
    }

    #[test]
    fn make_gfs_keys_utc_stable_within_same_day() {
        let dt1 = Utc.with_ymd_and_hms(2026, 1, 14, 1, 0, 0).unwrap();
        let dt2 = Utc.with_ymd_and_hms(2026, 1, 14, 23, 59, 0).unwrap();
        let (d1, w1, m1) = make_gfs_keys(&dt1, "UTC");
        let (d2, w2, m2) = make_gfs_keys(&dt2, "UTC");
        assert_eq!(d1, d2);
        assert_eq!(w1, w2);
        assert_eq!(m1, m2);
    }

    #[test]
    fn make_gfs_keys_different_days_differ() {
        let dt1 = Utc.with_ymd_and_hms(2026, 1, 14, 12, 0, 0).unwrap();
        let dt2 = Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
        let (d1, _, _) = make_gfs_keys(&dt1, "UTC");
        let (d2, _, _) = make_gfs_keys(&dt2, "UTC");
        assert_ne!(d1, d2);
    }

    #[test]
    fn make_gfs_keys_day_boundary_shifts_with_named_timezone() {
        // 2026-01-15 01:00 UTC == 2026-01-14 22:00 em America/Sao_Paulo (UTC-3)
        let dt = Utc.with_ymd_and_hms(2026, 1, 15, 1, 0, 0).unwrap();
        let (day_utc, _, _) = make_gfs_keys(&dt, "UTC");
        let (day_tz, _, _) = make_gfs_keys(&dt, "America/Sao_Paulo");
        assert_ne!(day_utc, day_tz, "o dia deveria mudar ao cruzar a fronteira de fuso horário");
    }

    #[test]
    fn make_gfs_keys_invalid_timezone_falls_back_to_utc() {
        let dt = Utc.with_ymd_and_hms(2026, 1, 14, 12, 0, 0).unwrap();
        let (day_invalid, week_invalid, month_invalid) = make_gfs_keys(&dt, "Nao/Existe");
        let (day_utc, week_utc, month_utc) = make_gfs_keys(&dt, "UTC");
        assert_eq!(day_invalid, day_utc);
        assert_eq!(week_invalid, week_utc);
        assert_eq!(month_invalid, month_utc);
    }

    #[test]
    fn make_gfs_keys_different_months_differ() {
        let dt1 = Utc.with_ymd_and_hms(2026, 1, 31, 12, 0, 0).unwrap();
        let dt2 = Utc.with_ymd_and_hms(2026, 2, 1, 12, 0, 0).unwrap();
        let (_, _, m1) = make_gfs_keys(&dt1, "UTC");
        let (_, _, m2) = make_gfs_keys(&dt2, "UTC");
        assert_ne!(m1, m2);
    }
}

/// Whether retention may delete backups of this job. If not, says why in the log.
fn may_delete(job: &JobConfig, global: &GlobalSettings, tx: &tokio::sync::mpsc::UnboundedSender<String>) -> bool {
    // Every incremental backup holds only what changed: the oldest one is the only copy of the
    // files that never changed since.
    if job.backup_mode == crate::models::BackupMode::IncrementalFile {
        let _ = tx.send("Retenção não se aplica ao modo Incremental: cada backup depende dos anteriores.".to_string());
        return false;
    }
    let (mode, limit, gfs) = if job.use_global_limit {
        (global.retention_mode, global.retention_limit, &global.gfs_config)
    } else {
        (job.retention_mode, job.retention_limit, &job.gfs_config)
    };
    let keeps_something = match mode {
        RetentionMode::Simple => limit > 0,
        RetentionMode::GFS => gfs.keep_daily > 0 || gfs.keep_weekly > 0 || gfs.keep_monthly > 0,
    };
    if !keeps_something {
        let _ = tx.send("Retenção ignorada: o limite 0 apagaria todos os backups.".to_string());
    }
    keeps_something
}

pub fn apply_retention(
    job: &JobConfig,
    base_dest: &str,
    global_settings: &GlobalSettings,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder: &str,
) {
    if !may_delete(job, global_settings, tx) {
        return;
    }
    let mode = if job.use_global_limit {
        global_settings.retention_mode
    } else {
        job.retention_mode
    };

    match mode {
        RetentionMode::Simple => local::apply_simple_retention(job, base_dest, global_settings, tx, cloud_folder),
        RetentionMode::GFS => local::apply_gfs_retention(job, base_dest, global_settings, tx, cloud_folder),
    }
}

pub async fn apply_cloud_retention(
    job: &JobConfig,
    cloud: &CloudSettings,
    global_settings: &GlobalSettings,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder_name: &str,
) {
    if !may_delete(job, global_settings, tx) {
        return;
    }
    let mode = if job.use_global_limit {
        global_settings.retention_mode
    } else {
        job.retention_mode
    };

    let limit = if job.use_global_limit {
        global_settings.retention_limit
    } else {
        job.retention_limit
    };
    
    let gfs = if job.use_global_limit {
        &global_settings.gfs_config
    } else {
        &job.gfs_config
    };

    let _ = tx.send("Iniciando retenção na nuvem...".to_string());
    
    if cloud.provider == crate::models::CloudProvider::Ftp {
        ftp::apply_ftp_retention(job, cloud, global_settings, tx, cloud_folder_name).await;
        return;
    }
    
    let (backups, op_opt, sftp_opt) = match cloud::get_cloud_backups(job, cloud, &global_settings.timezone, tx, cloud_folder_name).await {
        Ok(res) => res,
        Err(e) => {
            let _ = tx.send(format!("Erro ao listar backups na nuvem: {}", e));
            return;
        }
    };
    
    if backups.is_empty() { return; }

    match mode {
        RetentionMode::Simple => {
            let mut sorted = backups.clone();
            sorted.sort_by_key(|a| a.1); // Antigo -> Novo
            let excedente = if sorted.len() > limit as usize { sorted.len() - limit as usize } else { 0 };
            
            if excedente > 0 {
                let _ = tx.send(format!("Aplicando retenção simples na nuvem (limite {}). Total: {}", limit, sorted.len()));
                let to_delete: Vec<_> = sorted.into_iter().take(excedente).map(|(name, _)| name).collect();
                for name in to_delete {
                    cloud::delete_cloud_backup(cloud, &name, op_opt.as_ref(), sftp_opt.as_ref(), tx).await;
                }
            }
        },
        RetentionMode::GFS => {
            let _ = tx.send(format!("Aplicando retenção GFS na nuvem (D:{}/W:{}/M:{}). Total: {}", gfs.keep_daily, gfs.keep_weekly, gfs.keep_monthly, backups.len()));

            // M: algoritmo centralizado (era copiado 3x: aqui, retenção local e FTP nativo).
            let to_keep = compute_gfs_keep_set(&backups, gfs, &global_settings.timezone);

            for (name, _) in backups {
                if !to_keep.contains(&name) {
                    cloud::delete_cloud_backup(cloud, &name, op_opt.as_ref(), sftp_opt.as_ref(), tx).await;
                }
            }
        }
    }
}
