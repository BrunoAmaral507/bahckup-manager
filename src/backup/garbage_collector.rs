use std::fs;
use std::path::Path;
use std::collections::HashSet;
use crate::backup::deduplication::BlockManifest;
use crate::models::CloudSettings;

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
    let (active_hashes, local_manifests) = match local_active_hashes(base_dest) {
        Ok(found) => found,
        Err(e) => {
            let msg = format!("GC cancelado, nenhum bloco foi apagado: {}", e);
            let _ = tx.send(msg.clone());
            return Err(msg);
        }
    };

    if local_manifests.is_empty() {
        let _ = tx.send("Nenhum manifest encontrado. GC ignorado para evitar deleção acidental.".to_string());
        return Ok(());
    }

    let _ = tx.send(format!("GC: Encontrados {} manifests ativos com {} blocos únicos referenciados.", local_manifests.len(), active_hashes.len()));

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
                let _ = tx.send(format!(
                    "GC Nuvem: verificando {} blocos órfãos via {:?}...",
                    remote_orphans.len(),
                    cloud_cfg.provider,
                ));
                match delete_remote_orphans(cloud_cfg, cloud_folder, &mut remote_orphans, &local_manifests, tx).await {
                    Ok(deleted) => {
                        let _ = tx.send(format!("GC Nuvem: {} blocos removidos com sucesso.", deleted.len()));
                        for hash in deleted {
                            cloud_index.remove_block(&scope, &hash);
                        }
                        let _ = cloud_index.save(base_dest);
                    }
                    Err(e) => {
                        let _ = tx.send(format!("⚠ GC Nuvem cancelado, nenhum bloco remoto foi apagado: {}", e));
                    }
                }
            }
        }
    }

    Ok(())
}

/// Blocks used by the manifests in `base_dest`, and the names of those manifests. Fails if any
/// of them cannot be read: its blocks would look like orphans and be deleted.
fn local_active_hashes(base_dest: &Path) -> Result<(HashSet<String>, HashSet<String>), String> {
    let mut hashes = HashSet::new();
    let mut names = HashSet::new();
    for entry in fs::read_dir(base_dest).map_err(|e| format!("{:?}: {}", base_dest, e))? {
        let path = entry.map_err(|e| format!("{:?}: {}", base_dest, e))?.path();
        if !path.to_string_lossy().ends_with(".manifest.json") {
            continue;
        }
        let content = fs::read(&path).map_err(|e| format!("{:?}: {}", path, e))?;
        add_manifest_hashes(&content, &mut hashes).map_err(|e| format!("{:?}: {}", path, e))?;
        names.extend(path.file_name().map(|n| n.to_string_lossy().to_string()));
    }
    Ok((hashes, names))
}

/// Deletes the remote `orphans` and returns the ones deleted. The remote folder may also hold
/// backups of another PC or destination, so blocks used by its other manifests are kept, and
/// nothing is deleted if one of them cannot be read or while another backup is being sent.
///
/// shortcut: a computer still on 1.0.1 leaves no marker while it sends; gone once all update.
async fn delete_remote_orphans(
    cloud: &CloudSettings,
    folder: &str,
    orphans: &mut HashSet<String>,
    local_manifests: &HashSet<String>,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<Vec<String>, String> {
    use crate::backup::cloud::{cloud_path, Remote};
    let is_manifest = |name: &String| name.ends_with(".manifest.json");
    let sending = |names: &HashSet<String>| {
        let now = chrono::Utc::now().naive_utc();
        names.iter().any(|name| crate::backup::deduplication::is_upload_marker(name, now))
    };
    let remote = Remote::connect(cloud).await?;
    let known = remote.list(folder).await?;
    let mut in_use = HashSet::new();
    if !sending(&known) {
        for name in known.iter().filter(|name| is_manifest(name) && !local_manifests.contains(*name)) {
            let content = remote.read(&cloud_path(folder, name)).await.map_err(|e| format!("{}: {}", name, e))?;
            add_manifest_hashes(&content, &mut in_use).map_err(|e| format!("{}: {}", name, e))?;
        }
    }
    orphans.retain(|hash| !in_use.contains(hash));

    let stored = remote.list(&cloud_path(folder, "blocks")).await?;
    let mut deleted = Vec::new();
    for (i, hash) in orphans.iter().enumerate() {
        // Again right before deleting, and from time to time: a backup may have started, or
        // started and finished, since the manifests were read.
        if i % 50 == 0 {
            let names = remote.list(folder).await?;
            if sending(&names) || names.iter().any(|name| is_manifest(name) && !known.contains(name)) {
                let _ = tx.send("GC Nuvem adiado: outro backup está usando a mesma pasta da nuvem.".to_string());
                break;
            }
        }
        if stored.contains(hash) {
            if let Err(e) = remote.delete(&cloud_path(folder, &format!("blocks/{}", hash))).await {
                let _ = tx.send(format!("GC Nuvem: Erro ao deletar {}: {}", hash, e));
                continue;
            }
        }
        deleted.push(hash.clone());
    }
    Ok(deleted)
}

fn add_manifest_hashes(content: &[u8], hashes: &mut HashSet<String>) -> Result<(), String> {
    let manifest: BlockManifest = serde_json::from_slice(content).map_err(|e| e.to_string())?;
    hashes.extend(manifest.files.into_values().flat_map(|f| f.blocks));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn gc_deletes_nothing_when_one_manifest_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        make_block(base, "usado");
        make_block(base, "so_do_ilegivel");
        for i in 1..5 {
            let mut files = BTreeMap::new();
            files.insert("a.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec!["usado".to_string()] });
            write_manifest(base, &format!("TestJob_2026010{}_120000", i), files);
        }
        fs::write(base.join("TestJob_20260105_120000.manifest.json"), b"{ cortado").unwrap();

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(run_garbage_collector(base, None, &tx, "").await.is_err());
        assert!(base.join("blocks").join("so_do_ilegivel").exists());
    }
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
