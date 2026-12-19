use crate::models::{JobConfig, CloudSettings, GlobalSettings};
use suppaftp::tokio::AsyncFtpStream;
use super::parse_date_from_name;

fn ftp_remove_recursive<'a>(
    ftp_stream: &'a mut AsyncFtpStream,
    path: String,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        let items = match ftp_stream.nlst(Some(&path)).await {
            Ok(list) => list,
            Err(_) => return,
        };
        for item in items {
            let basename = item.split(['/', '\\']).next_back().unwrap_or(&item);
            if basename == "." || basename == ".." { continue; }
            let item_path = if item.contains('/') || item.contains('\\') {
                item.clone()
            } else {
                format!("{}/{}", path, item)
            };
            if item_path == path { continue; } // Previne loop infinito (M7)
            if ftp_stream.rm(&item_path).await.is_err() {
                ftp_remove_recursive(ftp_stream, item_path).await;
            }
        }
        // H: esta função também recebe caminhos de arquivo (o manifesto do deduplicado,
        // por exemplo). Nesse caso o `nlst` devolve o próprio arquivo, o laço o ignora
        // pelo guarda de laço infinito e o `rmdir` falha — nada era apagado, sem erro
        // nenhum. A versão SFTP (`sftp_remove_recursive`) já cai para remoção de arquivo;
        // esta faltava.
        if ftp_stream.rmdir(&path).await.is_err() {
            let _ = ftp_stream.rm(&path).await;
        }
    })
}

pub async fn apply_ftp_retention(
    job: &JobConfig,
    cloud: &CloudSettings,
    global_settings: &GlobalSettings,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder_name: &str,
) {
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

    let _ = tx.send("Iniciando retenção FTP...".to_string());
    
    let port = if cloud.port > 0 { cloud.port } else { 21 };
    let addr = format!("{}:{}", cloud.host, port);
    
    let mut ftp_stream = match AsyncFtpStream::connect(addr).await {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(format!("Erro ao conectar FTP para retenção: {}", e));
            return;
        }
    };
    
    if let Err(e) = ftp_stream.login(&cloud.access_key, &cloud.secret_key).await {
        let _ = tx.send(format!("Erro no login FTP para retenção: {}", e));
        return;
    }

    // Obter o diretório inicial e ajustar se necessário (alinhado com o upload)
    let mut initial_dir = match ftp_stream.pwd().await {
        Ok(d) => d,
        Err(_) => String::from("/"),
    };
    if initial_dir == "/" {
        if ftp_stream.cwd("/device").await.is_ok() {
            initial_dir = String::from("/device");
        } else if ftp_stream.cwd("/sdcard").await.is_ok() {
            initial_dir = String::from("/sdcard");
        }
        let _ = ftp_stream.cwd(&initial_dir).await;
    }

    let mut abs_dir = if initial_dir == "/" { String::new() } else { initial_dir.clone() };
    if !cloud_folder_name.is_empty() {
        if !abs_dir.is_empty() && !abs_dir.ends_with('/') {
            abs_dir.push('/');
        }
        abs_dir.push_str(cloud_folder_name);
    }
    
    let list_dir = if abs_dir.is_empty() { ".".to_string() } else { abs_dir.clone() };
    
    let entries = match ftp_stream.nlst(Some(&list_dir)).await {
        Ok(list) => list,
        Err(e) => {
            let _ = tx.send(format!("Aviso: Falha ao listar FTP: {}", e));
            return;
        }
    };
    
    let mut backups = Vec::new();
    let prefix = format!("{}_", job.name);
    
    for entry in entries {
        let name = entry.split(['/', '\\']).next_back().unwrap_or(&entry).to_string();
        if name.starts_with(&prefix) {
            if let Some(dt) = parse_date_from_name(&name, &job.name, &global_settings.timezone, "") {
                let full_path = if abs_dir.is_empty() {
                    name
                } else {
                    format!("{}/{}", abs_dir, name)
                };
                backups.push((full_path, dt));
            }
        }
    }
    
    if backups.is_empty() { return; }

    match mode {
        crate::models::RetentionMode::Simple => {
            let mut sorted = backups.clone();
            sorted.sort_by_key(|a| a.1); // Antigo -> Novo
            let excedente = if sorted.len() > limit as usize { sorted.len() - limit as usize } else { 0 };
            
            if excedente > 0 {
                let _ = tx.send(format!("Aplicando retenção simples FTP (limite {}). Total: {}", limit, sorted.len()));
                let to_delete: Vec<_> = sorted.into_iter().take(excedente).map(|(name, _)| name).collect();
                for name in to_delete {
                    let _ = tx.send(format!("Removendo backup FTP antigo: {}", name));
                    // Arquivo ou pasta: `ftp_remove_recursive` trata os dois. A regra
                    // antiga ("termina em .zip" = arquivo) deixava o manifesto do
                    // deduplicado para trás.
                    ftp_remove_recursive(&mut ftp_stream, name.clone()).await;
                }
            }
        },
        crate::models::RetentionMode::GFS => {
            let _ = tx.send(format!("Aplicando retenção GFS FTP. Total: {}", backups.len()));

            // M: algoritmo centralizado (era copiado 3x: aqui, retenção local e nuvem).
            let to_keep = super::compute_gfs_keep_set(&backups, gfs, &global_settings.timezone);

            for (name, _) in backups {
                if !to_keep.contains(&name) {
                    let _ = tx.send(format!("Removendo backup FTP antigo (GFS): {}", name));
                    ftp_remove_recursive(&mut ftp_stream, name.clone()).await;
                }
            }
        }
    }
}
