use std::path::Path;
use std::fs::{self, File};
use std::io::Read;
use std::collections::{HashMap, BTreeMap};
use serde::{Serialize, Deserialize};

use crate::models::JobConfig;

#[derive(Serialize, Deserialize)]
pub struct BlockManifest {
    pub files: BTreeMap<String, FileBlocks>,
    /// Onde os blocos também estão na nuvem. A restauração baixa de lá os blocos que não
    /// existem em `blocks/` local (no envio direto, nenhum existe). Ausente em manifestos
    /// antigos e em backups só locais.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<ManifestCloud>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ManifestCloud {
    /// Perfil de nuvem do backup (`None` = perfil global).
    pub profile_id: Option<String>,
    /// Pasta remota; os blocos ficam em `<pasta>/blocks/<hash>`.
    pub folder: String,
}

#[derive(Serialize, Deserialize)]
pub struct FileBlocks {
    pub size: u64,
    pub modified: i64,
    /// Nome de cada bloco: `<sha256>-<variante>` (ver `encryption::variante`), ou só o
    /// sha256 nos backups feitos antes de existir a variante.
    pub blocks: Vec<String>,
}

/// Número de blocos novos gravados antes de executar fsync em lote.
/// Um fsync por bloco (4MB) destruiria a performance.
/// Com batch de 64 blocos (~256MB), obtemos durabilidade razoável
/// sem sacrificar throughput.
const FSYNC_BATCH_SIZE: usize = 64;

/// Resultado de `backup_deduplicated_blocks`: além do tamanho gravado, informa **quais**
/// arquivos não puderam ser lidos por completo. O caller usa isso para registrar o job
/// como "PARTIAL" e para tirar esses arquivos do catálogo — mantê-los lá fazia o backup
/// seguinte concluir "nenhuma alteração" e pular o arquivo para sempre.
pub struct DedupBackupOutcome {
    pub total_bytes: u64,
    pub failed_paths: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub async fn backup_deduplicated_blocks(
    job: &JobConfig,
    base_dest: &Path,
    backup_name: &str,
    encryption_key: Option<&[u8; 32]>,
    enable_compression: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    current_catalog: HashMap<String, crate::backup::utils::FileState>,
    cloud_settings: Option<&crate::models::CloudSettings>,
    cloud_profile_id: Option<&str>,
    locale: &crate::i18n::Locale,
    debug_log: bool,
    cloud_folder_name: &str,
    is_direct_to_cloud: bool,
) -> Result<DedupBackupOutcome, String> {
    use sha2::{Sha256, Digest};

    let blocks_dir = base_dest.join("blocks");
    if is_direct_to_cloud {
        // Manifesto e cloud_index.json continuam locais mesmo no envio direto.
        fs::create_dir_all(base_dest).map_err(|e| e.to_string())?;
    } else {
        fs::create_dir_all(&blocks_dir).map_err(|e| e.to_string())?;
    }

    // Segura a trava compartilhada até o manifesto estar gravado: enquanto ela existir,
    // o garbage collector de outro job rodando em paralelo não apaga estes blocos ainda
    // não referenciados por manifesto nenhum.
    let _blocks_guard = crate::backup::utils::lock_blocks_shared(base_dest);

    let mut manifest = BlockManifest {
        files: BTreeMap::new(),
        cloud: cloud_settings.map(|_| ManifestCloud {
            profile_id: cloud_profile_id.map(str::to_string),
            folder: cloud_folder_name.to_string(),
        }),
    };
    
    let variante = crate::backup::encryption::variante(encryption_key, enable_compression);
    let mut total_backup_size = 0;
    
    let total_bytes: u64 = current_catalog.values().map(|s| s.size).sum();
    let mut processed_bytes = 0u64;

    let chunk_size = 4 * 1024 * 1024; // 4MB chunks
    let mut buffer = vec![0u8; chunk_size];
    
    let total_files = current_catalog.len();
    let mut processed_files = 0;
    
    // M11: blocos novos ficam num arquivo temporário até o fsync em lote; só depois são
    // renomeados para o nome final (ver `flush_pending_blocks`).
    let mut pending_sync: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    // Hashes já gravados neste lote mas ainda sem nome final — sem isso o mesmo bloco
    // seria processado de novo, porque `block_path.exists()` ainda é falso.
    let mut pending_hashes: std::collections::HashSet<String> = std::collections::HashSet::new();

    let cloud_scope = cloud_settings
        .map(|cs| crate::backup::utils::cloud_scope_key(cs, cloud_folder_name))
        .unwrap_or_default();
    let cloud_index = crate::backup::cloud_index::SharedCloudIndex::new(base_dest, &cloud_scope);
    if let Some(cs) = cloud_settings {
        let remote = crate::backup::cloud::Remote::connect(cs).await?;
        // Before looking at the blocks: from here on no other computer deletes any of them.
        start_upload_marker(&remote, cloud_folder_name, &job.name, backup_name).await?;
        cloud_index.keep_only(&remote.list(&crate::backup::cloud::cloud_path(cloud_folder_name, "blocks")).await?);
    }
    let mut block_tx_opt = None;
    let mut upload_handle = None;

    // Com nuvem configurada os blocos novos sobem pelo mesmo canal nos dois modos: no envio
    // direto só existem lá; no staging ficam também em `blocks/`. Antes, no staging, nada
    // subia e o backup terminava "SUCCESS" sem cópia remota.
    match cloud_settings {
        Some(cs) => {
            // Fila curta: no máximo ~32 MB de blocos (4 MB cada) esperando envio na memória.
            let (tx_blocks, rx_blocks) = tokio::sync::mpsc::channel(8);
            block_tx_opt = Some(tx_blocks);
            let cs_clone = cs.clone();
            let msg_conn = locale.msg_cloud_connecting.to_string();
            let msg_prog = locale.msg_cloud_upload_progress.to_string();
            let cloud_folder_clone = cloud_folder_name.to_string();
            let tx_clone = tx.clone();
            upload_handle = Some(tokio::spawn(async move {
                crate::backup::cloud::stream_blocks_to_cloud(
                    &cs_clone, rx_blocks, &tx_clone, msg_conn, msg_prog, debug_log, &cloud_folder_clone
                ).await
            }));
            let _ = tx.send("Iniciando envio de blocos para a nuvem...".to_string());
        }
        None if is_direct_to_cloud => {
            return Err("DirectToCloud ativado, mas nenhum perfil de nuvem resolvido.".to_string());
        }
        None => {}
    }
    
    // Ordenar o catálogo para iteração determinística (M6)
    let mut catalog_sorted: Vec<_> = current_catalog.into_iter().collect();
    catalog_sorted.sort_by(|a, b| a.0.cmp(&b.0));

    // H: registra arquivos que não puderam ser lidos por completo — o caller usa isso para
    // não reportar "SUCCESS" quando parte dos dados ficou de fora do backup, e para não
    // gravar esses arquivos no catálogo como se tivessem sido salvos.
    let mut failed_paths: Vec<String> = Vec::new();

    for (rel_path, state) in catalog_sorted {
        processed_files += 1;
        let mut file_blocks = FileBlocks { size: state.size, modified: state.modified_ms, blocks: Vec::new() };
        // H: só entra no manifesto se o arquivo for lido do início ao fim sem erro —
        // um manifesto com um arquivo truncado é pior que um arquivo ausente, porque a
        // restauração não teria como saber que faltam dados.
        let mut file_read_completely = true;

        let src_file = Path::new(&job.source_path).join(&rel_path);
        let mut f = match File::open(&src_file) {
            Ok(file) => file,
            Err(e) => {
                let _ = tx.send(format!("Aviso: Falha ao abrir {}: {}", rel_path, e));
                failed_paths.push(rel_path);
                continue;
            }
        };

        loop {
            let n = match f.read(&mut buffer) {
                Ok(bytes) => bytes,
                Err(e) => {
                    let _ = tx.send(format!("Aviso: Falha ao ler {}: {}", rel_path, e));
                    file_read_completely = false;
                    break;
                }
            };
            if n == 0 { break; }
            
            // Hash é SEMPRE calculado a partir dos dados originais (antes de comprimir/criptografar)
            // Isso garante que a deduplicação continua funcionando corretamente
            let mut hasher = Sha256::new();
            hasher.update(&buffer[..n]);
            let mut hash = String::with_capacity(64);
            for b in hasher.finalize() {
                use std::fmt::Write;
                let _ = write!(&mut hash, "{:02x}", b);
            }
            let hash = format!("{}-{}", hash, variante);
            
            file_blocks.blocks.push(hash.clone());
            
            processed_bytes += n as u64;
            let progress = if total_bytes > 0 { (processed_bytes as f64 / total_bytes as f64 * 100.0) as f32 } else { 0.0 };
            crate::models::JobStatus::write(&job.job_id, "Deduplicando e Compactando...", progress);

            let block_path = blocks_dir.join(&hash);
            let needs_local = !is_direct_to_cloud
                && !pending_hashes.contains(&hash)
                && !block_path.exists();
            // Um bloco que já existe localmente mas nunca subiu (ex.: nuvem configurada
            // depois) também é enviado — quem diz o que já está lá é o cloud_index.
            let needs_cloud = block_tx_opt.is_some() && !cloud_index.has_block(&hash);
            if needs_local || needs_cloud {
                // Aplicar pipeline: comprimir (opcional) -> criptografar (opcional)
                let processed = crate::backup::encryption::process_block(
                    &buffer[..n],
                    encryption_key,
                    enable_compression,
                )?;
                total_backup_size += processed.len() as u64;

                if needs_local {
                    // H: grava num temporário e só renomeia depois do fsync. Com
                    // `fs::write` direto, uma queda no meio da gravação deixava um bloco
                    // truncado com o nome final — e como os backups seguintes só olhavam
                    // `block_path.exists()`, ele nunca mais era regravado e todo backup
                    // que o referenciasse ficava impossível de restaurar.
                    let temp_path = blocks_dir.join(format!("{}.part", hash));
                    fs::write(&temp_path, &processed).map_err(|e| e.to_string())?;
                    pending_sync.push((temp_path, block_path));
                    pending_hashes.insert(hash.clone());
                    if pending_sync.len() >= FSYNC_BATCH_SIZE {
                        flush_pending_blocks(&mut pending_sync, &mut pending_hashes)?;
                    }
                }

                if needs_cloud {
                    if let Some(ref tx_blocks) = block_tx_opt {
                        if tx_blocks.send((hash.clone(), processed)).await.is_err() {
                            return Err("Conexão com a nuvem perdida ou upload falhou.".to_string());
                        }
                    }
                    cloud_index.add_block(hash.clone());
                }
            }
        }
        
        if file_read_completely {
            manifest.files.insert(rel_path, file_blocks);
        } else {
            failed_paths.push(rel_path);
        }

        if processed_files % 100 == 0 || processed_files == total_files {
            let _ = tx.send(format!("Deduplicação: processando arquivo {}/{}", processed_files, total_files));
        }
    }
    
    // M11: Flush final dos blocos pendentes
    flush_pending_blocks(&mut pending_sync, &mut pending_hashes)?;
    // Finaliza o canal para que o uploader saiba que terminamos
    drop(block_tx_opt);
    {
        if let Some(handle) = upload_handle {
            let _ = tx.send("Aguardando finalização do streaming para a nuvem...".to_string());
            match handle.await {
                Ok(Ok(_)) => {
                    let _ = tx.send("Streaming de blocos concluído.".to_string());
                    let _ = cloud_index.save(); // Salva índice apenas se deu sucesso
                }
                Ok(Err(e)) => return Err(format!("Erro no upload de blocos: {}", e)),
                Err(e) => return Err(format!("Erro na thread de upload: {}", e)),
            }
        }
    }
    
    if manifest.files.is_empty() && !failed_paths.is_empty() {
        return Err(format!("Nenhum dos {} arquivo(s) pôde ser lido", failed_paths.len()));
    }

    let manifest_path = base_dest.join(format!("{}.manifest.json", backup_name));
    let manifest_json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    // A half-written manifest would keep the garbage collector off until someone deletes it.
    let manifest_part = base_dest.join(format!("{}.manifest.part", backup_name));
    fs::write(&manifest_part, &manifest_json).map_err(|e| e.to_string())?;
    
    // M11: fsync no manifesto — é o ponto de commit do backup
    sync_file(&manifest_part)?;
    fs::rename(&manifest_part, &manifest_path).map_err(|e| e.to_string())?;
    
    total_backup_size += fs::metadata(&manifest_path).map(|m| m.len()).unwrap_or(0);

    // O manifesto também sobe: sem ele os blocos remotos não servem para nada se o disco
    // local for perdido.
    if let Some(cs) = cloud_settings {
        let ctx = crate::backup::context::UploadContext {
            job_id: Some(&job.job_id),
            tx,
            locale,
            debug_log,
            cloud_folder: cloud_folder_name,
            only: None,
    };
        let remote_name = format!("{}.manifest.json", backup_name);
        // Sem manifesto na nuvem os blocos remotos não servem para nada: isto precisa
        // mesmo falhar o backup, não virar aviso.
        if crate::backup::cloud::upload_to_cloud(cs, &manifest_path, &remote_name, false, &ctx).await? > 0 {
            return Err("Falha ao enviar o manifesto para a nuvem.".to_string());
        }
        if let Err(e) = finish_upload(cs, cloud_folder_name, backup_name, &manifest, tx).await {
            // Without its blocks this backup restores nothing: it must not count as one.
            let _ = fs::remove_file(&manifest_path);
            return Err(e);
        }
    }

    if !failed_paths.is_empty() {
        let _ = tx.send(format!("⚠ {} arquivo(s) não puderam ser lidos e ficaram de fora deste backup.", failed_paths.len()));
    }

    Ok(DedupBackupOutcome { total_bytes: total_backup_size, failed_paths })
}

/// Name of the file that tells the other computers using the same remote folder that a backup is
/// being sent. Not a dotfile: some FTP servers hide those.
const UPLOAD_MARKER: &str = "_enviando-";

/// Whether `name` is the marker of an upload that may still be running. One older than 30 days
/// was left behind by a computer that is gone.
pub fn is_upload_marker(name: &str, now: chrono::NaiveDateTime) -> bool {
    let Some(backup) = name.strip_prefix(UPLOAD_MARKER) else { return false };
    let date = backup.len().checked_sub(15).and_then(|start| backup.get(start..));
    match date.and_then(|d| chrono::NaiveDateTime::parse_from_str(d, "%Y%m%d_%H%M%S").ok()) {
        Some(date) => (now - date).num_days().abs() <= 30,
        None => true,
    }
}

/// Marks that `backup_name` is being sent and removes what earlier backups of the job left.
async fn start_upload_marker(
    remote: &crate::backup::cloud::Remote,
    folder: &str,
    job_name: &str,
    backup_name: &str,
) -> Result<(), String> {
    use crate::backup::cloud::cloud_path;
    let marker = format!("{}{}", UPLOAD_MARKER, backup_name);
    remote.write(&cloud_path(folder, &marker), backup_name.as_bytes()).await
        .map_err(|e| format!("Erro ao gravar na pasta da nuvem: {}", e))?;
    for name in remote.list(folder).await? {
        let ours = name.strip_prefix(UPLOAD_MARKER).is_some_and(|b| crate::backup::utils::backup_belongs_to_job(b, job_name));
        if ours && name != marker {
            let _ = remote.delete(&cloud_path(folder, &name)).await;
        }
    }
    Ok(())
}

/// Checks that every block of `manifest` is in the cloud, then removes the marker. Another
/// computer may have deleted one it no longer used just as this backup counted on it.
pub async fn finish_upload(
    cloud: &crate::models::CloudSettings,
    folder: &str,
    backup_name: &str,
    manifest: &BlockManifest,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    use crate::backup::cloud::{cloud_path, Remote};
    let checked = async {
        let remote = Remote::connect(cloud).await?;
        let stored = remote.list(&cloud_path(folder, "blocks")).await?;
        Ok::<_, String>((remote, stored))
    };
    let (remote, stored) = match checked.await {
        Ok(found) => found,
        Err(e) => {
            // Everything was sent; only the extra check failed.
            let _ = tx.send(format!("Aviso: não foi possível conferir os blocos na nuvem: {}", e));
            return Ok(());
        }
    };
    let missing = manifest.files.values().flat_map(|f| &f.blocks).filter(|b| !stored.contains(*b)).count();
    if missing > 0 {
        let _ = remote.delete(&cloud_path(folder, &format!("{}.manifest.json", backup_name))).await;
    }
    let _ = remote.delete(&cloud_path(folder, &format!("{}{}", UPLOAD_MARKER, backup_name))).await;
    if missing > 0 {
        return Err(format!("{} bloco(s) sumiram da nuvem durante o envio; o próximo backup envia de novo.", missing));
    }
    Ok(())
}

/// M11: Executa sync_all() em cada bloco pendente e só então o renomeia para o nome final.
/// Agrupar os fsyncs evita o custo de um syscall por bloco (4MB); o rename depois do fsync
/// garante que um bloco com nome definitivo esteja sempre completo em disco.
fn flush_pending_blocks(
    pending: &mut Vec<(std::path::PathBuf, std::path::PathBuf)>,
    pending_hashes: &mut std::collections::HashSet<String>,
) -> Result<(), String> {
    for (temp_path, _) in pending.iter() {
        sync_file(temp_path)?;
    }
    for (temp_path, final_path) in pending.iter() {
        fs::rename(temp_path, final_path)
            .map_err(|e| format!("Erro ao finalizar bloco {:?}: {}", final_path, e))?;
    }
    pending.clear();
    pending_hashes.clear();
    Ok(())
}

/// Abre um arquivo existente e chama sync_all() para forçar flush para disco.
fn sync_file(path: &Path) -> Result<(), String> {
    let file = std::fs::OpenOptions::new().write(true).open(path).map_err(|e| format!("Erro abrindo para fsync: {}", e))?;
    file.sync_all().map_err(|e| format!("Erro no fsync: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_marker_expires_after_30_days() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap().and_hms_opt(12, 0, 0).unwrap();
        assert!(is_upload_marker("_enviando-Fotos_20261222_110000", now));
        assert!(is_upload_marker("_enviando-Fotos_20261125_110000", now));
        assert!(!is_upload_marker("_enviando-Fotos_20261101_110000", now));
        assert!(is_upload_marker("_enviando-sem data", now), "in doubt, nothing is deleted");
        assert!(is_upload_marker("_enviando-ação", now));
        assert!(!is_upload_marker("Fotos_20261222_110000.manifest.json", now));
    }
    use crate::backup::utils::FileState;
    use crate::models::{
        BackupFormat, BackupMode, GFSConfig, JobCloudOption, JobConfig, JobVssOption,
        RetentionMode, ScheduleMode, UploadMode,
    };

    fn make_job(source_path: &str) -> JobConfig {
        JobConfig {
            job_id: "dedup-test-job".to_string(),
            name: "TestJob".to_string(),
            source_path: source_path.to_string(),
            destination_path: String::new(),
            backup_format: BackupFormat::Folder,
            backup_mode: BackupMode::DeduplicatedBlock,
            retention_limit: 0,
            interval_seconds: 3600,
            is_enabled: true,
            enable_notifications: false,
            use_global_interval: true,
            use_global_destination: false,
            use_global_limit: true,
            use_global_cloud_folder: true,
            cloud_folder_name: String::new(),
            cloud_option: JobCloudOption::None,
            use_global_upload_mode: true,
            upload_mode: UploadMode::StagingLocal,
            vss_option: JobVssOption::Global,
            use_global_encryption: true,
            encryption_key: String::new(),
            retention_mode: RetentionMode::Simple,
            gfs_config: GFSConfig { keep_daily: 7, keep_weekly: 4, keep_monthly: 12 },
            use_global_compression: true,
            enable_compression: false,
            last_backup_time: None,
            next_backup_time: None,
            schedule_mode: ScheduleMode::Interval,
            cron_expression: String::new(),
            exclude_rules: String::new(),
            last_verify_time: None,
        }
    }

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>) {
        while rx.try_recv().is_ok() {}
    }

    #[test]
    fn block_manifest_json_roundtrip() {
        let mut files = BTreeMap::new();
        files.insert("a.txt".to_string(), FileBlocks { size: 10, modified: 123, blocks: vec!["h1".to_string(), "h2".to_string()] });
        let manifest = BlockManifest { files, cloud: None };

        let json = serde_json::to_string(&manifest).unwrap();
        let restored: BlockManifest = serde_json::from_str(&json).unwrap();

        assert_eq!(restored.files.len(), 1);
        assert_eq!(restored.files["a.txt"].blocks, vec!["h1".to_string(), "h2".to_string()]);
        assert_eq!(restored.files["a.txt"].size, 10);
    }

    #[tokio::test]
    async fn identical_content_across_files_deduplicates_to_one_block() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();

        // Conteúdo idêntico em dois arquivos diferentes, menor que o chunk de 4MB.
        let payload = b"conteudo identico repetido para forcar dedup";
        fs::write(src.path().join("a.txt"), payload).unwrap();
        fs::write(src.path().join("b.txt"), payload).unwrap();

        let mut catalog = HashMap::new();
        catalog.insert("a.txt".to_string(), FileState { modified_ms: 0, size: payload.len() as u64 });
        catalog.insert("b.txt".to_string(), FileState { modified_ms: 0, size: payload.len() as u64 });

        let job = make_job(src.path().to_str().unwrap());
        let locale = crate::i18n::get_locale(&crate::i18n::Language::PtBr);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let result = backup_deduplicated_blocks(
            &job, dest.path(), "TestJob_20260101_120000", None, false, &tx,
            catalog, None, None, locale, false, "", false,
        ).await;
        drain(&mut rx);

        assert!(result.is_ok(), "erro inesperado: {:?}", result.err());

        let blocks_dir = dest.path().join("blocks");
        let block_files: Vec<_> = fs::read_dir(&blocks_dir).unwrap().flatten().collect();
        assert_eq!(block_files.len(), 1, "conteudo identico deveria gerar apenas 1 bloco fisico no disco");

        let manifest_path = dest.path().join("TestJob_20260101_120000.manifest.json");
        let manifest: BlockManifest = serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        assert_eq!(manifest.files.len(), 2, "o manifesto deve listar os dois arquivos mesmo compartilhando o bloco");
        assert_eq!(manifest.files["a.txt"].blocks, manifest.files["b.txt"].blocks, "ambos devem apontar para o mesmo hash de bloco");
    }

    #[tokio::test]
    async fn missing_file_is_reported_as_failed_and_excluded_from_manifest() {
        // O catálogo afirma que "fantasma.txt" existe (ex: deletado entre o scan e a
        // cópia), mas o arquivo não está mais no disco.
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();

        fs::write(src.path().join("real.txt"), b"conteudo real").unwrap();

        let mut catalog = HashMap::new();
        catalog.insert("real.txt".to_string(), FileState { modified_ms: 0, size: 13 });
        catalog.insert("fantasma.txt".to_string(), FileState { modified_ms: 0, size: 999 });

        let job = make_job(src.path().to_str().unwrap());
        let locale = crate::i18n::get_locale(&crate::i18n::Language::PtBr);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let result = backup_deduplicated_blocks(
            &job, dest.path(), "TestJob_20260101_120000", None, false, &tx,
            catalog, None, None, locale, false, "", false,
        ).await;
        drain(&mut rx);

        let outcome = result.unwrap();
        assert_eq!(outcome.failed_paths, vec!["fantasma.txt".to_string()], "o arquivo ausente deve ser reportado pelo nome");

        let manifest_path = dest.path().join("TestJob_20260101_120000.manifest.json");
        let manifest: BlockManifest = serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        assert!(manifest.files.contains_key("real.txt"));
        assert!(!manifest.files.contains_key("fantasma.txt"), "arquivo que falhou nao pode aparecer no manifesto como se tivesse sido salvo");
    }

    #[tokio::test]
    async fn different_content_produces_different_blocks() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();

        fs::write(src.path().join("a.txt"), b"conteudo A").unwrap();
        fs::write(src.path().join("b.txt"), b"conteudo B, totalmente diferente").unwrap();

        let mut catalog = HashMap::new();
        catalog.insert("a.txt".to_string(), FileState { modified_ms: 0, size: 10 });
        catalog.insert("b.txt".to_string(), FileState { modified_ms: 0, size: 33 });

        let job = make_job(src.path().to_str().unwrap());
        let locale = crate::i18n::get_locale(&crate::i18n::Language::PtBr);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

        let result = backup_deduplicated_blocks(
            &job, dest.path(), "TestJob_20260101_120000", None, false, &tx,
            catalog, None, None, locale, false, "", false,
        ).await;
        drain(&mut rx);

        assert!(result.is_ok());
        let blocks_dir = dest.path().join("blocks");
        let block_files: Vec<_> = fs::read_dir(&blocks_dir).unwrap().flatten().collect();
        assert_eq!(block_files.len(), 2, "conteudos diferentes devem gerar blocos distintos");
        assert!(
            block_files.iter().all(|e| !e.file_name().to_string_lossy().ends_with(".part")),
            "nenhum bloco pode ficar com o nome temporario depois de um backup completo"
        );
    }

    #[tokio::test]
    async fn encrypted_block_round_trip_via_process_and_restore() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();

        let payload = b"dados sensiveis que devem ser criptografados em repouso";
        fs::write(src.path().join("secreto.txt"), payload).unwrap();

        let mut catalog = HashMap::new();
        catalog.insert("secreto.txt".to_string(), FileState { modified_ms: 0, size: payload.len() as u64 });

        let job = make_job(src.path().to_str().unwrap());
        let locale = crate::i18n::get_locale(&crate::i18n::Language::PtBr);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let key = crate::backup::encryption::derive_key("senha_de_teste").unwrap();

        let result = backup_deduplicated_blocks(
            &job, dest.path(), "TestJob_20260101_120000", Some(&key), true, &tx,
            catalog, None, None, locale, false, "", false,
        ).await;
        drain(&mut rx);
        assert!(result.is_ok());

        let manifest_path = dest.path().join("TestJob_20260101_120000.manifest.json");
        let manifest: BlockManifest = serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        let hash = &manifest.files["secreto.txt"].blocks[0];

        let block_bytes = fs::read(dest.path().join("blocks").join(hash)).unwrap();
        // Em repouso, o bloco não deve conter o payload em texto puro.
        assert!(!block_bytes.windows(payload.len()).any(|w| w == payload));

        let restored = crate::backup::encryption::restore_block(&block_bytes, Some(&key), true).unwrap();
        assert_eq!(restored, payload);
    }
}
