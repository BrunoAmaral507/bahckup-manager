use crate::models::{JobConfig, CloudSettings, CloudProvider};
use russh::client;
use russh_sftp::client::SftpSession;
use std::sync::Arc;

pub fn parse_date_from_name(name: &str, job_name: &str, tz_setting: &str, cloud_folder_name: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let clean_name = name.trim_start_matches('/');
    let inner_name = if !cloud_folder_name.is_empty() {
        let folder_prefix = format!("{}/", cloud_folder_name);
        if clean_name.starts_with(&folder_prefix) {
            clean_name.strip_prefix(&folder_prefix).unwrap()
        } else {
            clean_name
        }
    } else {
        clean_name
    };
    
    let prefix = format!("{}_", job_name);
    // Limpar prefixos de path e sufixos antes de parsear
    let clean_inner = inner_name.trim_end_matches('/');
    if let Some(rest) = clean_inner.strip_prefix(&prefix) {
        // Remover extensão (.zip) e barras
        let timestamp_str = rest.split('.').next().unwrap_or(rest).trim_end_matches('/');
        if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(timestamp_str, "%Y%m%d_%H%M%S") {
            // Interpretar o timestamp no TZ configurado (é o TZ em que foi nomeado)
            if tz_setting.eq_ignore_ascii_case("UTC") {
                return Some(chrono::DateTime::from_naive_utc_and_offset(ndt, chrono::Utc));
            }
            if tz_setting.eq_ignore_ascii_case("Local") {
                if let Some(local_dt) = ndt.and_local_timezone(chrono::Local).earliest() {
                    return Some(local_dt.with_timezone(&chrono::Utc));
                }
            } else if let Ok(tz) = tz_setting.parse::<chrono_tz::Tz>() {
                if let Some(tz_dt) = ndt.and_local_timezone(tz).earliest() {
                    return Some(tz_dt.with_timezone(&chrono::Utc));
                }
            }
            // Fallback: tratar como UTC
            return Some(chrono::DateTime::from_naive_utc_and_offset(ndt, chrono::Utc));
        }
    }
    None
}

pub fn extract_backup_key(path: &str, job_name: &str, cloud_folder_name: &str) -> Option<String> {
    let clean = path.trim_start_matches('/');
    let prefix = format!("{}_", job_name);
    
    if cloud_folder_name.is_empty() {
        // Sem subpasta: backups estão na raiz
        if !clean.starts_with(&prefix) {
            return None;
        }
        if let Some(slash_pos) = clean.find('/') {
            let folder_name = &clean[..slash_pos];
            if folder_name.starts_with(&prefix) {
                return Some(folder_name.to_string());
            }
        }
        return Some(clean.to_string());
    }
    
    let folder_prefix = format!("{}/", cloud_folder_name);
    
    let inner_path = if clean.starts_with(&folder_prefix) {
        clean.strip_prefix(&folder_prefix).unwrap()
    } else if clean.starts_with(&prefix) {
        // Backup legado na raiz (sem subpasta) — compat retroativo
        if let Some(slash_pos) = clean.find('/') {
            let folder_name = &clean[..slash_pos];
            if folder_name.starts_with(&prefix) {
                return Some(folder_name.to_string());
            }
        }
        return Some(clean.to_string());
    } else {
        return None;
    };
    
    if !inner_path.starts_with(&prefix) {
        return None;
    }
    
    if let Some(slash_pos) = inner_path.find('/') {
        let folder_name = &inner_path[..slash_pos];
        if folder_name.starts_with(&prefix) {
            return Some(format!("{}/{}", cloud_folder_name, folder_name));
        }
    }
    
    Some(format!("{}/{}", cloud_folder_name, inner_path))
}

pub async fn get_cloud_backups(
    job: &JobConfig,
    cloud: &CloudSettings,
    tz_setting: &str,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder_name: &str,
) -> Result<(Vec<(String, chrono::DateTime<chrono::Utc>)>, Option<opendal::Operator>, Option<SftpSession>), String> {
    let mut backups = Vec::new();
    let prefix = format!("{}_", job.name);

    if matches!(cloud.provider, CloudProvider::Sftp) {
        let config = Arc::new(client::Config::default());
        let sh = crate::backup::cloud::SftpClientHandler { host: cloud.host.clone() };
        let endpoint = if cloud.port > 0 { format!("{}:{}", cloud.host, cloud.port) } else { format!("{}:22", cloud.host) };
        
        let connect_future = client::connect(config, endpoint, sh);
        let mut session = match tokio::time::timeout(std::time::Duration::from_secs(30), connect_future).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return Err(format!("Falha na conexão SFTP: {}", e)),
            Err(_) => return Err("Timeout ao conectar ao servidor SFTP (30s)".to_string()),
        };
        if !session.authenticate_password(&cloud.access_key, &cloud.secret_key).await.map_err(|e| e.to_string())?.success() {
            return Err("Falha na autenticação SFTP".to_string());
        }
        
        let channel = session.channel_open_session().await.map_err(|e| e.to_string())?;
        channel.request_subsystem(true, "sftp").await.map_err(|e| e.to_string())?;
        let sftp = SftpSession::new(channel.into_stream()).await.map_err(|e| e.to_string())?;

        let read_path = if cloud_folder_name.is_empty() { ".".to_string() } else { format!("./{}", cloud_folder_name) };
        if let Ok(entries) = sftp.read_dir(&read_path).await {
            for entry in entries {
                let filename_str = entry.file_name().to_string();
                if filename_str.starts_with(&prefix) {
                    if let Some(dt) = parse_date_from_name(&filename_str, &job.name, tz_setting, cloud_folder_name) {
                        let key = if cloud_folder_name.is_empty() { filename_str } else { format!("{}/{}", cloud_folder_name, filename_str) };
                        backups.push((key, dt));
                    }
                }
            }
        }
        let _ = tx.send(format!("Retenção nuvem SFTP: {} backups encontrados", backups.len()));
        return Ok((backups, None, Some(sftp)));
    }

    // SFTP já retornou acima; os demais usam o mesmo operador (com repetição) do envio.
    let op = crate::backup::cloud::setup_opendal(cloud)?;

    let list_path = if cloud_folder_name.is_empty() {
        "/".to_string()
    } else {
        format!("{}/", cloud_folder_name)
    };

    let entries_res = op.list(&list_path).await;
    match entries_res {
        Ok(entries) => {
            let mut seen = std::collections::HashSet::new();
            for entry in &entries {
                let path = entry.path().to_string();
                if let Some(backup_key) = extract_backup_key(&path, &job.name, cloud_folder_name) {
                    if seen.insert(backup_key.clone()) {
                        if let Some(dt) = parse_date_from_name(&backup_key, &job.name, tz_setting, cloud_folder_name) {
                            backups.push((backup_key, dt));
                        }
                    }
                }
            }
        }
        Err(e) => {
            let _ = tx.send(format!("Aviso: Falha ao listar backups em '{}': {}", list_path, e));
            // Tentar com "/" apenas como último fallback se list_path falhar (compat legada)
            if !cloud_folder_name.is_empty() {
                if let Ok(entries) = op.list("/").await {
                    let mut seen = std::collections::HashSet::new();
                    for entry in &entries {
                        let path = entry.path().to_string();
                        if let Some(backup_key) = extract_backup_key(&path, &job.name, cloud_folder_name) {
                            if seen.insert(backup_key.clone()) {
                                if let Some(dt) = parse_date_from_name(&backup_key, &job.name, tz_setting, cloud_folder_name) {
                                    backups.push((backup_key, dt));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let _ = tx.send(format!("Retenção nuvem: {} backups únicos identificados", backups.len()));
    Ok((backups, Some(op), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_date_from_name_root_no_folder() {
        let dt = parse_date_from_name("MeuJob_20260114_153000", "MeuJob", "UTC", "");
        assert!(dt.is_some());
        let dt = dt.unwrap();
        assert_eq!(dt.to_string(), "2026-01-14 15:30:00 UTC");
    }

    #[test]
    fn parse_date_from_name_with_cloud_folder_prefix() {
        let dt = parse_date_from_name("BahckupManager/MeuJob_20260114_153000", "MeuJob", "UTC", "BahckupManager");
        assert!(dt.is_some());
    }

    #[test]
    fn parse_date_from_name_strips_zip_extension() {
        let dt = parse_date_from_name("MeuJob_20260114_153000.zip", "MeuJob", "UTC", "");
        assert!(dt.is_some());
    }

    #[test]
    fn parse_date_from_name_wrong_job_name_returns_none() {
        let dt = parse_date_from_name("OutroJob_20260114_153000", "MeuJob", "UTC", "");
        assert!(dt.is_none());
    }

    #[test]
    fn parse_date_from_name_malformed_timestamp_returns_none() {
        let dt = parse_date_from_name("MeuJob_naoehdata", "MeuJob", "UTC", "");
        assert!(dt.is_none());
    }

    #[test]
    fn parse_date_from_name_local_timezone_roundtrip() {
        // Interpretado como horário Local e convertido de volta para UTC não deve panicar
        let dt = parse_date_from_name("MeuJob_20260114_153000", "MeuJob", "Local", "");
        assert!(dt.is_some());
    }

    #[test]
    fn parse_date_from_name_named_timezone() {
        let dt = parse_date_from_name("MeuJob_20260114_153000", "MeuJob", "America/Sao_Paulo", "");
        assert!(dt.is_some());
        // America/Sao_Paulo é UTC-3, então 15:30 local == 18:30 UTC
        assert_eq!(dt.unwrap().to_string(), "2026-01-14 18:30:00 UTC");
    }

    #[test]
    fn extract_backup_key_root_no_folder() {
        let key = extract_backup_key("MeuJob_20260114_153000/arquivo.txt", "MeuJob", "");
        assert_eq!(key, Some("MeuJob_20260114_153000".to_string()));
    }

    #[test]
    fn extract_backup_key_root_no_folder_flat_zip() {
        let key = extract_backup_key("MeuJob_20260114_153000.zip", "MeuJob", "");
        assert_eq!(key, Some("MeuJob_20260114_153000.zip".to_string()));
    }

    #[test]
    fn extract_backup_key_wrong_prefix_returns_none() {
        let key = extract_backup_key("OutroJob_20260114_153000/arquivo.txt", "MeuJob", "");
        assert_eq!(key, None);
    }

    #[test]
    fn extract_backup_key_with_cloud_folder() {
        let key = extract_backup_key("BahckupManager/MeuJob_20260114_153000/arquivo.txt", "MeuJob", "BahckupManager");
        assert_eq!(key, Some("BahckupManager/MeuJob_20260114_153000".to_string()));
    }

    #[test]
    fn extract_backup_key_legacy_root_backup_with_cloud_folder_configured() {
        // Backup antigo, salvo na raiz antes de existir subpasta configurável
        let key = extract_backup_key("MeuJob_20260114_153000/arquivo.txt", "MeuJob", "BahckupManager");
        assert_eq!(key, Some("MeuJob_20260114_153000".to_string()));
    }

    #[test]
    fn extract_backup_key_unrelated_path_with_cloud_folder_returns_none() {
        let key = extract_backup_key("OutraPasta/arquivo.txt", "MeuJob", "BahckupManager");
        assert_eq!(key, None);
    }

    #[test]
    fn extract_backup_key_direct_file_inside_cloud_folder() {
        let key = extract_backup_key("BahckupManager/MeuJob_20260114_153000.zip", "MeuJob", "BahckupManager");
        assert_eq!(key, Some("BahckupManager/MeuJob_20260114_153000.zip".to_string()));
    }
}

pub async fn delete_cloud_backup(
    _cloud: &CloudSettings,
    name: &str,
    op_opt: Option<&opendal::Operator>,
    sftp_opt: Option<&SftpSession>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) {
    let _ = tx.send(format!("Removendo backup remoto antigo: {}", name));
    
    if let Some(sftp) = sftp_opt {
        super::sftp::sftp_remove_recursive(sftp, name.to_string()).await;
        let _ = tx.send(format!("✅ Removido (SFTP): {}", name));
    } else if let Some(op) = op_opt {
        let path_with_slash = if name.ends_with('/') || name.contains('.') {
            name.to_string()
        } else {
            format!("{}/", name)
        };
        
        // B: remove_all() foi depreciado no opendal 0.58 em favor de delete_with(...).recursive(true).
        match op.delete_with(&path_with_slash).recursive(true).await {
            Ok(_) => {
                let _ = tx.send(format!("✓ Removido com sucesso (delete_with recursive): {}", name));
            }
            Err(e) => {
                let _ = tx.send(format!("Aviso: delete_with recursivo falhou para {}: {}. Tentando deleção manual recursiva...", name, e));
                super::opendal::opendal_remove_recursive(op, name.to_string()).await;
                let _ = tx.send(format!("✓ Removido com sucesso (fallback recursivo): {}", name));
            }
        }
    }
}
