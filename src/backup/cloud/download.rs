use std::path::Path;
use std::sync::Arc;
use crate::models::{CloudSettings, CloudProvider};
use russh::client;
use russh_sftp::client::SftpSession;
use tokio::io::AsyncWriteExt;
use tokio_util::compat::FuturesAsyncReadCompatExt;

pub async fn download_from_cloud(
    cloud: &CloudSettings,
    remote_path: &str,
    local_dest: &Path,
    is_zip: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    let _ = tx.send(format!("Baixando do remote: {} para {:?}", remote_path, local_dest));
    
    if is_zip {
        match cloud.provider {
            CloudProvider::Sftp => download_file_sftp(cloud, remote_path, local_dest).await,
            _ => download_file_opendal(cloud, remote_path, local_dest).await,
        }
    } else {
        match cloud.provider {
            CloudProvider::Sftp => {
                let config = Arc::new(client::Config::default());
                let sh = super::sftp::SftpClientHandler { host: cloud.host.clone() };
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
                
                tokio::fs::create_dir_all(local_dest).await.map_err(|e| e.to_string())?;
                download_folder_sftp(&sftp, remote_path.to_string(), local_dest).await
            }
            _ => {
                let op = super::opendal::setup_opendal(cloud)?;
                tokio::fs::create_dir_all(local_dest).await.map_err(|e| e.to_string())?;
                download_folder_opendal(&op, remote_path, local_dest).await
            }
        }
    }
}

/// Quantas vezes tentar baixar o mesmo bloco antes de desistir dele.
const TENTATIVAS_POR_BLOCO: u32 = 3;

/// Repete `f` ate dar certo ou acabarem as tentativas, esperando um pouco mais a cada
/// vez. Separado para poder ser testado sem um servidor que falhe de proposito.
async fn com_novas_tentativas<T, F, Fut>(tentativas: u32, mut f: F) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut ultimo = String::new();
    for tentativa in 1..=tentativas.max(1) {
        match f().await {
            Ok(v) => return Ok(v),
            Err(e) => {
                ultimo = e;
                if tentativa < tentativas {
                    tokio::time::sleep(std::time::Duration::from_millis(300 * tentativa as u64)).await;
                }
            }
        }
    }
    Err(ultimo)
}

/// Baixa os blocos `hashes` de `<pasta>/blocks/<hash>` para `dest_dir`, com o mesmo layout
/// usado no envio. Falha de um bloco não interrompe os demais: devolve os que falharam
/// (a restauração então os reporta como "Bloco ausente").
pub async fn download_blocks(
    cloud: &CloudSettings,
    cloud_folder: &str,
    hashes: &[String],
    dest_dir: &Path,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<Vec<String>, String> {
    tokio::fs::create_dir_all(dest_dir).await.map_err(|e| e.to_string())?;
    let _ = tx.send(format!("Baixando {} bloco(s) da nuvem...", hashes.len()));

    let op = match cloud.provider {
        CloudProvider::Sftp => None,
        _ => Some(super::opendal::setup_opendal(cloud)?),
    };

    let mut failed = Vec::new();
    for (i, hash) in hashes.iter().enumerate() {
        let local = dest_dir.join(hash);
        // H: uma falha de rede em UM bloco deixava a restauracao incompleta sem nenhuma
        // nova tentativa — e no SFTP cada bloco abre uma sessao SSH nova, entao basta um
        // handshake tropecar. Medido: "2 de 8 arquivo(s) nao puderam ser restaurados"
        // numa rodada, e tudo certo na seguinte.
        let result = com_novas_tentativas(TENTATIVAS_POR_BLOCO, || async {
            match &op {
                Some(op) => {
                    let remote = super::cloud_path(cloud_folder, &format!("blocks/{}", hash));
                    op.read(&remote).await
                        .map_err(|e| e.to_string())
                        .map(|buf| buf.to_vec())
                }
                None => {
                    let remote = super::sftp::sftp_path(cloud_folder, &format!("blocks/{}", hash));
                    download_file_sftp(cloud, &remote, &local).await.map(|_| Vec::new())
                }
            }
        })
        .await;
        match result {
            Ok(data) => {
                if op.is_some() {
                    if let Err(e) = tokio::fs::write(&local, data).await {
                        let _ = tx.send(format!("⚠ Falha ao gravar bloco {}: {}", hash, e));
                        failed.push(hash.clone());
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(format!("⚠ Falha ao baixar bloco {}: {}", hash, e));
                failed.push(hash.clone());
            }
        }
        if (i + 1) % 50 == 0 {
            let _ = tx.send(format!("Blocos baixados: {}/{}", i + 1, hashes.len()));
        }
    }
    Ok(failed)
}

async fn download_file_opendal(
    cloud: &CloudSettings,
    remote_path: &str,
    local_dest: &Path,
) -> Result<(), String> {
    let op = super::opendal::setup_opendal(cloud)?;
    copiar_para_disco(&op, remote_path, local_dest).await
}

/// Baixa `remote_path` para `local_dest` em streaming. O tamanho vem antes: pedir o
/// intervalo `0-` de um arquivo vazio faz o Google Drive responder 416, e a restauração
/// inteira falhava por causa de um arquivo de 0 bytes.
async fn copiar_para_disco(op: &opendal::Operator, remote_path: &str, local_dest: &Path) -> Result<(), String> {
    let tamanho = op.stat(remote_path).await
        .map_err(|e| format!("Erro ao consultar {}: {}", remote_path, e))?
        .content_length();
    let mut local_file = tokio::fs::File::create(local_dest).await.map_err(|e| e.to_string())?;
    if tamanho > 0 {
        let reader = op.reader(remote_path).await.map_err(|e| format!("Erro reader para {}: {}", remote_path, e))?;
        let futures_reader = reader.into_futures_async_read(0..tamanho).await.map_err(|e| format!("Erro OpenDAL async read: {}", e))?;
        let mut compat_reader = futures_reader.compat();
        tokio::io::copy(&mut compat_reader, &mut local_file).await.map_err(|e| format!("Erro ao salvar arquivo local: {}", e))?;
    }
    local_file.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn download_file_sftp(
    cloud: &CloudSettings,
    remote_path: &str,
    local_dest: &Path,
) -> Result<(), String> {
    let config = Arc::new(client::Config::default());
    let sh = super::sftp::SftpClientHandler { host: cloud.host.clone() };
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
    
    let mut file = sftp.open(remote_path).await.map_err(|e| format!("Erro SFTP open: {}", e))?;
    let mut local_file = tokio::fs::File::create(local_dest).await.map_err(|e| e.to_string())?;
    
    tokio::io::copy(&mut file, &mut local_file).await.map_err(|e| format!("Erro ao copiar arquivo SFTP: {}", e))?;
    // H: o `File` do tokio tem buffer interno; sem flush o fim do arquivo podia ficar de
    // fora. As versões OpenDAL logo acima já faziam isso; as SFTP, não.
    local_file.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn download_folder_opendal(
    op: &opendal::Operator,
    remote_dir: &str,
    local_dest: &Path,
) -> Result<(), String> {
    let mut dirs_to_process = vec![remote_dir.to_string()];
    let mut visited: std::collections::HashSet<String> = std::collections::HashSet::new();

    while let Some(current_remote_dir) = dirs_to_process.pop() {
        let dir_with_slash = if current_remote_dir.ends_with('/') {
            current_remote_dir.clone()
        } else {
            format!("{}/", current_remote_dir)
        };

        // H: a listagem do OpenDAL inclui a própria pasta como entrada quando ela existe
        // como objeto no servidor — é sempre o caso no Google Drive. Sem esta guarda ela
        // volta para a pilha, o `pop()` a devolve e o laço relista e rebaixa os mesmos
        // arquivos para sempre: uma restauração de pasta do Drive nunca terminava e ia
        // enchendo o disco. No S3 não aparecia porque lá a listagem não devolve o prefixo.
        if !visited.insert(dir_with_slash.clone()) {
            continue;
        }

        let entries = op.list(&dir_with_slash).await.map_err(|e| format!("Erro ao listar pasta na nuvem: {}", e))?;
        for entry in entries {
            let path = entry.path().to_string();
            if path.ends_with('/') {
                dirs_to_process.push(path);
            } else {
                let path_normalized = path.trim_start_matches('/');
                let remote_dir_normalized = remote_dir.trim_start_matches('/').trim_end_matches('/');
                let rel_path = path_normalized.strip_prefix(remote_dir_normalized)
                    .unwrap_or(path_normalized)
                    .trim_start_matches('/');
                
                // H: rel_path vem de uma listagem remota — não confiável. Rejeitar
                // entradas que tentem escapar de local_dest (Zip Slip).
                let local_file_path = match crate::backup::utils::safe_join(local_dest, rel_path) {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                if let Some(parent) = local_file_path.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(|e| e.to_string())?;
                }
                
                copiar_para_disco(op, &path, &local_file_path).await?;
            }
        }
    }
    Ok(())
}

fn download_folder_sftp<'a>(
    sftp: &'a SftpSession,
    remote_dir: String,
    local_dest: &'a Path,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        let entries = sftp.read_dir(&remote_dir).await.map_err(|e| format!("Erro ao listar SFTP: {}", e))?;
        for entry in entries {
            let fname = entry.file_name();
            if fname == "." || fname == ".." { continue; }

            // H: fname vem de uma listagem SFTP remota — não confiável (servidor pode
            // estar comprometido/malicioso). Rejeitar entradas que tentem escapar de
            // local_dest via ".." ou path absoluto embutido no nome (Zip Slip).
            let safe_local_path = match crate::backup::utils::safe_join(local_dest, &fname) {
                Ok(p) => p,
                Err(_) => continue,
            };

            let child_remote_path = if remote_dir.ends_with('/') {
                format!("{}{}", remote_dir, fname)
            } else {
                format!("{}/{}", remote_dir, fname)
            };

            if sftp.read_dir(&child_remote_path).await.is_ok() {
                let child_local_dest = safe_local_path;
                tokio::fs::create_dir_all(&child_local_dest).await.map_err(|e| e.to_string())?;
                download_folder_sftp(sftp, child_remote_path, &child_local_dest).await?;
            } else {
                let local_file_path = safe_local_path;
                if let Some(parent) = local_file_path.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(|e| e.to_string())?;
                }
                
                let mut file = sftp.open(&child_remote_path).await.map_err(|e| format!("Erro SFTP open: {}", e))?;
                let mut local_file = tokio::fs::File::create(&local_file_path).await.map_err(|e| e.to_string())?;
                tokio::io::copy(&mut file, &mut local_file).await.map_err(|e| e.to_string())?;
                local_file.flush().await.map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })
}


#[cfg(test)]
mod tests {
    use std::time::Duration;

    /// Operador em memória com uma pasta que existe como objeto — é assim que o Google
    /// Drive responde, e é o que fazia `download_folder_opendal` girar para sempre.
    async fn operador_com_pasta_real() -> opendal::Operator {
        let op = opendal::Operator::new(opendal::services::Memory::default()).unwrap();
        op.write("raiz/a.txt", "conteudo a".as_bytes()).await.unwrap();
        op.write("raiz/sub/b.txt", "conteudo b".as_bytes()).await.unwrap();
        op.create_dir("raiz/sub/").await.unwrap();
        // Confere a premissa do teste: a listagem devolve a própria pasta.
        let entradas: Vec<String> = op.list("raiz/sub/").await.unwrap().iter().map(|e| e.path().to_string()).collect();
        assert!(entradas.contains(&"raiz/sub/".to_string()), "premissa do teste falhou: {:?}", entradas);
        op
    }

    #[tokio::test]
    async fn baixa_arquivo_vazio_e_arquivo_com_conteudo() {
        let op = opendal::Operator::new(opendal::services::Memory::default()).unwrap();
        op.write("vazio.dat", Vec::<u8>::new()).await.unwrap();
        op.write("cheio.dat", "conteudo".as_bytes()).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (remoto, esperado) in [("vazio.dat", &b""[..]), ("cheio.dat", &b"conteudo"[..])] {
            let local = dir.path().join(remoto);
            super::copiar_para_disco(&op, remoto, &local).await.unwrap();
            assert_eq!(std::fs::read(&local).unwrap(), esperado);
        }
    }

    #[tokio::test]
    async fn baixar_pasta_termina_mesmo_quando_a_listagem_inclui_a_propria_pasta() {
        let op = operador_com_pasta_real().await;
        let destino = tempfile::tempdir().unwrap();

        let r = tokio::time::timeout(
            Duration::from_secs(10),
            super::download_folder_opendal(&op, "raiz", destino.path()),
        )
        .await;

        assert!(r.is_ok(), "download_folder_opendal não terminou: ficou relistando a mesma pasta");
        r.unwrap().expect("download falhou");
        assert_eq!(std::fs::read_to_string(destino.path().join("a.txt")).unwrap(), "conteudo a");
        assert_eq!(std::fs::read_to_string(destino.path().join("sub").join("b.txt")).unwrap(), "conteudo b");
    }

    #[tokio::test]
    async fn apagar_pasta_recursivamente_termina_e_limpa_tudo() {
        let op = operador_com_pasta_real().await;

        let r = tokio::time::timeout(
            Duration::from_secs(10),
            crate::backup::retention::opendal::opendal_remove_recursive(&op, "raiz".to_string()),
        )
        .await;

        assert!(r.is_ok(), "opendal_remove_recursive não terminou: recursão na própria pasta");
        let restante: Vec<String> = op
            .list_with("raiz/").recursive(true).await
            .map(|e| e.iter().map(|x| x.path().to_string()).collect())
            .unwrap_or_default();
        assert!(restante.iter().all(|p| p.ends_with('/')), "sobraram arquivos na nuvem: {:?}", restante);
    }
}


#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test]
    async fn desiste_depois_do_numero_de_tentativas() {
        let vezes = AtomicU32::new(0);
        let r: Result<(), String> = com_novas_tentativas(3, || {
            vezes.fetch_add(1, Ordering::SeqCst);
            async { Err("rede caiu".to_string()) }
        })
        .await;
        assert_eq!(r.unwrap_err(), "rede caiu", "o ultimo erro tem de chegar a quem chamou");
        assert_eq!(vezes.load(Ordering::SeqCst), 3);
    }

    /// O caso que motivou tudo: a primeira tentativa tropeca, a segunda funciona, e a
    /// restauracao sai completa em vez de "2 de 8 arquivos nao puderam ser restaurados".
    #[tokio::test]
    async fn uma_falha_passageira_nao_derruba_o_bloco() {
        let vezes = AtomicU32::new(0);
        let r = com_novas_tentativas(3, || {
            let n = vezes.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 { Err("handshake SSH falhou".to_string()) } else { Ok(vec![7u8]) }
            }
        })
        .await;
        assert_eq!(r.unwrap(), vec![7u8]);
        assert_eq!(vezes.load(Ordering::SeqCst), 2, "tem de parar assim que der certo");
    }

    #[tokio::test]
    async fn quando_da_certo_de_primeira_nao_tenta_de_novo() {
        let vezes = AtomicU32::new(0);
        let r = com_novas_tentativas(3, || {
            vezes.fetch_add(1, Ordering::SeqCst);
            async { Ok(1u8) }
        })
        .await;
        assert_eq!(r.unwrap(), 1);
        assert_eq!(vezes.load(Ordering::SeqCst), 1);
    }
}
