use std::path::Path;
use opendal::{services::{S3, Gdrive}, Operator};
use crate::models::{CloudProvider, CloudSettings, JobStatus};
use crate::backup::context::UploadContext;
use super::{cloud_path, ProgressReader};

/// Cria o operador OpenDAL do perfil, já com repetição automática para erros temporários.
/// Sem isso, um único 500/429 do provedor (o Google Drive devolve 500 "Unknown Error" de vez
/// em quando) derrubava o envio ou a restauração inteira.
pub async fn setup_opendal(cloud: &CloudSettings) -> Result<Operator, String> {
    let op = build_operator(cloud).await?;
    Ok(op.layer(
        opendal::layers::RetryLayer::new()
            .with_jitter()
            .with_max_times(5),
    ))
}

async fn build_operator(cloud: &CloudSettings) -> Result<Operator, String> {
    match cloud.provider {
        CloudProvider::S3 => {
            let builder = S3::default()
                .bucket(&cloud.bucket)
                .region(&cloud.region)
                .endpoint(&cloud.endpoint)
                .access_key_id(&cloud.access_key)
                .secret_access_key(&cloud.secret_key);
            Ok(Operator::new(builder).map_err(|e| e.to_string())?)
        }
        CloudProvider::GoogleDrive => {
            let builder = Gdrive::default()
                .root("/")
                .client_id(&cloud.access_key)
                .client_secret(&cloud.secret_key)
                .refresh_token(&cloud.refresh_token);
            Ok(Operator::new(builder).map_err(|e| e.to_string())?)
        }
        CloudProvider::Ftp => {
            let ftp_endpoint = if cloud.port > 0 {
                format!("ftp://{}:{}", cloud.host, cloud.port)
            } else {
                format!("ftp://{}", cloud.host)
            };
            let (mut session, root) = super::ftp::connect(cloud, false).await?;
            let _ = session.quit().await;
            let builder = opendal::services::Ftp::default()
                .root(&root)
                .endpoint(&ftp_endpoint)
                .user(&cloud.access_key)
                .password(&cloud.secret_key);
            Ok(Operator::new(builder).map_err(|e| e.to_string())?)
        }
        _ => Err(format!("Provedor não suportado via OpenDAL: {}", cloud.provider.display())),
    }
}

/// S3 takes at most 10,000 parts per file, so big files need bigger parts.
fn chunk_size(file_size: u64) -> usize {
    file_size.div_ceil(9_000).max(8 * 1024 * 1024) as usize
}

pub async fn stream_blocks(
    cloud: &CloudSettings,
    mut block_rx: tokio::sync::mpsc::Receiver<(String, Vec<u8>)>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    msg_progress: String,
    cloud_folder_name: &str,
) -> Result<(), String> {
    let op = setup_opendal(cloud).await?;
    let mut count = 0;
    while let Some((hash, data)) = block_rx.recv().await {
        let remote_path = cloud_path(cloud_folder_name, &format!("blocks/{}", hash));
        op.write(&remote_path, data).await.map_err(|e| format!("Erro S3 write: {}", e))?;
        count += 1;
        if count % 50 == 0 {
            let msg = msg_progress.replace("{}", &count.to_string()).replacen("{}", "?", 1);
            let _ = tx.send(msg);
        }
    }
    Ok(())
}

pub async fn upload(
    cloud: &CloudSettings,
    local_path: &Path,
    backup_name: &str,
    is_zip: bool,
    ctx: &UploadContext<'_>
) -> Result<u32, String> {
    let tx = ctx.tx;
    let locale = ctx.locale;
    let cloud_folder_name = ctx.cloud_folder;
    let job_id = ctx.job_id;
    
    let op = setup_opendal(cloud).await?;
    // Google Drive: arquivos grandes vão em pedaços (ver gdrive.rs); criado sob demanda.
    let mut gdrive_uploader: Option<super::gdrive::ResumableUploader> = None;
    // Arquivos que não puderam ser enviados; devolvidos para o job virar "PARTIAL".
    let mut failures: u32 = 0;

    if is_zip {
        let _ = tx.send(locale.msg_cloud_uploading_zip.replace("{}", backup_name));
        let local_file = tokio::fs::File::open(local_path).await.map_err(|e| e.to_string())?;
        let total_size = local_file.metadata().await.map_err(|e| e.to_string())?.len();
        let remote_path = cloud_path(cloud_folder_name, &format!("{}.zip", backup_name));
        
        let is_oneshot = cloud.provider == CloudProvider::GoogleDrive;
        
        if is_oneshot && total_size > super::gdrive::RESUMABLE_THRESHOLD {
            let uploader = match gdrive_uploader.as_mut() {
                Some(u) => u,
                None => gdrive_uploader.insert(super::gdrive::ResumableUploader::new(cloud, &op)?),
            };
            uploader.upload(local_path, &remote_path, job_id).await.map_err(|e| format!("Erro upload: {}", e))?;
        } else if is_oneshot {
            let data = tokio::fs::read(local_path).await.map_err(|e| e.to_string())?;
            if let Some(id) = job_id {
                JobStatus::write(id, "Enviando arquivo único...", 50.0);
            }
            op.write(&remote_path, data).await.map_err(|e| format!("Erro upload: {}", e))?;
            if let Some(id) = job_id {
                JobStatus::write(id, "Upload concluído", 100.0);
            }
        } else {
            let mut writer = op.writer_with(&remote_path)
                .chunk(chunk_size(total_size))
                .await
                .map_err(|e| format!("Erro no writer: {}", e))?;
            
            let mut reader = ProgressReader {
                inner: local_file,
                job_id: job_id.map(|s| s.to_string()),
                total_size,
                uploaded: 0,
                last_update: std::time::Instant::now(),
            };
            use tokio::io::AsyncReadExt;
            let mut buffer = vec![0; 1024 * 1024];
            loop {
                let n = reader.read(&mut buffer).await.map_err(|e| e.to_string())?;
                if n == 0 { break; }
                writer.write(buffer[..n].to_vec()).await.map_err(|e| format!("Erro chunk: {}", e))?;
            }
            writer.close().await.map_err(|e| format!("Erro ao finalizar upload: {}", e))?;
        }
    } else {
        let _ = tx.send(locale.msg_cloud_uploading.replace("{}", backup_name));
        let files_to_upload = super::arquivos_a_enviar(local_path, ctx);
        
        let total = files_to_upload.len();
        let mut count = 0;
        let mut buffer = vec![0; 1024 * 1024];
        for path in files_to_upload {
            let remote_path = if local_path.is_file() {
                cloud_path(cloud_folder_name, backup_name)
            } else {
                let base = local_path;
                let relative_path = path.strip_prefix(base).unwrap_or(&path);
                let path_str = format!("{}/{}", backup_name, relative_path.to_string_lossy().replace("\\", "/"));
                cloud_path(cloud_folder_name, &path_str)
            };
            
            let is_oneshot = cloud.provider == CloudProvider::GoogleDrive;
            let file_size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
            if is_oneshot && file_size > super::gdrive::RESUMABLE_THRESHOLD {
                let uploader = match gdrive_uploader.as_mut() {
                    Some(u) => u,
                    None => gdrive_uploader.insert(super::gdrive::ResumableUploader::new(cloud, &op)?),
                };
                if let Err(e) = uploader.upload(&path, &remote_path, None).await {
                    let _ = ctx.tx.send(format!("Aviso: Falha ao enviar '{}': {}", remote_path, e));
                    failures += 1;
                    continue;
                }
            } else if is_oneshot {
                let data = match tokio::fs::read(&path).await {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = ctx.tx.send(format!("Aviso: Ignorando arquivo inacessível '{}': {}", path.display(), e));
                        failures += 1;
                        continue;
                    }
                };
                if let Err(e) = op.write(&remote_path, data).await {
                    let _ = ctx.tx.send(format!("Aviso: Falha ao enviar '{}': {}", remote_path, e));
                    failures += 1;
                    continue;
                }
            } else {
                let local_file = match tokio::fs::File::open(&path).await {
                    Ok(f) => f,
                    Err(e) => {
                        let _ = ctx.tx.send(format!("Aviso: Ignorando arquivo inacessível '{}': {}", path.display(), e));
                        failures += 1;
                        continue;
                    }
                };
                let total_size = local_file.metadata().await.map_err(|e| e.to_string())?.len();
                let mut writer = match op.writer_with(&remote_path).chunk(chunk_size(total_size)).await {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = ctx.tx.send(format!("Aviso: Falha ao criar arquivo remoto '{}': {}", remote_path, e));
                        failures += 1;
                        continue;
                    }
                };
                
                let mut reader = ProgressReader {
                    inner: local_file,
                    job_id: None, // Desativa progresso por arquivo (Múltiplos arquivos usa contagem global)
                    total_size,
                    uploaded: 0,
                    last_update: std::time::Instant::now(),
                };
                use tokio::io::AsyncReadExt;
                loop {
                    let n = reader.read(&mut buffer).await.map_err(|e| e.to_string())?;
                    if n == 0 { break; }
                    writer.write(buffer[..n].to_vec()).await.map_err(|e| format!("Erro chunk: {}", e))?;
                }
                writer.close().await.map_err(|e| format!("Erro ao finalizar upload: {}", e))?;
            }
            
            count += 1;
            
            if let Some(id) = job_id {
                let progress = if total > 0 { (count as f64 / total as f64 * 100.0) as f32 } else { 0.0 };
                JobStatus::write(id, "Enviando...", progress);
            }
            
            if count % 100 == 0 || count == total {
                let msg = locale.msg_cloud_upload_progress.replace("{}", &count.to_string()).replacen("{}", &total.to_string(), 1);
                let _ = tx.send(msg);
            }
        }
    }
    
    if failures > 0 {
        let _ = tx.send(format!("⚠ {} arquivo(s) não foram enviados para a nuvem.", failures));
    } else {
        let _ = tx.send(locale.msg_cloud_upload_success.to_string());
    }
    Ok(failures)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_file_size_fits_in_the_s3_part_limit() {
        for size in [0, 1, 78 << 30, 200 << 30, 5u64 << 40] {
            let chunk = super::chunk_size(size) as u64;
            assert!(size.div_ceil(chunk) <= 10_000, "{} bytes", size);
            assert!(chunk <= 5 << 30, "a part cannot pass 5 GiB");
        }
        assert_eq!(super::chunk_size(1 << 30), 8 << 20, "ordinary files keep the 8 MiB part");
    }
}
