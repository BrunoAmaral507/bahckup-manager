pub mod context;
pub mod cloud;
pub mod cloud_index;
pub mod compression;
pub mod deduplication;
pub mod dryrun;
pub mod encryption;
pub mod garbage_collector;
pub mod restore;
pub mod retention;
pub mod utils;
pub mod verify;
pub mod vss;
pub mod export;
pub mod oauth;

#[cfg(test)]
mod e2e_tests;

#[allow(unused_imports)]
pub use dryrun::{run_dry_run, DryRunReport};
#[allow(unused_imports)]
pub use restore::{execute_restore_set, restore_set, discover_snapshots, list_snapshot_entries, restore_selected_files, RestoreSnapshot, SnapshotKind};
pub use utils::{scan_directory, calculate_total_storage, build_exclude_set, FileCatalog};
#[allow(unused_imports)]
pub use vss::create_shadow_copy;

use crate::models::{JobConfig, BackupMode, BackupFormat};
use std::path::Path;
use std::fs;
use std::collections::HashMap;


/// Resumo do resultado de `execute_backup`, usado pelo `engine.rs` para decidir qual
/// notificação disparar (sucesso, aviso de falha parcial, ou nenhuma no caso de skip).
pub struct BackupOutcome {
    pub status: &'static str, // "SUCCESS" | "PARTIAL" | "SKIPPED"
    pub size_bytes: u64,
    pub duration_ms: u64,
    pub partial_failures: u32,
}

/// Devolve a cópia-sombra e, quando ela foi pedida mas não saiu, o aviso que explica por quê.
///
/// H: antes o aviso ia só para `tx`, que no daemon é descartado a menos que `debug_log`
/// esteja ligado. O resultado é que um backup podia terminar SUCCESS tendo rodado sem
/// cópia-sombra, sem ninguém ficar sabendo — justamente o caso em que arquivos abertos em
/// uso ficam de fora.
async fn setup_vss(
    job_for_backup: &mut JobConfig,
    use_vss: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>
) -> (Option<crate::backup::vss::VssSnapshot>, Option<String>) {
    if !use_vss { return (None, None); }
    let _ = tx.send("Tentando criar Volume Shadow Copy (VSS)...".to_string());
    let path_obj = Path::new(&job_for_backup.source_path);
    if let Some(comp) = path_obj.components().next() {
        if let std::path::Component::Prefix(prefix) = comp {
            let drive_str = prefix.as_os_str().to_string_lossy().to_string();
            match create_shadow_copy(&drive_str) {
                Ok(snap) => {
                    let _ = tx.send(format!("VSS criado com sucesso: {}", snap.snapshot_path));
                    job_for_backup.source_path = shadow_source_path(&snap.snapshot_path, &job_for_backup.source_path, &drive_str);
                    return (Some(snap), None);
                }
                Err(e) => {
                    // Sem elevação a causa é sempre a mesma, e o erro cru do PowerShell não
                    // ajuda ninguém. Com elevação o motivo é outro, e aí o detalhe importa.
                    let aviso = if crate::system::processo_elevado() {
                        format!("Backup feito sem cópia-sombra (VSS); arquivos abertos em uso podem ter ficado de fora. Detalhes: {}", e)
                    } else {
                        "Backup feito sem cópia-sombra (VSS): o serviço de backup não está rodando como administrador. Arquivos abertos em uso podem ter ficado de fora.".to_string()
                    };
                    let _ = tx.send(format!("Aviso: {}", aviso));
                    return (None, Some(aviso));
                }
            }
        } else {
            let aviso = "Backup feito sem cópia-sombra (VSS): o caminho de origem não tem prefixo de drive (ex: C:).".to_string();
            let _ = tx.send(format!("Aviso: {}", aviso));
            return (None, Some(aviso));
        }
    }
    (None, None)
}

/// The source path inside the shadow copy. A `\\?\` path is not normalized by Windows,
/// so a `/` typed in the source (C:/Users/...) must become `\` or the folder is not found.
fn shadow_source_path(snapshot: &str, source: &str, drive: &str) -> String {
    let rest = source.strip_prefix(drive).unwrap_or(source).trim_start_matches(['\\', '/']);
    format!("{}\\{}", snapshot, rest.replace('/', "\\"))
}

/// Junta num texto só o que deu errado, para o histórico. O registro tem um campo de
/// mensagem apenas, e as duas causas podem acontecer no mesmo backup.
fn mensagem_final(partial_failures: u32, aviso_vss: Option<&str>) -> Option<String> {
    let parciais = (partial_failures > 0)
        .then(|| format!("{} arquivo(s) não foram incluídos neste backup", partial_failures));
    match (parciais, aviso_vss) {
        (None, None) => None,
        (Some(p), None) => Some(p),
        (None, Some(v)) => Some(v.to_string()),
        (Some(p), Some(v)) => Some(format!("{} — {}", p, v)),
    }
}

pub async fn execute_backup(job: &JobConfig, global_settings: &crate::models::GlobalSettings, tx: &tokio::sync::mpsc::UnboundedSender<String>) -> anyhow::Result<BackupOutcome> {
    crate::models::JobStatus::write(&job.job_id, "Iniciando...", 0.0);
    let start_time = std::time::Instant::now();

    // Aplicado a cada backup (não só ao iniciar o daemon) para a opção valer sem reiniciá-lo.
    let low_priority = global_settings.low_priority_backups;
    if crate::system::set_background_mode(low_priority) && low_priority {
        let _ = tx.send("Executando em prioridade baixa (modo segundo plano do Windows).".to_string());
    }
    
    let mut job_for_backup = job.clone();
    let locale = crate::i18n::get_locale(&global_settings.language);
    let mut _vss_guard = None;
    let use_vss = match job_for_backup.vss_option {
        crate::models::JobVssOption::Global => global_settings.use_vss,
        crate::models::JobVssOption::Enabled => true,
        crate::models::JobVssOption::Disabled => false,
    };
    
    let aviso_vss;
    (_vss_guard, aviso_vss) = setup_vss(&mut job_for_backup, use_vss, tx).await;
    let job = &job_for_backup;

    let base_dest = local_destination(job, global_settings);
    let cloud_folder = cloud_folder_of(job, global_settings);

    // Resolver enable_compression respeitando use_global_compression e backup_format
    let enable_compression = if job.backup_mode == BackupMode::DeduplicatedBlock {
        crate::backup::utils::resolve_dedup_compression(job.use_global_compression, job.enable_compression, global_settings.enable_compression)
    } else {
        job.backup_format == BackupFormat::Zip
    };
    
    // 2. Gerar o Nome da Nova Cópia
    let timestamp = crate::system::now_timestamp_in_tz(&global_settings.timezone);
    let backup_name = format!("{}_{}", job.name, timestamp);
    
    // H2: cloud_folder é usado apenas em paths remotos, não no destino local
    let final_dest = Path::new(base_dest).join(&backup_name);
    
    let _ = tx.send(format!("Destino final gerado: {:?}", final_dest));

    // 3. Cópia de Arquivos
    if !Path::new(&job.source_path).exists() {
        return Err(anyhow::anyhow!("Caminho de origem não encontrado ou inacessível: {}", job.source_path));
    }

    let is_incremental = job.backup_mode == BackupMode::IncrementalFile;
    let is_deduplicated = job.backup_mode == BackupMode::DeduplicatedBlock;
    let is_smart_full = job.backup_mode == BackupMode::SmartFull;
    let catalog_path = crate::system::get_data_dir().join(format!("catalog_{}.json", job.job_id));
    
    let mut old_catalog = FileCatalog::default();
    let app_config = crate::models::AppConfig::load().unwrap_or_else(|_| crate::models::AppConfig {
        global_settings: global_settings.clone(),
        cloud_profiles: vec![],
        jobs: vec![],
        secrets_needs_unlock: false,
    });
    let target = job_target(job, global_settings, &app_config.cloud_profiles);
    let mut is_first_backup = true;
    if is_incremental || is_deduplicated || is_smart_full {
        if let Some(catalog) = FileCatalog::load(&job.job_id, &target) {
            old_catalog = catalog;
            is_first_backup = false;
        }
    }

    let mut account = old_catalog.account.clone();
    if is_incremental || is_deduplicated || is_smart_full {
        let cloud = resolve_cloud_settings(job, global_settings, &app_config.cloud_profiles);
        if let Some(cloud) = cloud.filter(|c| c.provider == crate::models::CloudProvider::GoogleDrive) {
            match cloud::gdrive::account_id(&cloud).await {
                Ok(id) => account = id,
                Err(e) => { let _ = tx.send(format!("Não foi possível conferir a conta do Google Drive: {}", e)); }
            }
        }
        if old_catalog.account_changed(&account) {
            let _ = tx.send("A conta do Google Drive mudou: este backup envia tudo para a conta nova.".to_string());
            old_catalog = FileCatalog::default();
            is_first_backup = true;
        }
    }

    let exclude_set = build_exclude_set(&job.exclude_rules);

    let mut current_catalog = HashMap::new();
    // H: pastas que não puderam ser lidas (tipicamente "acesso negado") agora são
    // contadas. Antes sumiam em silêncio da lista e o job terminava "SUCCESS" sem elas.
    let unreadable_dirs = scan_directory(Path::new(&job.source_path), Path::new(&job.source_path), &mut current_catalog, &exclude_set).map_err(|e| anyhow::anyhow!(e))?;
    if unreadable_dirs > 0 {
        let _ = tx.send(format!("⚠ {} pasta(s) não puderam ser lidas e ficaram de fora deste backup.", unreadable_dirs));
    }
    let is_dir = Path::new(&job.source_path).is_dir();
    // An unmounted disk leaves an empty folder. Backing that up would look like a success and
    // push the real backups out through retention. (Folder format copies a lone file by itself.)
    if current_catalog.is_empty() && (is_dir || is_deduplicated || enable_compression) {
        return Err(anyhow::anyhow!(
            "Nenhum arquivo para copiar em '{}'. Confira se a origem está acessível e se as exclusões não tiram tudo.",
            job.source_path
        ));
    }

    let mut files_to_copy = Vec::new();
    // C: se uma chave foi configurada e a derivação falhar, abortar o backup em vez de
    // prosseguir silenciosamente sem criptografia (fail-closed).
    let encryption_key = crate::backup::utils::job_encryption_key(job, global_settings)
        .map_err(|e| anyhow::anyhow!(e))?;

    let variante = if is_deduplicated {
        crate::backup::encryption::variante(encryption_key.as_ref(), enable_compression)
    } else {
        if encryption_key.is_some() {
            let _ = tx.send("⚠ Este modo de backup não é cifrado: a senha só vale no modo Deduplicado.".to_string());
        }
        String::new()
    };
    // The complete copies made so far, and whether this backup is the next one.
    let mut fulls = std::mem::take(&mut old_catalog.fulls);
    let is_full_copy = is_incremental && old_catalog.full_due(retention::full_copy_every(job, global_settings));
    let has_changes = current_catalog != old_catalog.files || variante != old_catalog.variante;

    if (is_incremental || is_deduplicated || is_smart_full) && !is_first_backup && !has_changes {
        let _ = tx.send("Nenhuma alteração detectada. Backup pulado.".to_string());
        // Registra explicitamente que o job rodou mas foi pulado
        let duration_ms = start_time.elapsed().as_millis() as u64;
        let job_id = job.job_id.clone();
        let message = if unreadable_dirs > 0 {
            format!("Nenhuma alteração; {} pasta(s) não puderam ser lidas", unreadable_dirs)
        } else {
            "Nenhuma alteração".to_string()
        };
        let _ = tokio::task::spawn_blocking(move || {
            crate::database::log_execution_full(&job_id, "SKIPPED", Some(&message), 0, duration_ms)
        }).await;
        
        // Mesmo sem backup novo, aplicar retenção na nuvem para limpar antigos
        let cloud_settings = resolve_cloud_settings(job, global_settings, &app_config.cloud_profiles);
        if let Some(cloud) = cloud_settings {
            let _ = tx.send("Executando retenção na nuvem (backup pulado, mas limpeza necessária)...".to_string());
            crate::backup::retention::apply_cloud_retention(job, &cloud, global_settings, tx, cloud_folder, &fulls).await;
        }
        
        return Ok(BackupOutcome { status: "SKIPPED", size_bytes: 0, duration_ms, partial_failures: 0 });
    }

    if is_incremental {
        for (path, state) in &current_catalog {
            let is_new_or_modified = match old_catalog.files.get(path) {
                Some(old_state) => old_state != state,
                None => true,
            };
            if is_new_or_modified || is_full_copy {
                files_to_copy.push(path.clone());
            }
        }
        let _ = tx.send(if is_full_copy {
            format!("Backup Incremental: {} arquivos, cópia completa.", files_to_copy.len())
        } else {
            format!("Backup Incremental: {} arquivos alterados/novos.", files_to_copy.len())
        });
    } else {
        files_to_copy.extend(current_catalog.keys().cloned());
    }

    // 5. Preparar configuração da nuvem
    let cloud_resolved = resolve_cloud_settings(job, global_settings, &app_config.cloud_profiles);
    let (should_upload, custom_cloud) = if let Some(cs) = cloud_resolved {
        (true, Some(cs))
    } else {
        (false, None)
    };

    // H6: Permitir incremental enviar à nuvem (apenas bloquear DirectToCloud para incremental)
    let upload_mode = if job.use_global_upload_mode { global_settings.upload_mode } else { job.upload_mode };
    let is_direct_to_cloud = should_upload && upload_mode == crate::models::UploadMode::DirectToCloud;
    // Compactar ou copiar e depois enviar: cada etapa fica com metade da barra. Sem isso
    // cada uma contava de 0 a 100% e a barra voltava a zero no meio do backup.
    if should_upload && !is_deduplicated && (enable_compression || !is_direct_to_cloud) {
        crate::models::JobStatus::etapa(&job.job_id, 0.0, 0.5);
    }
    let ctx = crate::backup::context::UploadContext {
        job_id: Some(&job.job_id),
        tx,
        locale,
        debug_log: global_settings.debug_log,
        cloud_folder,
        // No envio direto de pasta, a origem vai para a nuvem sem passar por staging: sem
        // esta lista o envio varreria a pasta e mandaria também o que as exclusões tiraram.
        only: if is_direct_to_cloud && !enable_compression { Some(&files_to_copy) } else { None },
    };

    // H: contabiliza falhas parciais (arquivos que não puderam ser copiados/lidos) para
    // não registrar o job como "SUCCESS" no histórico quando parte dos dados ficou de fora.
    let mut partial_failures: u32 = unreadable_dirs;
    let mut backup_size_bytes: u64 = 0;
    // Arquivos da origem que falharam: saem do catálogo gravado no fim, senão o backup
    // seguinte conclui "nenhuma alteração" e pula o arquivo para sempre.
    let mut failed_source_paths: Vec<String> = Vec::new();
    // Failures with no source file to blame (sending to the cloud). Any of them keeps the
    // catalog from being saved, so the next backup tries again. Unreadable folders do not
    // count: their files are not in the catalog, so they are copied once they can be read.
    let mut opaque_failures: u32 = 0;

    crate::backup::utils::remove_partial_backups(Path::new(base_dest), &job.name);
    let partial_dest = Path::new(base_dest).join(format!("{}{}", crate::backup::utils::PARTIAL_PREFIX, backup_name));

    if is_deduplicated {
        let _ = tx.send("Iniciando Deduplicação em Blocos...".to_string());
        let profile_id = match &job.cloud_option {
            crate::models::JobCloudOption::Global => global_settings.global_cloud_profile.clone(),
            crate::models::JobCloudOption::Profile(id) => Some(id.clone()),
            crate::models::JobCloudOption::None => None,
        };
        // C2: Propagar erro de deduplicação em vez de silenciar
        let outcome = crate::backup::deduplication::backup_deduplicated_blocks(
            job,
            Path::new(base_dest),
            &backup_name,
            encryption_key.as_ref(),
            enable_compression,
            tx,
            current_catalog.clone(),
            custom_cloud.as_ref(),
            profile_id.as_deref(),
            locale,
            global_settings.debug_log,
            cloud_folder,
            is_direct_to_cloud
        ).await.map_err(|e| anyhow::anyhow!(e))?;
        partial_failures += outcome.failed_paths.len() as u32;
        failed_source_paths.extend(outcome.failed_paths);
        backup_size_bytes = outcome.total_bytes;
    } else if is_direct_to_cloud {
        let _ = tx.send("Enviando diretamente para a nuvem...".to_string());
        if let Some(ref cloud) = custom_cloud {
            if enable_compression {
                let temp_dir = crate::system::get_data_dir().join("temp");
                let _ = fs::create_dir_all(&temp_dir);
                let zip_path = temp_dir.join(format!("{}.zip", backup_name));
                let _ = tx.send("Compactando em arquivo temporário...".to_string());
                crate::backup::compression::zip_specific_files(Path::new(&job.source_path), &files_to_copy, &zip_path, Some(&job.job_id), 0)
                    .map_err(|e| anyhow::anyhow!("Falha na compressão temporária: {}", e))?;
                backup_size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);

                crate::models::JobStatus::etapa(&job.job_id, 50.0, 0.5);
                let upload_failures = crate::backup::cloud::upload_to_cloud(cloud, &zip_path, &backup_name, true, &ctx).await.map_err(|e| anyhow::anyhow!(e))?;
                partial_failures += upload_failures;
                opaque_failures += upload_failures;
                let _ = fs::remove_file(&zip_path);
            } else {
                let upload_failures = crate::backup::cloud::upload_to_cloud(cloud, Path::new(&job.source_path), &backup_name, false, &ctx).await.map_err(|e| anyhow::anyhow!(e))?;
                partial_failures += upload_failures;
                opaque_failures += upload_failures;
                backup_size_bytes = files_to_copy
                    .iter()
                    .filter_map(|rel| fs::metadata(Path::new(&job.source_path).join(rel)).ok())
                    .map(|m| m.len())
                    .sum();
            }

            let profile_id = match &job.cloud_option {
                crate::models::JobCloudOption::Global => global_settings.global_cloud_profile.clone(),
                crate::models::JobCloudOption::Profile(id) => Some(id.clone()),
                crate::models::JobCloudOption::None => None,
            };
            let backup_format = if enable_compression { "Zip".to_string() } else { "Folder".to_string() };
            let remote_name = if enable_compression {
                format!("{}.zip", backup_name)
            } else {
                backup_name.clone()
            };
            let remote_file_name = if matches!(cloud.provider, crate::models::CloudProvider::Sftp) {
                crate::backup::cloud::sftp::sftp_path(cloud_folder, &remote_name)
            } else {
                crate::backup::cloud::cloud_path(cloud_folder, &remote_name)
            };

            let meta = crate::backup::restore::CloudMetadata {
                cloud_profile_id: profile_id,
                backup_format,
                remote_file_name,
            };

            let meta_path = Path::new(base_dest).join(format!("{}.cloud_meta.json", backup_name));
            let _ = fs::create_dir_all(base_dest);
            if let Ok(meta_json) = serde_json::to_string_pretty(&meta) {
                if let Err(e) = fs::write(&meta_path, meta_json) {
                    let _ = tx.send(format!("AVISO: Falha ao salvar metadados da nuvem: {}", e));
                }
            }
        }
    } else {
        let _ = tx.send("Copiando arquivos locais...".to_string());
        
        if enable_compression {
            // Not `with_extension`: it cuts a job name at its last dot, date included.
            let zip_path = Path::new(base_dest).join(format!("{}.zip", backup_name));
            // C4: Propagar erro de compressão
            if let Err(e) = crate::backup::compression::zip_specific_files(Path::new(&job.source_path), &files_to_copy, &partial_dest, Some(&job.job_id), 0) {
                crate::backup::utils::remove_any(&partial_dest);
                return Err(anyhow::anyhow!("Falha na compressão: {}", e));
            }
            crate::backup::utils::publish_backup(&partial_dest, &zip_path).await.map_err(|e| anyhow::anyhow!(e))?;
            // Tamanho registrado no histórico — antes ficava 0 em todo modo que não fosse o
            // deduplicado.
            backup_size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
            if should_upload {
                if let Some(ref cloud) = custom_cloud {
                    crate::models::JobStatus::etapa(&job.job_id, 50.0, 0.5);
                    let upload_failures = crate::backup::cloud::upload_to_cloud(cloud, Path::new(&zip_path), &backup_name, true, &ctx).await.map_err(|e| anyhow::anyhow!(e))?;
                    partial_failures += upload_failures;
                    opaque_failures += upload_failures;
                }
            }
        } else {
            // C3: Cópia local com tratamento de erros
            let mut copy_errors = 0u32;
            if !is_dir {
                if let Some(parent) = final_dest.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                match fs::copy(&job.source_path, &partial_dest) {
                    Ok(n) => backup_size_bytes += n,
                    Err(e) => {
                        let _ = tx.send(format!("ERRO: Falha ao copiar '{}': {}", job.source_path, e));
                        copy_errors += 1;
                        opaque_failures += 1;
                    }
                }
            } else {
                let _ = fs::create_dir_all(&partial_dest);
                for (i, file_rel) in files_to_copy.iter().enumerate() {
                    crate::models::JobStatus::write(&job.job_id, "Copiando arquivos...", i as f32 / files_to_copy.len() as f32 * 100.0);
                    let src = Path::new(&job.source_path).join(file_rel);
                    let dst = partial_dest.join(file_rel);
                    if let Some(p) = dst.parent() {
                        let _ = fs::create_dir_all(p);
                    }
                    match fs::copy(&src, &dst) {
                        Ok(n) => backup_size_bytes += n,
                        Err(e) => {
                            let _ = tx.send(format!("AVISO: Falha ao copiar '{}': {}", file_rel, e));
                            copy_errors += 1;
                            failed_source_paths.push(file_rel.clone());
                        }
                    }
                }
            }
            if copy_errors > 0 {
                let _ = tx.send(format!("⚠ {} arquivo(s) não puderam ser copiados.", copy_errors));
            }
            // An empty copy must not become a backup: retention would count it.
            if copy_errors as usize >= files_to_copy.len().max(1) {
                crate::backup::utils::remove_any(&partial_dest);
                return Err(anyhow::anyhow!("Nenhum dos {} arquivo(s) pôde ser copiado", copy_errors));
            }
            crate::backup::utils::publish_backup(&partial_dest, &final_dest).await.map_err(|e| anyhow::anyhow!(e))?;
            partial_failures += copy_errors;

            if should_upload {
                if let Some(ref cloud) = custom_cloud {
                    crate::models::JobStatus::etapa(&job.job_id, 50.0, 0.5);
                    let upload_failures = crate::backup::cloud::upload_to_cloud(cloud, Path::new(&final_dest), &backup_name, false, &ctx).await.map_err(|e| anyhow::anyhow!(e))?;
                    partial_failures += upload_failures;
                    opaque_failures += upload_failures;
                }
            }
        }
    }

    if is_full_copy {
        if partial_failures == 0 {
            fulls.push(backup_name.clone());
        } else {
            // The only good copy of what failed may be in an older backup.
            let _ = tx.send("Cópia completa com falhas: os backups anteriores a ela continuam guardados.".to_string());
        }
    }
    let _ = tx.send("Aplicando retenção...".to_string());
    crate::backup::retention::apply_retention(job, base_dest, global_settings, tx, cloud_folder, &fulls);

    if should_upload && opaque_failures > 0 {
        let _ = tx.send("Retenção na nuvem adiada: este envio ficou incompleto.".to_string());
    } else if should_upload {
        if let Some(ref cloud) = custom_cloud {
            crate::backup::retention::apply_cloud_retention(job, cloud, global_settings, tx, cloud_folder, &fulls).await;
        }
    }
    
    if is_deduplicated {
        let _ = tx.send("Limpando blocos órfãos (Garbage Collector)...".to_string());
        let _ = crate::backup::garbage_collector::run_garbage_collector(
            Path::new(base_dest),
            custom_cloud.as_ref(),
            tx,
            cloud_folder
        ).await;
    }
    
    // C1: Salvar catálogo após backup bem-sucedido.
    //
    // H: o catálogo é a base do "nada mudou, pode pular". Gravá-lo com um arquivo que na
    // verdade falhou fazia o backup seguinte concluir "nenhuma alteração" e pular esse
    // arquivo para sempre — um arquivo sempre em uso (banco de dados, caixa de e-mail)
    // nunca mais entrava em backup nenhum, com o histórico todo verde. Agora os arquivos
    // que falharam saem do catálogo, e falhas sem arquivo identificado (envio à nuvem)
    // impedem a gravação, para o próximo backup tentar tudo de novo.
    if is_incremental || is_deduplicated || is_smart_full {
        if opaque_failures > 0 {
            let _ = tx.send("Catálogo não atualizado: o próximo backup vai refazer os itens que falharam.".to_string());
        } else {
            for failed in &failed_source_paths {
                current_catalog.remove(failed);
            }
            let since_full = match (is_incremental, is_full_copy) {
                (false, _) => 0,
                (true, true) => 1,
                (true, false) => old_catalog.since_full + 1,
            };
            let catalog_to_save = FileCatalog { files: current_catalog, variante, target, fulls, since_full, account };
            if let Ok(catalog_json) = serde_json::to_string(&catalog_to_save) {
                if let Err(e) = fs::write(&catalog_path, catalog_json) {
                    let _ = tx.send(format!("AVISO: Falha ao salvar catálogo: {}", e));
                }
            }
        }
    }

    let duration = start_time.elapsed().as_millis() as u64;
    // H: não reportar "SUCCESS" quando parte dos arquivos falhou ao copiar/ler — isso
    // fazia o dashboard mostrar "0 Erros" e status verde mesmo com dados faltando.
    let status: &'static str = if partial_failures > 0 { "PARTIAL" } else { "SUCCESS" };
    let err_msg = mensagem_final(partial_failures, aviso_vss.as_deref());
    // H31: mesmo padrão de spawn_blocking já usado para o log de "SKIPPED" acima e em
    // engine.rs — rusqlite é síncrono, chamar direto em contexto async bloqueia a worker
    // thread do Tokio por uma escrita em disco.
    let job_id = job.job_id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        crate::database::log_execution_full(&job_id, status, err_msg.as_deref(), backup_size_bytes, duration)
    }).await;
    crate::models::JobStatus::write(&job.job_id, "Finalizado", 100.0);

    // Apaga o shadow copy e espera terminar, em vez de deixar para o `Drop` disparar e
    // seguir — se o processo encerrar logo depois, o shadow copy vazaria.
    if let Some(snap) = _vss_guard.take() {
        snap.release().await;
    }

    Ok(BackupOutcome { status, size_bytes: backup_size_bytes, duration_ms: duration, partial_failures })
}

fn local_destination<'a>(job: &'a JobConfig, global_settings: &'a crate::models::GlobalSettings) -> &'a String {
    if job.use_global_destination { &global_settings.destination } else { &job.destination_path }
}

fn cloud_folder_of<'a>(job: &'a JobConfig, global_settings: &'a crate::models::GlobalSettings) -> &'a String {
    if job.use_global_cloud_folder { &global_settings.cloud_folder_name } else { &job.cloud_folder_name }
}

/// Identifies where the backups of a job go. See `FileCatalog::target`.
pub fn job_target(
    job: &JobConfig,
    global_settings: &crate::models::GlobalSettings,
    profiles: &[crate::models::CloudProfile],
) -> String {
    let cloud = resolve_cloud_settings(job, global_settings, profiles)
        .map(|c| {
            let scope = crate::backup::utils::cloud_scope_key(&c, cloud_folder_of(job, global_settings));
            match c.provider {
                // Each login may start in its own folder. Hashed: the login is stored as a secret.
                crate::models::CloudProvider::Ftp | crate::models::CloudProvider::Sftp => {
                    use sha2::Digest;
                    format!("{}|{:x?}", scope, &sha2::Sha256::digest(c.access_key.as_bytes())[..8])
                }
                _ => scope,
            }
        })
        .unwrap_or_default();
    format!("{}|{}|{}", local_destination(job, global_settings), job.name, cloud)
}

fn resolve_cloud_settings(
    job: &crate::models::JobConfig,
    global_settings: &crate::models::GlobalSettings,
    profiles: &[crate::models::CloudProfile],
) -> Option<crate::models::CloudSettings> {
    match &job.cloud_option {
        crate::models::JobCloudOption::Global => {
            if let Some(id) = &global_settings.global_cloud_profile {
                profiles.iter().find(|p| &p.id == id).map(|p| p.settings.clone())
            } else {
                None
            }
        }
        crate::models::JobCloudOption::Profile(id) => {
            profiles.iter().find(|p| &p.id == id).map(|p| p.settings.clone())
        }
        crate::models::JobCloudOption::None => None,
    }
}

#[cfg(test)]
mod mensagem_final_tests {
    use super::{mensagem_final, shadow_source_path};

    const AVISO: &str = "Backup feito sem cópia-sombra (VSS)";

    #[test]
    fn shadow_path_uses_backslashes_only() {
        let snap = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1";
        assert_eq!(shadow_source_path(snap, "C:/Users/RUNNER~1/Temp\\origem", "C:"), format!(r"{snap}\Users\RUNNER~1\Temp\origem"));
        assert_eq!(shadow_source_path(snap, r"C:\Dados", "C:"), format!(r"{snap}\Dados"));
    }

    #[test]
    fn backup_limpo_nao_gera_mensagem() {
        assert_eq!(mensagem_final(0, None), None);
    }

    #[test]
    fn so_falhas_parciais() {
        let m = mensagem_final(3, None).unwrap();
        assert!(m.contains("3 arquivo"), "{}", m);
    }

    #[test]
    fn so_aviso_de_vss() {
        // H: este é o caso que antes sumia. Sem falha parcial o backup termina SUCCESS,
        // e sem esta mensagem ninguém saberia que rodou sem cópia-sombra.
        assert_eq!(mensagem_final(0, Some(AVISO)), Some(AVISO.to_string()));
    }

    #[test]
    fn falhas_e_aviso_cabem_na_mesma_mensagem() {
        let m = mensagem_final(2, Some(AVISO)).unwrap();
        assert!(m.contains("2 arquivo"), "{}", m);
        assert!(m.contains(AVISO), "{}", m);
    }
}
