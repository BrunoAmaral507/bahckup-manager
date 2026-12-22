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

/// The limits that apply to `job`: its own or the global ones.
fn policy<'a>(job: &'a JobConfig, global: &'a GlobalSettings) -> (RetentionMode, u32, &'a GFSConfig) {
    if job.use_global_limit {
        (global.retention_mode, global.retention_limit, &global.gfs_config)
    } else {
        (job.retention_mode, job.retention_limit, &job.gfs_config)
    }
}

/// How many backups retention keeps at most. An Incremental job makes a complete copy once in
/// that many backups.
pub fn backups_kept(mode: RetentionMode, limit: u32, gfs: &GFSConfig) -> u32 {
    match mode {
        RetentionMode::Simple => limit,
        RetentionMode::GFS => gfs.keep_daily.saturating_add(gfs.keep_weekly).saturating_add(gfs.keep_monthly),
    }
}

pub fn full_copy_every(job: &JobConfig, global: &GlobalSettings) -> u32 {
    let (mode, limit, gfs) = policy(job, global);
    backups_kept(mode, limit, gfs)
}

/// The backups that retention deletes, oldest first. `fulls` are the complete copies of an
/// Incremental job (`FileCatalog::fulls`).
fn to_delete<K: Clone + Hash + Eq>(
    mut backups: Vec<(K, DateTime<Utc>)>,
    job: &JobConfig,
    global: &GlobalSettings,
    fulls: &[String],
) -> Vec<K> {
    let (mode, limit, gfs) = policy(job, global);
    backups.sort_by_key(|(_, date)| *date);
    let mut keep: HashSet<K> = match mode {
        RetentionMode::Simple => backups.iter().rev().take(limit as usize).map(|(id, _)| id.clone()).collect(),
        RetentionMode::GFS => compute_gfs_keep_set(&backups, gfs, &global.timezone),
    };
    if job.backup_mode == crate::models::BackupMode::IncrementalFile {
        // A kept backup only has what changed: it needs all others back to its complete copy, or
        // every older one when that copy is not known.
        let fulls: HashSet<DateTime<Utc>> =
            fulls.iter().filter_map(|name| parse_date_from_name(name, &job.name, &global.timezone, "")).collect();
        let mut needed = false;
        for (id, date) in backups.iter().rev() {
            needed |= keep.contains(id);
            if needed {
                keep.insert(id.clone());
                needed = !fulls.contains(date);
            }
        }
    }
    backups.into_iter().map(|(id, _)| id).filter(|id| !keep.contains(id)).collect()
}

/// Whether retention may delete backups of this job. If not, says why in the log.
fn may_delete(job: &JobConfig, global: &GlobalSettings, tx: &tokio::sync::mpsc::UnboundedSender<String>) -> bool {
    let keeps_something = full_copy_every(job, global) > 0;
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
    fulls: &[String],
) {
    if may_delete(job, global_settings, tx) {
        local::apply_local_retention(job, base_dest, global_settings, tx, cloud_folder, fulls);
    }
}

pub async fn apply_cloud_retention(
    job: &JobConfig,
    cloud: &CloudSettings,
    global_settings: &GlobalSettings,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder_name: &str,
    fulls: &[String],
) {
    if !may_delete(job, global_settings, tx) {
        return;
    }
    let _ = tx.send("Iniciando retenção na nuvem...".to_string());

    if cloud.provider == crate::models::CloudProvider::Ftp {
        ftp::apply_ftp_retention(job, cloud, global_settings, tx, cloud_folder_name, fulls).await;
        return;
    }

    let (backups, op_opt, sftp_opt) = match cloud::get_cloud_backups(job, cloud, &global_settings.timezone, tx, cloud_folder_name).await {
        Ok(res) => res,
        Err(e) => {
            let _ = tx.send(format!("Erro ao listar backups na nuvem: {}", e));
            return;
        }
    };
    for name in to_delete(backups, job, global_settings, fulls) {
        cloud::delete_cloud_backup(cloud, &name, op_opt.as_ref(), sftp_opt.as_ref(), tx).await;
    }
}
