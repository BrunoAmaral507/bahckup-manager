pub mod ftp;
pub mod sftp;
pub mod opendal;
pub mod download;
pub mod gdrive;

pub use opendal::setup_opendal;

use std::path::Path;
use crate::models::{CloudSettings, CloudProvider};
use crate::backup::context::UploadContext;

/// Constrói path remoto com ou sem subpasta (S3/FTP).
pub fn cloud_path(folder: &str, rest: &str) -> String {
    if folder.is_empty() { rest.to_string() } else { format!("{}/{}", folder, rest) }
}

/// Lists, reads and deletes remote files the same way for every provider.
pub enum Remote {
    Dal(::opendal::Operator),
    Sftp(russh_sftp::client::SftpSession),
}

impl Remote {
    pub async fn connect(cloud: &CloudSettings) -> Result<Self, String> {
        Ok(match cloud.provider {
            CloudProvider::Sftp => Remote::Sftp(sftp::connect(cloud).await?),
            _ => Remote::Dal(setup_opendal(cloud).await?),
        })
    }

    /// Names of the files directly in `dir`. When listing fails the folder may just not exist
    /// yet, and servers report that in different ways: create it and list again.
    pub async fn list(&self, dir: &str) -> Result<std::collections::HashSet<String>, String> {
        let error = |e: String| format!("Erro ao listar '{}' na nuvem: {}", dir, e);
        let paths: Vec<String> = match self {
            Remote::Dal(op) => {
                let path = format!("{}/", dir);
                let entries = match op.list(&path).await {
                    Ok(entries) => entries,
                    Err(_) => {
                        op.create_dir(&path).await.map_err(|e| error(e.to_string()))?;
                        op.list(&path).await.map_err(|e| error(e.to_string()))?
                    }
                };
                entries.iter().map(|e| e.path().to_string()).collect()
            }
            Remote::Sftp(session) => {
                let path = format!("./{}", dir);
                let entries = match session.read_dir(&path).await {
                    Ok(entries) => entries,
                    Err(_) => {
                        sftp::make_dirs(session, dir).await;
                        session.read_dir(&path).await.map_err(|e| error(e.to_string()))?
                    }
                };
                entries.map(|e| e.file_name()).collect()
            }
        };
        Ok(paths.iter().filter_map(|p| p.rsplit('/').next()).filter(|n| !n.is_empty()).map(str::to_string).collect())
    }

    pub async fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        match self {
            Remote::Dal(op) => op.read(path).await.map(|b| b.to_vec()).map_err(|e| e.to_string()),
            Remote::Sftp(session) => session.read(path).await.map_err(|e| e.to_string()),
        }
    }

    /// Writes a small file, creating its folder if needed.
    pub async fn write(&self, path: &str, data: &[u8]) -> Result<(), String> {
        match self {
            Remote::Dal(op) => op.write(path, data.to_vec()).await.map(|_| ()).map_err(|e| e.to_string()),
            Remote::Sftp(session) => {
                use tokio::io::AsyncWriteExt;
                if let Some((dir, _)) = path.rsplit_once('/') {
                    sftp::make_dirs(session, dir).await;
                }
                let mut file = session.create(path).await.map_err(|e| e.to_string())?;
                file.write_all(data).await.map_err(|e| e.to_string())?;
                file.shutdown().await.map_err(|e| e.to_string())
            }
        }
    }

    pub async fn delete(&self, path: &str) -> Result<(), String> {
        match self {
            Remote::Dal(op) => op.delete(path).await.map_err(|e| e.to_string()),
            Remote::Sftp(session) => session.remove_file(path).await.map_err(|e| e.to_string()),
        }
    }
}

pub struct ProgressReader<R> {
    pub inner: R,
    pub job_id: Option<String>,
    pub total_size: u64,
    pub uploaded: u64,
    pub last_update: std::time::Instant,
}

impl<R: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for ProgressReader<R> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let res = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        if let std::task::Poll::Ready(Ok(())) = &res {
            let after = buf.filled().len();
            let bytes_read = after - before;
            if bytes_read > 0 {
                self.uploaded += bytes_read as u64;
                if self.last_update.elapsed().as_millis() > 500 {
                    if let Some(id) = &self.job_id {
                        let pct = if self.total_size > 0 {
                            (self.uploaded as f32 / self.total_size as f32) * 100.0
                        } else {
                            0.0
                        };
                        crate::models::JobStatus::write(id, "Enviando Nuvem...", pct);
                    }
                    self.last_update = std::time::Instant::now();
                }
            }
        }
        res
    }
}

pub async fn stream_blocks_to_cloud(
    cloud: &CloudSettings,
    block_rx: tokio::sync::mpsc::Receiver<(String, Vec<u8>)>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    msg_connecting: String,
    msg_progress: String,
    _debug_log: bool,
    cloud_folder_name: &str,
) -> Result<(), String> {
    let _ = tx.send(msg_connecting.replace("{}", cloud.provider.display()));

    match cloud.provider {
        CloudProvider::Sftp => {
            sftp::stream_blocks(cloud, block_rx, tx, cloud_folder_name).await
        }
        CloudProvider::Ftp => {
            ftp::stream_blocks(cloud, block_rx, tx, cloud_folder_name).await
        }
        _ => {
            opendal::stream_blocks(cloud, block_rx, tx, msg_progress, cloud_folder_name).await
        }
    }
}

/// Envia um backup para a nuvem.
///
/// Devolve **quantos arquivos não puderam ser enviados**. Ao enviar uma pasta, uma falha
/// num arquivo não derruba os demais; antes esse arquivo virava só um aviso no log e a
/// função terminava `Ok(())`, então o job era registrado como "SUCCESS" mesmo com a cópia
/// remota incompleta. Quem chama soma esse número em `partial_failures`.
#[allow(clippy::too_many_arguments)]
/// Os arquivos que um envio de pasta deve mandar: a lista que o backup já montou
/// (`ctx.only`, que respeita as exclusões) ou, na falta dela, a pasta inteira.
pub fn arquivos_a_enviar(local_path: &Path, ctx: &UploadContext<'_>) -> Vec<std::path::PathBuf> {
    if local_path.is_file() {
        return vec![local_path.to_path_buf()];
    }
    if let Some(only) = ctx.only {
        return only.iter().map(|rel| local_path.join(rel)).collect();
    }
    let mut out = Vec::new();
    let mut dirs = vec![local_path.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    out.push(path);
                }
            }
        }
    }
    out
}

pub async fn upload_to_cloud(
    cloud: &CloudSettings,
    local_path: &Path,
    backup_name: &str,
    is_zip: bool,
    ctx: &UploadContext<'_>
) -> Result<u32, String> {
    let _ = ctx.tx.send(ctx.locale.msg_cloud_connecting.replace("{}", cloud.provider.display()));
    
    match cloud.provider {
        CloudProvider::Sftp => {
            sftp::upload(cloud, local_path, backup_name, is_zip, ctx).await
        }
        CloudProvider::Ftp => {
            ftp::upload(cloud, local_path, backup_name, is_zip, ctx).await
        }
        _ => {
            opendal::upload(cloud, local_path, backup_name, is_zip, ctx).await
        }
    }
}
