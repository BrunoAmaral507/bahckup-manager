use std::path::Path;
use suppaftp::tokio::AsyncFtpStream;
use crate::models::{CloudSettings, JobStatus};
use crate::backup::context::UploadContext;
use super::{cloud_path, ProgressReader};

pub async fn log_ftp(msg: &str, debug_log: bool) {
    if !debug_log { return; }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::system::get_data_dir().join("bahman_debug.log")) {
        use std::io::Write;
        let _ = writeln!(f, "[{}] {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), msg);
    }
}

/// O suppaftp abre a sessão em ASCII e, desde a 13, converte LF em CRLF no envio: sem
/// `TYPE I` todo zip e todo bloco chegavam corrompidos ao servidor.
async fn modo_binario(ftp_stream: &mut AsyncFtpStream) -> Result<(), String> {
    ftp_stream.transfer_type(suppaftp::types::FileType::Binary).await
        .map_err(|e| format!("FTP: o servidor recusou o modo binário (TYPE I): {}", e))
}

pub async fn stream_blocks(
    cloud: &CloudSettings,
    mut block_rx: tokio::sync::mpsc::Receiver<(String, Vec<u8>)>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder_name: &str,
) -> Result<(), String> {
    let port = if cloud.port > 0 { cloud.port } else { 21 };
    let addr = format!("{}:{}", cloud.host, port);
    let mut ftp_stream = AsyncFtpStream::connect(addr).await.map_err(|e| format!("FTP connect falhou: {}", e))?;
    ftp_stream.login(&cloud.access_key, &cloud.secret_key).await.map_err(|e| format!("FTP login falhou: {}", e))?;
    modo_binario(&mut ftp_stream).await?;
    
    let initial_dir = ftp_stream.pwd().await.unwrap_or_else(|_| String::from("/"));
    let mut base_dir = if initial_dir == "/" { String::new() } else { initial_dir.clone() };
    if !cloud_folder_name.is_empty() {
        base_dir.push('/');
        base_dir.push_str(cloud_folder_name);
        let _ = ftp_stream.mkdir(&base_dir).await;
    }
    base_dir.push_str("/blocks");
    let _ = ftp_stream.mkdir(&base_dir).await;

    let mut count = 0;
    while let Some((hash, data)) = block_rx.recv().await {
        let remote_path = format!("{}/{}", base_dir, hash);
        let mut reader = &data[..];
        ftp_stream.put_file(&remote_path, &mut reader).await.map_err(|e| format!("FTP put_file falhou: {}", e))?;
        count += 1;
        if count % 50 == 0 {
            let _ = tx.send(format!("Enviados {} blocos para a nuvem...", count));
        }
    }
    let _ = ftp_stream.quit().await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn upload(
    cloud: &CloudSettings,
    local_path: &Path,
    backup_name: &str,
    is_zip: bool,
    ctx: &UploadContext<'_>
) -> Result<u32, String> {
    let tx = ctx.tx;
    let locale = ctx.locale;
    let job_id = ctx.job_id;
    let cloud_folder_name = ctx.cloud_folder;
    let debug_log = ctx.debug_log;
    
    // Arquivos que não puderam ser enviados; devolvidos para o job virar "PARTIAL".
    let mut failures: u32 = 0;

    log_ftp(&format!("Iniciando upload FTP para {}", cloud.host), debug_log).await;
    let port = if cloud.port > 0 { cloud.port } else { 21 };
    let addr = format!("{}:{}", cloud.host, port);
    
    let mut ftp_stream = match AsyncFtpStream::connect(addr).await {
        Ok(stream) => stream,
        Err(e) => {
            let err = format!("FTP connect falhou: {}", e);
            log_ftp(&err, debug_log).await;
            return Err(err);
        }
    };
    log_ftp("Conexão bem sucedida. Tentando login...", debug_log).await;
    match ftp_stream.login(&cloud.access_key, &cloud.secret_key).await {
        Ok(_) => {}
        Err(e) => {
            let err = format!("FTP login falhou: {}", e);
            log_ftp(&err, debug_log).await;
            return Err(err);
        }
    }
    if let Err(e) = modo_binario(&mut ftp_stream).await {
        log_ftp(&e, debug_log).await;
        return Err(e);
    }

    // Obter o diretório inicial
    let mut initial_dir = match ftp_stream.pwd().await {
        Ok(d) => {
            log_ftp(&format!("PWD inicial obtido com sucesso: {}", d), debug_log).await;
            d
        },
        Err(e) => {
            log_ftp(&format!("Erro ao obter PWD inicial, usando '/': {}", e), debug_log).await;
            String::from("/")
        },
    };

    // Auto-detect para CX Explorer e servidores Android
    if initial_dir == "/" {
        if ftp_stream.cwd("/device").await.is_ok() {
            initial_dir = String::from("/device");
            log_ftp("Auto-detect CX Explorer: initial_dir ajustado para /device", debug_log).await;
        } else if ftp_stream.cwd("/sdcard").await.is_ok() {
            initial_dir = String::from("/sdcard");
            log_ftp("Auto-detect: initial_dir ajustado para /sdcard", debug_log).await;
        }
        let _ = ftp_stream.cwd(&initial_dir).await;
    }

    if is_zip {
        log_ftp(&format!("Iniciando upload do arquivo zip: {}.zip", backup_name), debug_log).await;
        let _ = tx.send(locale.msg_cloud_uploading_zip.replace("{}", backup_name));
        let local_file = tokio::fs::File::open(local_path).await.map_err(|e| e.to_string())?;
        let total_size = local_file.metadata().await.map_err(|e| e.to_string())?.len();
        
        // H: o `MKD` do FTP não cria níveis intermediários. Este mkdir único do caminho
        // inteiro falhava para qualquer pasta aninhada ("Backups/Servidor"), o erro era
        // ignorado e o `put_file` seguinte morria com "550 No such file or directory".
        // O envio de pasta, logo abaixo, já caminhava componente a componente — a mesma
        // regra estava aplicada de dois jeitos no mesmo arquivo.
        for parte in cloud_folder_name.split('/').filter(|p| !p.is_empty() && *p != ".") {
            if ftp_stream.cwd(parte).await.is_err() {
                let _ = ftp_stream.mkdir(parte).await;
                if let Err(e) = ftp_stream.cwd(parte).await {
                    let err = format!("FTP: não foi possível criar a pasta remota '{}': {}", parte, e);
                    log_ftp(&err, debug_log).await;
                    return Err(err);
                }
            }
        }

        // Relativo: já estamos dentro da pasta de destino.
        let remote_zip = format!("{}.zip", backup_name);
        log_ftp(&format!("Iniciando put_file para {}", remote_zip), debug_log).await;
        let mut reader = ProgressReader {
            inner: local_file,
            job_id: job_id.map(|s| s.to_string()),
            total_size,
            uploaded: 0,
            last_update: std::time::Instant::now(),
        };
        match ftp_stream.put_file(&remote_zip, &mut reader).await {
            Ok(_) => {}
            Err(e) => {
                let err = format!("FTP put_file zip falhou: {}", e);
                log_ftp(&err, debug_log).await;
                return Err(err);
            }
        }
        log_ftp("Upload do zip finalizado com sucesso.", debug_log).await;
    } else {
        let _ = tx.send(locale.msg_cloud_uploading.replace("{}", backup_name));
        let files_to_upload = super::arquivos_a_enviar(local_path, ctx);

        let total = files_to_upload.len();
        let mut count = 0;
        let mut created_dirs = std::collections::HashSet::new();
        for path in files_to_upload {
            let remote_path = if local_path.is_file() {
                cloud_path(cloud_folder_name, backup_name)
            } else {
                let base = local_path;
                let relative_path = path.strip_prefix(base).unwrap_or(&path);
                let path_str = format!("{}/{}", backup_name, relative_path.to_string_lossy().replace("\\", "/"));
                cloud_path(cloud_folder_name, &path_str)
            };

            log_ftp(&format!("Iniciando upload de: {} -> {}", path.display(), remote_path), debug_log).await;

            if let Err(e) = ftp_stream.cwd(&initial_dir).await {
                log_ftp(&format!("Erro ao retornar ao initial_dir '{}': {}", initial_dir, e), debug_log).await;
            }
            
            let parent = std::path::Path::new(&remote_path).parent().unwrap_or(std::path::Path::new(""));
            let parent_str = parent.to_string_lossy().replace("\\", "/");
            if !parent_str.is_empty() && parent_str != "." {
                let parts: Vec<&str> = parent_str.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
                let is_created = created_dirs.contains(&parent_str);
                
                for part in parts {
                    if is_created {
                        let _ = ftp_stream.cwd(part).await;
                    } else {
                        if ftp_stream.cwd(part).await.is_err() {
                            let _ = ftp_stream.mkdir(part).await;
                            if let Err(e) = ftp_stream.cwd(part).await {
                                log_ftp(&format!("Erro crítico ao navegar para '{}': {}", part, e), debug_log).await;
                            }
                        }
                    }
                }
                
                if !is_created {
                    created_dirs.insert(parent_str.clone());
                }
            }
            
            let file_name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            
            let local_file = match tokio::fs::File::open(&path).await {
                Ok(f) => f,
                Err(e) => {
                    log_ftp(&format!("Aviso: Ignorando arquivo inacessível '{}': {}", path.display(), e), ctx.debug_log).await;
                    let _ = tx.send(format!("Aviso: Ignorando arquivo inacessível '{}': {}", path.display(), e));
                    failures += 1;
                    continue;
                }
            };
            let total_size = local_file.metadata().await.map_err(|e| e.to_string())?.len();
            
            let mut reader = ProgressReader {
                inner: local_file,
                // Pasta: o progresso é a contagem de arquivos, logo abaixo. O de cada arquivo
                // começava em 0% e fazia a barra voltar a zero a cada arquivo grande.
                job_id: None,
                total_size,
                uploaded: 0,
                last_update: std::time::Instant::now(),
            };
            
            log_ftp(&format!("Gravando arquivo: {}", file_name), ctx.debug_log).await;
            if let Err(e) = ftp_stream.put_file(&file_name, &mut reader).await {
                log_ftp(&format!("Aviso: Falha ao fazer upload de '{}': {}", file_name, e), ctx.debug_log).await;
                let _ = tx.send(format!("Aviso: Falha ao enviar '{}': {}", file_name, e));
                failures += 1;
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
    
    let _ = ftp_stream.quit().await;
    if failures > 0 {
        let _ = tx.send(format!("⚠ {} arquivo(s) não foram enviados para a nuvem.", failures));
    } else {
        let _ = tx.send(locale.msg_cloud_upload_success.to_string());
    }
    Ok(failures)
}
