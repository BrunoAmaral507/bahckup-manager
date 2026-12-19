use std::fs;
use std::path::Path;
use std::collections::HashSet;
use crate::backup::deduplication::BlockManifest;
use crate::models::{CloudSettings, CloudProvider};

/// O Garbage Collector percorre todos os manifests ativos no destino
/// e remove os blocos físicos que não estão mais sendo referenciados.
/// Se `cloud` for fornecido, também remove os blocos órfãos na nuvem.
pub async fn run_garbage_collector(
    base_dest: &Path,
    cloud: Option<&CloudSettings>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder: &str,
) -> Result<(), String> {
    let _ = tx.send("Iniciando Garbage Collector (Limpeza de blocos órfãos)...".to_string());

    // H: um backup em andamento grava blocos que ainda não estão em manifesto nenhum. Sem
    // esta trava, com `max_concurrent_backups > 1` e destino compartilhado (o padrão), o
    // GC de um job apagava os blocos recém-gravados de outro e deixava aquele backup
    // impossível de restaurar. Se não conseguir a trava, só adia: o GC roda ao fim de
    // todo backup deduplicado, então a limpeza acontece na próxima oportunidade.
    let Some(_gc_guard) = crate::backup::utils::try_lock_blocks_exclusive(base_dest) else {
        let _ = tx.send("GC adiado: outro backup está gravando blocos agora.".to_string());
        return Ok(());
    };

    let blocks_dir = base_dest.join("blocks");
    // No envio direto não existe `blocks/` local, mas os blocos remotos ainda precisam de
    // limpeza (guiada pelo cloud_index.json); sem nuvem e sem pasta não há o que fazer.
    let cloud_enabled = cloud.is_some_and(|c| c.enabled);
    if !blocks_dir.exists() && !cloud_enabled {
        return Ok(());
    }

    // 1. Mapear todos os hashes de blocos que ainda são úteis
    let mut active_hashes = HashSet::new();
    let mut manifest_count = 0;

    if let Ok(entries) = fs::read_dir(base_dest) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
                let name = path.file_name().unwrap().to_string_lossy();
                if name.ends_with(".manifest.json") {
                    if let Ok(content) = fs::read_to_string(&path) {
                        if let Ok(manifest) = serde_json::from_str::<BlockManifest>(&content) {
                            manifest_count += 1;
                            for file in manifest.files.values() {
                                for hash in &file.blocks {
                                    active_hashes.insert(hash.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if manifest_count == 0 {
        let _ = tx.send("Nenhum manifest encontrado. GC ignorado para evitar deleção acidental.".to_string());
        return Ok(());
    }

    let _ = tx.send(format!("GC: Encontrados {} manifests ativos com {} blocos únicos referenciados.", manifest_count, active_hashes.len()));

    // 2. Varredura e deleção de blocos órfãos (local)
    let mut deleted_count = 0;
    let mut deleted_size: u64 = 0;
    let mut orphan_hashes: Vec<String> = Vec::new();

    if let Ok(entries) = fs::read_dir(&blocks_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let hash = path.file_name().unwrap().to_string_lossy().to_string();
                if !active_hashes.contains(&hash) {
                    if let Ok(meta) = path.metadata() {
                        deleted_size += meta.len();
                    }
                    // `.part` é bloco temporário abandonado por um backup interrompido:
                    // apagar localmente, mas nunca procurar na nuvem (nunca foi enviado).
                    let is_temp = hash.ends_with(".part");
                    if fs::remove_file(&path).is_ok() {
                        deleted_count += 1;
                        if !is_temp {
                            orphan_hashes.push(hash);
                        }
                    }
                }
            }
        }
    }

    if deleted_count > 0 {
        let _ = tx.send(format!("GC Local: {} blocos órfãos removidos ({} bytes liberados).", deleted_count, deleted_size));
    } else {
        let _ = tx.send("GC: Nenhum bloco órfão encontrado.".to_string());
    }

    // 3. Deleção na nuvem (se configurada e se houve blocos órfãos)
    if let Some(cloud_cfg) = cloud {
        if cloud_cfg.enabled {
            let scope = crate::backup::utils::cloud_scope_key(cloud_cfg, cloud_folder);
            let mut cloud_index = crate::backup::cloud_index::CloudIndex::load(base_dest);
            let mut remote_orphans: HashSet<String> = orphan_hashes.iter().cloned().collect();

            for hash in cloud_index.get_uploaded_blocks(&scope) {
                if !active_hashes.contains(&hash) {
                    remote_orphans.insert(hash);
                }
            }

            if !remote_orphans.is_empty() {
                let remote_orphans_vec: Vec<String> = remote_orphans.into_iter().collect();
                let _ = tx.send(format!(
                    "GC Nuvem: Removendo {} blocos órfãos via {:?}...",
                    remote_orphans_vec.len(),
                    cloud_cfg.provider,
                ));

                let cloud_result = delete_orphan_blocks_cloud(cloud_cfg, &remote_orphans_vec, tx, cloud_folder).await;

                match cloud_result {
                    Ok(cloud_deleted) => {
                        let _ = tx.send(format!(
                            "GC Nuvem: {} blocos removidos com sucesso.",
                            cloud_deleted,
                        ));
                        // Atualizar o cloud_index removendo os blocos deletados
                        for hash in remote_orphans_vec {
                            cloud_index.remove_block(&scope, &hash);
                        }
                        let _ = cloud_index.save(base_dest);
                    }
                    Err(e) => {
                        let _ = tx.send(format!(
                            "⚠ GC Nuvem: Falha parcial ao limpar blocos remotos: {}",
                            e,
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use crate::backup::deduplication::{BlockManifest, FileBlocks};

    fn write_manifest(base: &Path, backup_name: &str, files: BTreeMap<String, FileBlocks>) {
        let manifest = BlockManifest { files, cloud: None };
        let json = serde_json::to_string_pretty(&manifest).unwrap();
        fs::write(base.join(format!("{}.manifest.json", backup_name)), json).unwrap();
    }

    fn make_block(base: &Path, hash: &str) {
        fs::create_dir_all(base.join("blocks")).unwrap();
        fs::write(base.join("blocks").join(hash), b"conteudo fake do bloco").unwrap();
    }

    #[tokio::test]
    async fn gc_removes_blocks_not_referenced_by_any_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();

        make_block(base, "hash_referenciado");
        make_block(base, "hash_orfao");

        let mut files = BTreeMap::new();
        files.insert("arquivo.txt".to_string(), FileBlocks {
            size: 10,
            modified: 0,
            blocks: vec!["hash_referenciado".to_string()],
        });
        write_manifest(base, "TestJob_20260101_120000", files);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let result = run_garbage_collector(base, None, &tx, "").await;
        while rx.try_recv().is_ok() {}

        assert!(result.is_ok());
        assert!(base.join("blocks").join("hash_referenciado").exists(), "bloco referenciado nao deve ser apagado");
        assert!(!base.join("blocks").join("hash_orfao").exists(), "bloco orfao deve ser removido");
    }

    #[tokio::test]
    async fn gc_with_no_manifests_deletes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();

        make_block(base, "hash_qualquer");

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let result = run_garbage_collector(base, None, &tx, "").await;
        while rx.try_recv().is_ok() {}

        assert!(result.is_ok());
        assert!(
            base.join("blocks").join("hash_qualquer").exists(),
            "sem manifests, o GC deve abortar para evitar deleção acidental em massa"
        );
    }

    #[tokio::test]
    async fn gc_without_blocks_dir_is_a_noop() {
        let temp = tempfile::tempdir().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let result = run_garbage_collector(temp.path(), None, &tx, "").await;
        while rx.try_recv().is_ok() {}
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn gc_does_nothing_while_another_backup_is_writing_blocks() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();

        // Um bloco órfão que o GC apagaria se pudesse rodar.
        make_block(base, "hash_orfao");
        let mut files = BTreeMap::new();
        files.insert("a.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec!["outro".to_string()] });
        write_manifest(base, "TestJob_20260101_120000", files);

        // Simula o backup concorrente segurando a trava compartilhada.
        let _em_andamento = crate::backup::utils::lock_blocks_shared(base).expect("trava compartilhada");

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let result = run_garbage_collector(base, None, &tx, "").await;
        let mut adiado = false;
        while let Ok(msg) = rx.try_recv() {
            if msg.contains("GC adiado") {
                adiado = true;
            }
        }

        assert!(result.is_ok());
        assert!(adiado, "o GC deveria ter avisado que adiou");
        assert!(
            base.join("blocks").join("hash_orfao").exists(),
            "o GC nao pode apagar blocos enquanto outro backup esta gravando"
        );
    }

    #[tokio::test]
    async fn gc_keeps_blocks_referenced_across_multiple_manifests() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();

        make_block(base, "bloco_compartilhado");
        make_block(base, "bloco_so_do_antigo");

        let mut files_new = BTreeMap::new();
        files_new.insert("a.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec!["bloco_compartilhado".to_string()] });
        write_manifest(base, "TestJob_20260102_120000", files_new);

        let mut files_old = BTreeMap::new();
        files_old.insert("b.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec!["bloco_compartilhado".to_string(), "bloco_so_do_antigo".to_string()] });
        write_manifest(base, "TestJob_20260101_120000", files_old);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let result = run_garbage_collector(base, None, &tx, "").await;
        while rx.try_recv().is_ok() {}

        assert!(result.is_ok());
        assert!(base.join("blocks").join("bloco_compartilhado").exists());
        assert!(base.join("blocks").join("bloco_so_do_antigo").exists(), "bloco ainda referenciado por um manifest antigo nao deve ser apagado");
    }
}

/// Deleta blocos órfãos na nuvem via opendal (S3/FTP) ou russh (SFTP).
/// Retorna a quantidade de blocos efetivamente deletados remotamente.
async fn delete_orphan_blocks_cloud(
    cloud: &CloudSettings,
    orphan_hashes: &[String],
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder: &str,
) -> Result<usize, String> {
    match cloud.provider {
        CloudProvider::S3 | CloudProvider::GoogleDrive => delete_blocks_opendal(cloud, orphan_hashes, tx, cloud_folder).await,
        CloudProvider::Ftp => delete_blocks_ftp(cloud, orphan_hashes, tx, cloud_folder).await,
        CloudProvider::Sftp => delete_blocks_sftp(cloud, orphan_hashes, tx, cloud_folder).await,
    }
}

/// Deleção via OpenDAL (S3, GDrive)
async fn delete_blocks_opendal(
    cloud: &CloudSettings,
    orphan_hashes: &[String],
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder: &str,
) -> Result<usize, String> {
    let op = crate::backup::cloud::setup_opendal(cloud)?;

    let mut deleted = 0;
    for (i, hash) in orphan_hashes.iter().enumerate() {
        // H5: Usar cloud_folder no path remoto
        let remote_path = if cloud_folder.is_empty() {
            format!("blocks/{}", hash)
        } else {
            format!("{}/blocks/{}", cloud_folder, hash)
        };
        match op.delete(&remote_path).await {
            Ok(_) => deleted += 1,
            Err(e) => {
                // 404/NotFound é OK (idempotente), outros erros são logados
                let err_str = e.to_string();
                if !err_str.contains("NotFound") && !err_str.contains("404") {
                    let _ = tx.send(format!("GC S3: Erro ao deletar {}: {}", hash, err_str));
                }
            }
        }
        if (i + 1) % 100 == 0 {
            let _ = tx.send(format!("GC S3: {}/{} blocos processados...", i + 1, orphan_hashes.len()));
        }
    }

    Ok(deleted)
}

/// Deleção via FTP usando opendal
async fn delete_blocks_ftp(
    cloud: &CloudSettings,
    orphan_hashes: &[String],
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder: &str,
) -> Result<usize, String> {
    let op = crate::backup::cloud::setup_opendal(cloud)
        .map_err(|e| format!("GC FTP: Erro ao criar operador: {}", e))?;

    let mut deleted = 0;
    for (i, hash) in orphan_hashes.iter().enumerate() {
        let remote_path = if cloud_folder.is_empty() {
            format!("blocks/{}", hash)
        } else {
            format!("{}/blocks/{}", cloud_folder, hash)
        };
        match op.delete(&remote_path).await {
            Ok(_) => deleted += 1,
            Err(e) => {
                let err_str = e.to_string();
                if !err_str.contains("NotFound") && !err_str.contains("404") {
                    let _ = tx.send(format!("GC FTP: Erro ao deletar {}: {}", hash, err_str));
                }
            }
        }
        if (i + 1) % 100 == 0 {
            let _ = tx.send(format!("GC FTP: {}/{} blocos processados...", i + 1, orphan_hashes.len()));
        }
    }

    Ok(deleted)
}

/// Deleção via SFTP usando russh
async fn delete_blocks_sftp(
    cloud: &CloudSettings,
    orphan_hashes: &[String],
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    cloud_folder: &str,
) -> Result<usize, String> {
    use std::sync::Arc;
    use russh::client;
    use russh_sftp::client::SftpSession;

    let config = Arc::new(client::Config::default());
    let sh = crate::backup::cloud::SftpClientHandler { host: cloud.host.clone() };
    let endpoint = if cloud.port > 0 {
        format!("{}:{}", cloud.host, cloud.port)
    } else {
        format!("{}:22", cloud.host)
    };

    let connect_future = client::connect(config, endpoint, sh);
    let mut session = match tokio::time::timeout(std::time::Duration::from_secs(30), connect_future).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Err(format!("GC SFTP: Erro de conexão: {}", e)),
        Err(_) => return Err("GC SFTP: Timeout ao conectar (30s)".to_string()),
    };

    let auth_res = session
        .authenticate_password(&cloud.access_key, &cloud.secret_key)
        .await
        .map_err(|e| format!("GC SFTP: Erro de autenticação: {}", e))?;

    // B: authenticate_password agora retorna AuthResult (não mais bool direto).
    if !auth_res.success() {
        return Err("GC SFTP: Falha na autenticação".to_string());
    }

    let channel = session
        .channel_open_session()
        .await
        .map_err(|e| format!("GC SFTP: Erro ao abrir canal: {}", e))?;

    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| format!("GC SFTP: Erro ao iniciar subsistema: {}", e))?;

    let sftp = SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| format!("GC SFTP: Erro ao criar sessão SFTP: {}", e))?;

    let mut deleted = 0;
    for (i, hash) in orphan_hashes.iter().enumerate() {
        let remote_path = if cloud_folder.is_empty() {
            format!("blocks/{}", hash)
        } else {
            format!("{}/blocks/{}", cloud_folder, hash)
        };
        match sftp.remove_file(&remote_path).await {
            Ok(_) => deleted += 1,
            Err(e) => {
                let err_str = e.to_string();
                // Arquivo já não existe é OK (idempotente)
                if !err_str.contains("No such file") && !err_str.contains("not found") {
                    let _ = tx.send(format!("GC SFTP: Erro ao deletar {}: {}", hash, err_str));
                }
            }
        }
        if (i + 1) % 100 == 0 {
            let _ = tx.send(format!("GC SFTP: {}/{} blocos processados...", i + 1, orphan_hashes.len()));
        }
    }

    Ok(deleted)
}
