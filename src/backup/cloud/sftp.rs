use std::path::Path;
use std::sync::Arc;
use russh::client;
use russh_sftp::client::SftpSession;
use russh::keys::{PublicKeyOrCertificate, HashAlg};
use crate::models::{CloudSettings, JobStatus};
use crate::backup::context::UploadContext;
use super::ProgressReader;

pub fn sftp_path(folder: &str, rest: &str) -> String {
    if folder.is_empty() { format!("./{}", rest) } else { format!("./{}/{}", folder, rest) }
}

pub struct SftpClientHandler {
    pub host: String,
}

// B: russh 0.60 usa "return position impl trait" nativo na trait Handler (não mais
// async_trait) — não anotar com #[async_trait::async_trait] aqui, senão a assinatura
// não bate com a da trait (erro de lifetime).
impl client::Handler for SftpClientHandler {
    type Error = russh::Error;
    async fn check_server_key(&mut self, server_public_key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        // B: fingerprint() agora exige o algoritmo de hash e devolve um tipo
        // `Fingerprint` (não mais String direto) — SHA-256 é o padrão de fato do
        // OpenSSH para fingerprints de host key.
        let fingerprint = server_public_key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let hosts_path = crate::system::get_data_dir().join("known_hosts.json");
        
        let mut hosts: std::collections::HashMap<String, String> = if hosts_path.exists() {
            if let Ok(data) = std::fs::read_to_string(&hosts_path) {
                serde_json::from_str(&data).unwrap_or_default()
            } else {
                std::collections::HashMap::new()
            }
        } else {
            std::collections::HashMap::new()
        };

        if let Some(known_fingerprint) = hosts.get(&self.host) {
            if known_fingerprint == &fingerprint {
                Ok(true)
            } else {
                Ok(false)
            }
        } else {
            hosts.insert(self.host.clone(), fingerprint.clone());
            if let Ok(json) = serde_json::to_string_pretty(&hosts) {
                let _ = std::fs::write(&hosts_path, json);
            }
            Ok(true)
        }
    }
}

pub async fn stream_blocks(
    cloud: &CloudSettings,
    mut block_rx: tokio::sync::mpsc::Receiver<(String, Vec<u8>)>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder_name: &str,
) -> Result<(), String> {
    let config = Arc::new(client::Config::default());
    let sh = SftpClientHandler { host: cloud.host.clone() };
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
    
    // Criar diretório blocks
    // H: nível a nível — um `create_dir` do caminho inteiro não cria os intermediários.
    let mut base_dir = String::from(".");
    for part in cloud_folder_name.split('/').filter(|p| !p.is_empty() && *p != ".") {
        base_dir.push('/');
        base_dir.push_str(part);
        let _ = sftp.create_dir(&base_dir).await;
    }
    base_dir.push_str("/blocks");
    let _ = sftp.create_dir(&base_dir).await;

    let mut count = 0;
    while let Some((hash, data)) = block_rx.recv().await {
        let remote_path = format!("{}/{}", base_dir, hash);
        let mut file = sftp.create(&remote_path).await.map_err(|e| format!("Erro no SFTP create: {}", e))?;
        let mut reader = &data[..];
        tokio::io::copy(&mut reader, &mut file).await.map_err(|e| format!("Erro no SFTP write: {}", e))?;
        // H: sem fechar, as escritas em voo do último bloco se perdiam na queda da sessão.
        {
            use tokio::io::AsyncWriteExt;
            file.shutdown().await.map_err(|e| format!("Erro ao fechar o bloco remoto: {}", e))?;
        }
        count += 1;
        if count % 50 == 0 {
            let _ = tx.send(format!("Enviados {} blocos para a nuvem...", count));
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
    // Arquivos que não puderam ser enviados; devolvidos para o job virar "PARTIAL".
    let mut failures: u32 = 0;
    let _ = tx.send(locale.msg_cloud_sftp_init.to_string());
    
    let config = Arc::new(client::Config::default());
    let sh = SftpClientHandler { host: cloud.host.clone() };
    let endpoint = if cloud.port > 0 { format!("{}:{}", cloud.host, cloud.port) } else { format!("{}:22", cloud.host) };
    
    let connect_future = client::connect(config, endpoint, sh);
    let mut session = match tokio::time::timeout(std::time::Duration::from_secs(30), connect_future).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Err(format!("Falha na conexão SFTP: {}", e)),
        Err(_) => return Err("Timeout ao conectar ao servidor SFTP (30s)".to_string()),
    };
    
    let auth_res = session.authenticate_password(&cloud.access_key, &cloud.secret_key).await.map_err(|e| e.to_string())?;
    // B: authenticate_password agora retorna AuthResult (não mais bool direto).
    if !auth_res.success() {
        return Err("Falha na autenticação SFTP".to_string());
    }
    
    let channel = session.channel_open_session().await.map_err(|e| e.to_string())?;
    channel.request_subsystem(true, "sftp").await.map_err(|e| e.to_string())?;
    let sftp = SftpSession::new(channel.into_stream()).await.map_err(|e| e.to_string())?;

    if is_zip {
        let _ = tx.send(locale.msg_cloud_uploading_zip.replace("{}", backup_name));
        let local_file = tokio::fs::File::open(local_path).await.map_err(|e| e.to_string())?;
        let total_size = local_file.metadata().await.map_err(|e| e.to_string())?.len();
        let remote_path = sftp_path(cloud_folder_name, &format!("{}.zip", backup_name));
        
        // H: um `create_dir` do caminho inteiro não cria os níveis intermediários, então
        // qualquer pasta remota aninhada ("Backups/Servidor") fazia o `create` abaixo
        // falhar com "No such file". O envio de pasta, logo adiante, já monta componente
        // a componente — a mesma regra estava escrita de dois jeitos no mesmo arquivo.
        let mut current = String::from(".");
        for part in cloud_folder_name.split('/').filter(|p| !p.is_empty() && *p != ".") {
            current.push('/');
            current.push_str(part);
            let _ = sftp.create_dir(&current).await;
        }
        
        let mut file = sftp.create(&remote_path).await.map_err(|e| format!("Erro sftp.create_zip: {}", e))?;
        
        let mut reader = ProgressReader {
            inner: local_file,
            job_id: job_id.map(|s| s.to_string()),
            total_size,
            uploaded: 0,
            last_update: std::time::Instant::now(),
        };
        use tokio::io::AsyncReadExt;
        use tokio::io::AsyncWriteExt;
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            let n = reader.read(&mut buffer).await.map_err(|e| format!("Erro read: {}", e))?;
            if n == 0 { break; }
            file.write_all(&buffer[..n]).await.map_err(|e| format!("Erro sftp write: {}", e))?;
        }
        // H: sem fechar, as últimas escritas em voo se perdem quando a sessão cai. Arquivo
        // pequeno chegava inteiro por acaso; arquivo grande chegava truncado, e o zip
        // remoto abria com "Could not find central directory end".
        file.shutdown().await.map_err(|e| format!("Erro ao fechar o arquivo remoto: {}", e))?;
    } else {
        let _ = tx.send(locale.msg_cloud_uploading.replace("{}", backup_name));
        let files_to_upload = super::arquivos_a_enviar(local_path, ctx);
        
        let total = files_to_upload.len();
        let mut count = 0;
        let mut created_dirs = std::collections::HashSet::new();
        let mut buffer = vec![0; 1024 * 1024];
        for path in files_to_upload {
            let remote_path = if local_path.is_file() {
                sftp_path(cloud_folder_name, backup_name)
            } else {
                let base = local_path;
                let relative_path = path.strip_prefix(base).unwrap_or(&path);
                let path_str = format!("{}/{}", backup_name, relative_path.to_string_lossy().replace("\\", "/"));
                sftp_path(cloud_folder_name, &path_str)
            };
            let local_file = match tokio::fs::File::open(&path).await {
                Ok(f) => f,
                Err(e) => {
                    let _ = ctx.tx.send(format!("Aviso: Ignorando arquivo inacessível '{}': {}", path.display(), e));
                    failures += 1;
                    continue;
                }
            };
            
            let parent = Path::new(&remote_path).parent().unwrap_or(Path::new(""));
            let parent_str = parent.to_string_lossy().replace("\\", "/");
            if !parent_str.is_empty() && parent_str != "." && !created_dirs.contains(&parent_str) {
                let parts: Vec<&str> = parent_str.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
                let mut current = String::from(".");
                for part in parts {
                    current.push('/');
                    current.push_str(part);
                    let _ = sftp.create_dir(&current).await;
                }
                created_dirs.insert(parent_str.clone());
            }
            
            let mut file = sftp.create(&remote_path).await.map_err(|e| format!("Erro sftp open: {}", e))?;
            
            let total_size = local_file.metadata().await.map_err(|e| e.to_string())?.len();
            
            let mut reader = ProgressReader {
                inner: local_file,
                job_id: None, // Usa progresso global
                total_size,
                uploaded: 0,
                last_update: std::time::Instant::now(),
            };
            use tokio::io::AsyncReadExt;
            use tokio::io::AsyncWriteExt;
            loop {
                let n = reader.read(&mut buffer).await.map_err(|e| e.to_string())?;
                if n == 0 { break; }
                file.write_all(&buffer[..n]).await.map_err(|e| format!("Erro sftp write: {}", e))?;
            }
            file.shutdown().await.map_err(|e| format!("Erro ao fechar o arquivo remoto: {}", e))?;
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
