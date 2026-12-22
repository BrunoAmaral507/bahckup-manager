use std::path::{Path, PathBuf};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;

use crate::backup::deduplication::BlockManifest;
use crate::backup::encryption;
use crate::backup::utils::{finish_part, part_path};

/// Informações de um snapshot (ponto no tempo) disponível para restauração.
#[derive(Debug, Clone)]
pub struct RestoreSnapshot {
    /// Nome de exibição (ex: "MeuJob_20260429_150000")
    pub display_name: String,
    /// Tipo de backup identificado
    pub kind: SnapshotKind,
    /// Caminho absoluto do artefato principal (manifest, zip ou pasta)
    pub path: std::path::PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SnapshotKind {
    /// Backup deduplicado em blocos (tem .manifest.json)
    DeduplicatedBlock,
    /// Backup em formato Zip (.zip)
    Zip,
    /// Backup em pasta (diretório)
    Folder,
    /// Backup armazenado na nuvem (tem .cloud_meta.json)
    Cloud,
}

impl SnapshotKind {
    pub fn display(&self) -> &'static str {
        match self {
            SnapshotKind::DeduplicatedBlock => "Deduplicado (Blocos)",
            SnapshotKind::Zip => "Zip",
            SnapshotKind::Folder => "Pasta",
            SnapshotKind::Cloud => "Nuvem",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CloudMetadata {
    pub cloud_profile_id: Option<String>,
    pub backup_format: String, // "Zip" ou "Folder"
    pub remote_file_name: String, // Nome do arquivo/pasta remoto (ex: "JobName_TIMESTAMP.zip" ou "JobName_TIMESTAMP")
}

/// Descobre todos os snapshots disponíveis para um job específico
/// no diretório de destino. Identifica automaticamente o tipo (bloco, zip, pasta).
pub fn discover_snapshots(base_dest: &Path, job_name: &str) -> Vec<RestoreSnapshot> {
    let mut snapshots = Vec::new();

    let Ok(entries) = fs::read_dir(base_dest) else {
        return snapshots;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();

        if !crate::backup::utils::backup_belongs_to_job(&name, job_name) {
            continue;
        }

        // 1. Manifests de blocos: NomeDoJob_TIMESTAMP.manifest.json
        if name.ends_with(".manifest.json") {
            let display = name
                .trim_end_matches(".manifest.json")
                .to_string();
            snapshots.push(RestoreSnapshot {
                display_name: display,
                kind: SnapshotKind::DeduplicatedBlock,
                path: path.clone(),
            });
            continue;
        }

        // 2. Zips: NomeDoJob_TIMESTAMP.zip
        if name.ends_with(".zip") {
            let display = name.trim_end_matches(".zip").to_string();
            snapshots.push(RestoreSnapshot {
                display_name: display,
                kind: SnapshotKind::Zip,
                path: path.clone(),
            });
            continue;
        }

        // 3. Pastas: NomeDoJob_TIMESTAMP (diretório)
        if path.is_dir() && name != "blocks" {
            snapshots.push(RestoreSnapshot {
                display_name: name,
                kind: SnapshotKind::Folder,
                path: path.clone(),
            });
            continue;
        }

        // 4. Metadados de nuvem: NomeDoJob_TIMESTAMP.cloud_meta.json
        if name.ends_with(".cloud_meta.json") {
            let display = name.trim_end_matches(".cloud_meta.json").to_string();
            snapshots.push(RestoreSnapshot {
                display_name: display,
                kind: SnapshotKind::Cloud,
                path: path.clone(),
            });
            continue;
        }
    }

    // Ordenar por nome (que inclui timestamp) em ordem decrescente = mais recente primeiro
    snapshots.sort_by(|a, b| b.display_name.cmp(&a.display_name));
    snapshots
}

/// The backups that restoring `snapshots[selected]` of an Incremental job needs, newest first:
/// that one and all others back to its complete copy (`fulls`), or every older one when that copy
/// is not known. `snapshots` comes from `discover_snapshots`, newest first.
pub fn restore_set(snapshots: &[RestoreSnapshot], selected: usize, fulls: &[String]) -> Vec<RestoreSnapshot> {
    let mut set = Vec::new();
    for snapshot in snapshots.iter().skip(selected) {
        // A Blocks backup, from before the job changed mode, is complete and restored by itself.
        if snapshot.kind == SnapshotKind::DeduplicatedBlock && !set.is_empty() {
            break;
        }
        set.push(snapshot.clone());
        if snapshot.kind == SnapshotKind::DeduplicatedBlock || fulls.contains(&snapshot.display_name) {
            break;
        }
    }
    set
}

/// What the newer backups of a set already put in place, so that the older ones skip it.
#[derive(Default)]
pub struct Restored {
    files: HashSet<PathBuf>,
    dirs: HashSet<PathBuf>,
}

impl Restored {
    fn key(path: &Path) -> PathBuf {
        // On Windows a file renamed from `A.txt` to `a.txt` is still the same file.
        if cfg!(windows) { PathBuf::from(path.to_string_lossy().to_lowercase()) } else { path.to_path_buf() }
    }

    /// Whether `path` or a folder above it is a file in a newer backup.
    pub fn blocked(&self, path: &Path) -> bool {
        Self::key(path).ancestors().any(|p| self.files.contains(p))
    }

    /// Whether the file `path` should be written. From here on it belongs to this backup, even
    /// if writing it fails: an older version must not take its place.
    pub fn claim(&mut self, path: &Path) -> bool {
        let key = Self::key(path);
        if self.dirs.contains(&key) || self.blocked(path) {
            return false;
        }
        self.dirs.extend(key.ancestors().skip(1).map(Path::to_path_buf));
        self.files.insert(key);
        true
    }
}

/// Restaura um backup deduplicado em blocos.
/// Lê o manifest, localiza cada bloco, descriptografa/descompacta e reconstrói os arquivos.
pub fn restore_deduplicated(
    manifest_path: &Path,
    blocks_dir: &Path,
    restore_dest: &Path,
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    let _ = tx.send(format!("Lendo manifest: {:?}", manifest_path));

    let manifest_data = fs::read_to_string(manifest_path)
        .map_err(|e| format!("Erro ao ler manifest: {}", e))?;
    let manifest: BlockManifest = serde_json::from_str(&manifest_data)
        .map_err(|e| format!("Manifest corrompido: {}", e))?;

    let total_files = manifest.files.len();
    let mut restored = 0;
    let mut errors = 0;

    let downloaded = fetch_missing_blocks(&manifest, manifest.files.values(), blocks_dir, tx);
    let mut block_dirs = vec![blocks_dir.to_path_buf()];
    block_dirs.extend(downloaded.clone());

    for (rel_path, file_blocks) in &manifest.files {
        // H: rel_path vem de um manifest.json — pode ter sido baixado da nuvem.
        // Rejeitar entradas que tentem escapar de restore_dest (Zip Slip).
        let dest_file = match crate::backup::utils::safe_join(restore_dest, rel_path) {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(format!("⚠ Entrada rejeitada no manifesto: {}", e));
                errors += 1;
                continue;
            }
        };

        // Criar diretório pai
        if let Some(parent) = dest_file.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                let _ = tx.send(format!("Erro ao criar pasta {:?}: {}", parent, e));
                errors += 1;
                continue;
            }
        }

        match write_from_blocks(&dest_file, &file_blocks.blocks, &block_dirs, encryption_key, is_compressed) {
            Ok(()) => restored += 1,
            Err(e) => {
                let _ = tx.send(format!("⚠ {} (arquivo: {})", e, rel_path));
                errors += 1;
            }
        }

        if restored % 50 == 0 || restored + errors == total_files {
            let _ = tx.send(format!("Restauração: {}/{} arquivos processados", restored + errors, total_files));
        }
    }

    if let Some(dir) = downloaded {
        let _ = fs::remove_dir_all(dir);
    }

    // Falha parcial ou total precisa chegar como Err: antes a função sempre retornava Ok e a
    // TUI mostrava "sucesso" mesmo com senha errada (nenhum arquivo restaurado).
    if errors > 0 {
        let _ = tx.send(format!("⚠ Restauração concluída com {} erros. {} arquivos restaurados.", errors, restored));
        return Err(format!("{} de {} arquivo(s) não puderam ser restaurados", errors, total_files));
    }
    let _ = tx.send(format!("✓ Restauração concluída com sucesso! {} arquivos restaurados.", restored));
    Ok(())
}

/// Rebuilds one file from its blocks. An existing `dest` is only replaced when every block was
/// checked: the destination is usually the live source folder.
fn write_from_blocks(
    dest: &Path,
    blocks: &[String],
    block_dirs: &[PathBuf],
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
) -> Result<(), String> {
    let part = part_path(dest);
    let written = File::create(&part).map_err(|e| format!("Erro ao criar {:?}: {}", part, e)).and_then(|mut output| {
        for hash in blocks {
            let data = read_verified_block(block_dirs, hash, encryption_key, is_compressed)?;
            output.write_all(&data).map_err(|e| format!("Erro ao escrever em {:?}: {}", part, e))?;
        }
        Ok(())
    });
    finish_part(&part, dest, written)
}

/// Copies one file over `dest`, which stays as it was if the copy fails.
fn copy_replacing(src: &Path, dest: &Path) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Erro ao criar pasta {:?}: {}", parent, e))?;
    }
    let part = part_path(dest);
    let copied = fs::copy(src, &part).map_err(|e| format!("Erro ao copiar {:?}: {}", src, e));
    let size = *copied.as_ref().unwrap_or(&0);
    finish_part(&part, dest, copied.map(|_| ()))?;
    Ok(size)
}

/// Lê um bloco, desfaz criptografia/compressão e confere o SHA-256 com o hash do manifesto
/// (o hash é sempre do conteúdo original). Sem essa conferência, restaurar sem senha um
/// backup cifrado (ou com o flag de compressão errado) gravava lixo como se fosse o arquivo.
fn read_verified_block(
    blocks_dirs: &[PathBuf],
    hash: &str,
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
) -> Result<Vec<u8>, String> {
    let Some(block_path) = blocks_dirs.iter().map(|d| d.join(hash)).find(|p| p.exists()) else {
        return Err(format!("Bloco ausente: {}", hash));
    };
    let raw = fs::read(&block_path).map_err(|e| format!("Erro ao ler bloco {}: {}", hash, e))?;
    encryption::abrir_bloco(&raw, hash, encryption_key, is_compressed)
}

/// Baixa da nuvem os blocos de `wanted` que faltam em `blocks_dir` — no envio direto todos
/// faltam; no staging, os que se perderam localmente. Só age se o manifesto registrar a
/// nuvem do backup. Devolve a pasta temporária com os blocos baixados (apagar depois).
/// Problemas aqui viram aviso no log: o bloco que não chegar é reportado como ausente.
fn fetch_missing_blocks<'a>(
    manifest: &BlockManifest,
    wanted: impl Iterator<Item = &'a crate::backup::deduplication::FileBlocks>,
    blocks_dir: &Path,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Option<PathBuf> {
    let cloud = manifest.cloud.as_ref()?;
    let mut missing: Vec<String> = wanted
        .flat_map(|f| f.blocks.iter())
        .filter(|h| !blocks_dir.join(h).exists())
        .cloned()
        .collect();
    missing.sort();
    missing.dedup();
    if missing.is_empty() {
        return None;
    }

    let settings = match resolve_cloud_profile(cloud.profile_id.as_deref()) {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(format!("⚠ Não foi possível baixar os blocos da nuvem: {}", e));
            return None;
        }
    };

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_dir = crate::system::get_data_dir()
        .join("temp")
        .join(format!("restore_blocks_{}_{}", std::process::id(), stamp));

    let folder = cloud.folder.clone();
    let dest = temp_dir.clone();
    let tx_clone = tx.clone();
    // Mesmo padrão da restauração de Zip/Pasta da nuvem: runtime próprio numa thread, porque
    // a restauração é síncrona e pode ser chamada de dentro de um runtime Tokio.
    let result = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(crate::backup::cloud::download::download_blocks(
            &settings, &folder, &missing, &dest, &tx_clone,
        ))
    })
    .join()
    .map_err(|_| "Erro na thread de download".to_string())
    .and_then(|r| r);

    match result {
        Ok(failed) if !failed.is_empty() => {
            let _ = tx.send(format!("⚠ {} bloco(s) não puderam ser baixados da nuvem.", failed.len()));
        }
        Ok(_) => {}
        Err(e) => {
            let _ = tx.send(format!("⚠ Falha ao baixar blocos da nuvem: {}", e));
        }
    }
    Some(temp_dir)
}

/// Configurações do perfil de nuvem `profile_id`, ou do perfil global quando `None`.
fn resolve_cloud_profile(profile_id: Option<&str>) -> Result<crate::models::CloudSettings, String> {
    let app_config = crate::models::AppConfig::load()
        .map_err(|e| format!("Falha ao carregar configurações: {}", e))?;
    let find = |id: &str| {
        app_config.cloud_profiles.iter()
            .find(|p| p.id == id)
            .map(|p| p.settings.clone())
    };
    match profile_id {
        Some(pid) => find(pid)
            .ok_or_else(|| format!("Perfil de nuvem '{}' não encontrado nas configurações", pid)),
        None => match app_config.global_settings.global_cloud_profile.as_deref() {
            Some(gid) => find(gid)
                .ok_or_else(|| format!("Perfil de nuvem global '{}' não encontrado nas configurações", gid)),
            None => Err("Nenhum perfil de nuvem configurado ou associado a este backup".to_string()),
        },
    }
}

/// Restaura um backup em formato Zip.
/// Descompacta o conteúdo do .zip no diretório de destino.
pub fn restore_zip(
    zip_path: &Path,
    restore_dest: &Path,
    restored: &mut Restored,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    let _ = tx.send(format!("Extraindo zip: {:?}", zip_path));

    let file = File::open(zip_path)
        .map_err(|e| format!("Erro ao abrir zip: {}", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Erro ao ler zip: {}", e))?;

    fs::create_dir_all(restore_dest)
        .map_err(|e| format!("Erro ao criar pasta de destino: {}", e))?;

    let total = archive.len();
    for i in 0..total {
        let mut entry = archive.by_index(i)
            .map_err(|e| format!("Erro ao ler entrada #{}: {}", i, e))?;

        let name = entry.name().map_err(|e| format!("Erro ao ler entrada #{}: {}", i, e))?.to_string();
        // H: nome de entrada dentro de um .zip não é confiável — pode ter sido baixado
        // da nuvem. Rejeitar entradas que tentem escapar de restore_dest (Zip Slip).
        let dest_path = match crate::backup::utils::safe_join(restore_dest, &name) {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(format!("⚠ Entrada rejeitada no zip: {}", e));
                continue;
            }
        };

        if entry.is_dir() {
            if !restored.blocked(&dest_path) {
                let _ = fs::create_dir_all(&dest_path);
            }
        } else if restored.claim(&dest_path) {
            if let Some(parent) = dest_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let part = part_path(&dest_path);
            let written = File::create(&part)
                .and_then(|mut outfile| std::io::copy(&mut entry, &mut outfile))
                .map(|_| ())
                .map_err(|e| format!("Erro ao extrair {:?}: {}", name, e));
            finish_part(&part, &dest_path, written)?;
        }

        if (i + 1) % 100 == 0 || i + 1 == total {
            let _ = tx.send(format!("Zip: {}/{} extraídos", i + 1, total));
        }
    }

    let _ = tx.send(format!("✓ Zip extraído com sucesso! {} itens em {:?}", total, restore_dest));
    Ok(())
}

/// Restaura um backup em pasta.
/// Copia recursivamente os arquivos da pasta de backup para o destino.
pub fn restore_folder(
    backup_folder: &Path,
    restore_dest: &Path,
    restored: &mut Restored,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    let _ = tx.send(format!("Copiando pasta: {:?}", backup_folder));

    fs::create_dir_all(restore_dest)
        .map_err(|e| format!("Erro ao criar pasta de destino: {}", e))?;

    // O conteúdo do snapshot vai direto para restore_dest, como no Zip e no deduplicado —
    // antes era criada uma subpasta "<Job>_<timestamp>" dentro do destino.
    let (_, _, errors) = copy_tree(backup_folder, backup_folder, restore_dest, restored, tx);
    if errors > 0 {
        return Err(format!("{} item(ns) não puderam ser restaurados", errors));
    }

    let _ = tx.send(format!("✓ Pasta restaurada com sucesso em {:?}", restore_dest));
    Ok(())
}

/// Copies `src` and everything under it to `dest`, keeping the path relative to `root`.
/// Returns (bytes, files, errors); one bad file does not stop the others.
fn copy_tree(
    src: &Path,
    root: &Path,
    dest: &Path,
    restored: &mut Restored,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> (u64, usize, usize) {
    let (mut total, mut count, mut errors) = (0, 0, 0);
    for entry in walkdir::WalkDir::new(src) {
        let copied = entry.map_err(|e| e.to_string()).and_then(|entry| {
            let target = dest.join(entry.path().strip_prefix(root).unwrap_or(entry.path()));
            if entry.path().is_dir() {
                if restored.blocked(&target) {
                    return Ok(None);
                }
                return fs::create_dir_all(&target).map(|_| None).map_err(|e| format!("Erro ao criar pasta {:?}: {}", target, e));
            }
            if !restored.claim(&target) {
                return Ok(None);
            }
            copy_replacing(entry.path(), &target).map(Some)
        });
        match copied {
            Ok(Some(size)) => {
                total += size;
                count += 1;
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(e);
                errors += 1;
            }
        }
    }
    (total, count, errors)
}

/// Restores one backup, or a set from `restore_set`, newest first: each file comes from the
/// newest backup that has it, so stopping midway never leaves an old version over a current file.
pub fn execute_restore_set(
    set: &[RestoreSnapshot],
    restore_dest: &Path,
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    let mut restored = Restored::default();
    for snapshot in set {
        restore_one(snapshot, restore_dest, encryption_key, is_compressed, &mut restored, tx)
            .map_err(|e| format!("{}: {}", snapshot.display_name, e))?;
    }
    Ok(())
}

fn restore_one(
    snapshot: &RestoreSnapshot,
    restore_dest: &Path,
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
    restored: &mut Restored,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<(), String> {
    let _ = tx.send(format!(
        "Iniciando restauração: {} [{}] → {:?}",
        snapshot.display_name,
        snapshot.kind.display(),
        restore_dest,
    ));

    match snapshot.kind {
        SnapshotKind::DeduplicatedBlock => {
            let blocks_dir = snapshot.path.parent()
                .unwrap_or(Path::new("."))
                .join("blocks");
            restore_deduplicated(
                &snapshot.path,
                &blocks_dir,
                restore_dest,
                encryption_key,
                is_compressed,
                tx,
            )
        }
        SnapshotKind::Zip => {
            restore_zip(&snapshot.path, restore_dest, restored, tx)
        }
        SnapshotKind::Folder => {
            restore_folder(&snapshot.path, restore_dest, restored, tx)
        }
        SnapshotKind::Cloud => {
            let meta_content = fs::read_to_string(&snapshot.path)
                .map_err(|e| format!("Erro ao ler metadados da nuvem: {}", e))?;
            let meta: CloudMetadata = serde_json::from_str(&meta_content)
                .map_err(|e| format!("Metadados da nuvem inválidos: {}", e))?;
            
            let cloud_settings = resolve_cloud_profile(meta.cloud_profile_id.as_deref())?;

            // Another thread because this one may already be inside an async runtime.
            let download = |dest: &Path, is_zip: bool, restored: &mut Restored| {
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|e| e.to_string())?;
                        rt.block_on(crate::backup::cloud::download::download_from_cloud(
                            &cloud_settings,
                            &meta.remote_file_name,
                            dest,
                            is_zip,
                            restored,
                            tx,
                        ))
                    }).join().map_err(|_| "Erro na thread de download".to_string())?
                })
            };

            if meta.backup_format == "Zip" {
                let temp_dir = crate::system::get_data_dir().join("temp");
                let _ = fs::create_dir_all(&temp_dir);
                let temp_zip_path = temp_dir.join(format!("{}.zip", snapshot.display_name));
                download(&temp_zip_path, true, restored)?;
                let restore_res = restore_zip(&temp_zip_path, restore_dest, restored, tx);
                let _ = fs::remove_file(&temp_zip_path);
                restore_res
            } else {
                download(restore_dest, false, restored)
            }
        }
    }
}

/// Entry representing a file or directory inside a snapshot
#[derive(Debug, Clone)]
pub struct SnapshotEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub relative_path: String,
}

/// Lists entries at a given path inside a snapshot (for granular browsing).
/// Returns entries at the specified sub-path level.
pub fn list_snapshot_entries(
    snapshot: &RestoreSnapshot,
    sub_path: &str,
) -> Vec<SnapshotEntry> {
    match snapshot.kind {
        SnapshotKind::Folder => list_folder_entries(&snapshot.path, sub_path),
        SnapshotKind::DeduplicatedBlock => list_manifest_entries(&snapshot.path, sub_path),
        SnapshotKind::Zip => list_zip_entries(&snapshot.path, sub_path),
        SnapshotKind::Cloud => Vec::new(),
    }
}

fn list_folder_entries(folder: &std::path::Path, sub_path: &str) -> Vec<SnapshotEntry> {
    let target = if sub_path.is_empty() {
        folder.to_path_buf()
    } else {
        folder.join(sub_path)
    };

    let Ok(entries) = fs::read_dir(&target) else {
        return Vec::new();
    };

    let mut result: Vec<SnapshotEntry> = entries
        .flatten()
        .map(|e| {
            let path = e.path();
            let meta = fs::metadata(&path).ok();
            let is_dir = path.is_dir();
            let name = e.file_name().to_string_lossy().to_string();
            let rel = if sub_path.is_empty() {
                name.clone()
            } else {
                format!("{}/{}", sub_path, name)
            };
            SnapshotEntry {
                name,
                is_dir,
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                relative_path: rel,
            }
        })
        .collect();

    // Sort: dirs first, then alphabetically
    result.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    result
}

fn list_manifest_entries(manifest_path: &std::path::Path, sub_path: &str) -> Vec<SnapshotEntry> {
    let Ok(data) = fs::read_to_string(manifest_path) else {
        return Vec::new();
    };
    let Ok(manifest): Result<crate::backup::deduplication::BlockManifest, _> = serde_json::from_str(&data) else {
        return Vec::new();
    };

    let prefix = if sub_path.is_empty() {
        String::new()
    } else {
        format!("{}/", sub_path)
    };

    let mut dirs_seen = std::collections::HashSet::new();
    let mut result = Vec::new();

    for (rel_path, file_blocks) in &manifest.files {
        let normalized = rel_path.replace('\\', "/");
        if sub_path.is_empty() {
            // Root level
            if let Some(first_part) = normalized.split('/').next() {
                if normalized.contains('/') {
                    // It's a dir
                    if dirs_seen.insert(first_part.to_string()) {
                        result.push(SnapshotEntry {
                            name: first_part.to_string(),
                            is_dir: true,
                            size: 0,
                            relative_path: first_part.to_string(),
                        });
                    }
                } else {
                    // It's a file at root
                    result.push(SnapshotEntry {
                        name: first_part.to_string(),
                        is_dir: false,
                        size: file_blocks.size,
                        relative_path: normalized.clone(),
                    });
                }
            }
        } else if let Some(rest) = normalized.strip_prefix(&prefix) {
            if let Some(first_part) = rest.split('/').next() {
                if rest.contains('/') {
                    if dirs_seen.insert(first_part.to_string()) {
                        result.push(SnapshotEntry {
                            name: first_part.to_string(),
                            is_dir: true,
                            size: 0,
                            relative_path: format!("{}{}", prefix, first_part),
                        });
                    }
                } else {
                    result.push(SnapshotEntry {
                        name: first_part.to_string(),
                        is_dir: false,
                        size: file_blocks.size,
                        relative_path: normalized.clone(),
                    });
                }
            }
        }
    }

    result.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    result
}

fn list_zip_entries(zip_path: &std::path::Path, sub_path: &str) -> Vec<SnapshotEntry> {
    let Ok(file) = File::open(zip_path) else {
        return Vec::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };

    let prefix = if sub_path.is_empty() {
        String::new()
    } else {
        format!("{}/", sub_path)
    };

    let mut dirs_seen = std::collections::HashSet::new();
    let mut result = Vec::new();

    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(i) else { continue };
        let Ok(name_raw) = entry.name() else { continue };
        let name_raw = name_raw.replace('\\', "/");
        let name_trimmed = name_raw.trim_end_matches('/');

        if sub_path.is_empty() {
            if let Some(first_part) = name_trimmed.split('/').next() {
                if name_trimmed.contains('/') || entry.is_dir() {
                    if dirs_seen.insert(first_part.to_string()) {
                        result.push(SnapshotEntry {
                            name: first_part.to_string(),
                            is_dir: true,
                            size: 0,
                            relative_path: first_part.to_string(),
                        });
                    }
                } else {
                    result.push(SnapshotEntry {
                        name: first_part.to_string(),
                        is_dir: false,
                        size: entry.size(),
                        relative_path: name_trimmed.to_string(),
                    });
                }
            }
        } else if let Some(rest) = name_trimmed.strip_prefix(&prefix) {
            if rest.is_empty() { continue; }
            if let Some(first_part) = rest.split('/').next() {
                if rest.contains('/') {
                    if dirs_seen.insert(first_part.to_string()) {
                        result.push(SnapshotEntry {
                            name: first_part.to_string(),
                            is_dir: true,
                            size: 0,
                            relative_path: format!("{}{}", prefix, first_part),
                        });
                    }
                } else {
                    result.push(SnapshotEntry {
                        name: first_part.to_string(),
                        is_dir: false,
                        size: entry.size(),
                        relative_path: name_trimmed.to_string(),
                    });
                }
            }
        }
    }

    result.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    result
}

/// Restore only selected files from a snapshot
pub fn restore_selected_files(
    snapshot: &RestoreSnapshot,
    selected_paths: &std::collections::HashSet<String>,
    restore_dest: &Path,
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<u64, String> {
    let _ = tx.send(format!(
        "Restauração granular: {} arquivos selecionados de '{}'",
        selected_paths.len(),
        snapshot.display_name,
    ));

    match snapshot.kind {
        SnapshotKind::Folder => restore_selected_from_folder(&snapshot.path, selected_paths, restore_dest, tx),
        SnapshotKind::DeduplicatedBlock => {
            let blocks_dir = snapshot.path.parent().unwrap_or(Path::new(".")).join("blocks");
            restore_selected_from_blocks(&snapshot.path, &blocks_dir, selected_paths, restore_dest, encryption_key, is_compressed, tx)
        }
        SnapshotKind::Zip => restore_selected_from_zip(&snapshot.path, selected_paths, restore_dest, tx),
        SnapshotKind::Cloud => Err("Restauração granular não suportada para backups armazenados apenas na nuvem. Use a restauração completa.".to_string()),
    }
}

fn restore_selected_from_folder(
    backup_folder: &Path,
    selected: &std::collections::HashSet<String>,
    dest: &Path,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<u64, String> {
    let mut total = 0u64;
    let mut count = 0;
    let mut errors = 0;

    for rel_path in selected {
        let (bytes, files, failed) = copy_tree(&backup_folder.join(rel_path), backup_folder, dest, &mut Restored::default(), tx);
        total += bytes;
        count += files;
        errors += failed;
    }

    if errors > 0 {
        return Err(format!("{} item(ns) selecionado(s) não puderam ser restaurados", errors));
    }
    let _ = tx.send(format!("✓ {} arquivos restaurados ({} bytes)", count, total));
    Ok(total)
}

fn restore_selected_from_blocks(
    manifest_path: &Path,
    blocks_dir: &Path,
    selected: &std::collections::HashSet<String>,
    dest: &Path,
    encryption_key: Option<&[u8; 32]>,
    is_compressed: bool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<u64, String> {
    let manifest_data = fs::read_to_string(manifest_path)
        .map_err(|e| format!("Erro ao ler manifest: {}", e))?;
    let manifest: crate::backup::deduplication::BlockManifest = serde_json::from_str(&manifest_data)
        .map_err(|e| format!("Manifest corrompido: {}", e))?;

    let mut total = 0u64;
    let mut count = 0;
    let mut errors = 0u32;

    // Check if this file is selected or is inside a selected directory
    let should_restore = |rel_path: &str| {
        let normalized = rel_path.replace('\\', "/");
        selected.contains(&normalized) ||
            selected.iter().any(|s| {
                let s_norm = s.replace('\\', "/");
                normalized.starts_with(&format!("{}/", s_norm))
            })
    };

    // Só baixa da nuvem os blocos dos arquivos escolhidos.
    let wanted = manifest.files.iter().filter(|(p, _)| should_restore(p)).map(|(_, f)| f);
    let downloaded = fetch_missing_blocks(&manifest, wanted, blocks_dir, tx);
    let mut block_dirs = vec![blocks_dir.to_path_buf()];
    block_dirs.extend(downloaded.clone());

    for (rel_path, file_blocks) in &manifest.files {
        if !should_restore(rel_path) { continue; }

        // H: rel_path vem de um manifest.json — pode ter sido baixado da nuvem.
        // Rejeitar entradas que tentem escapar de dest (Zip Slip).
        let dest_file = match crate::backup::utils::safe_join(dest, rel_path) {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(format!("⚠ Entrada rejeitada no manifesto: {}", e));
                errors += 1;
                continue;
            }
        };
        if let Some(parent) = dest_file.parent() {
            let _ = fs::create_dir_all(parent);
        }

        match write_from_blocks(&dest_file, &file_blocks.blocks, &block_dirs, encryption_key, is_compressed) {
            Ok(()) => {
                total += file_blocks.size;
                count += 1;
            }
            Err(e) => {
                let _ = tx.send(format!("⚠ {} (arquivo: {})", e, rel_path));
                errors += 1;
            }
        }
    }

    if let Some(dir) = downloaded {
        let _ = fs::remove_dir_all(dir);
    }

    if errors > 0 {
        let _ = tx.send(format!("⚠ {} arquivos restaurados, {} com erro", count, errors));
        return Err(format!("{} arquivo(s) selecionado(s) não puderam ser restaurados", errors));
    }
    let _ = tx.send(format!("✓ {} arquivos restaurados ({} bytes)", count, total));
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};
    use crate::backup::deduplication::{BlockManifest, FileBlocks};

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>) {
        while rx.try_recv().is_ok() {}
    }

    fn chan() -> (tokio::sync::mpsc::UnboundedSender<String>, tokio::sync::mpsc::UnboundedReceiver<String>) {
        tokio::sync::mpsc::unbounded_channel()
    }

    /// Mesmo esquema de hashing usado em backup_deduplicated_blocks (SHA-256 hex minúsculo).
    fn sha256_hex(data: &[u8]) -> String {
        use sha2::{Sha256, Digest};
        let mut hasher = Sha256::new();
        hasher.update(data);
        let mut hash = String::with_capacity(64);
        for b in hasher.finalize() {
            use std::fmt::Write;
            let _ = write!(&mut hash, "{:02x}", b);
        }
        hash
    }

    /// The older backup of a set must not undo what the newer one restored, also when a file
    /// became a folder, a folder became a file, or only the case of the name changed.
    #[test]
    fn an_older_backup_of_a_set_does_not_undo_the_newer_one() {
        let temp = tempfile::tempdir().unwrap();
        let (new, old, dest) = (temp.path().join("new"), temp.path().join("old"), temp.path().join("dest"));
        for (root, files) in [
            (&new, vec!["x/inside.txt", "y", "Name.txt"]),
            (&old, vec!["x", "y/inside.txt", "y/deep/z.txt", "name.txt", "only_old.txt"]),
        ] {
            for file in files {
                let path = root.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, root.file_name().unwrap().to_string_lossy().as_bytes()).unwrap();
            }
        }
        let (tx, _rx) = chan();
        let mut restored = Restored::default();
        restore_folder(&new, &dest, &mut restored, &tx).unwrap();
        restore_folder(&old, &dest, &mut restored, &tx).unwrap();
        let read = |name: &str| fs::read_to_string(dest.join(name)).unwrap();
        assert_eq!(read("x/inside.txt"), "new");
        assert_eq!(read("y"), "new");
        assert_eq!(read("Name.txt"), "new");
        assert_eq!(read("only_old.txt"), "old");
    }

    // --- discover_snapshots ---

    #[test]
    fn discover_snapshots_identifies_each_kind_and_ignores_unrelated_entries() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();

        fs::write(base.join("Job_20260101_120000.manifest.json"), "{}").unwrap();
        fs::write(base.join("Job_20260102_120000.zip"), "fake").unwrap();
        fs::create_dir_all(base.join("Job_20260103_120000")).unwrap();
        fs::write(base.join("Job_20260104_120000.cloud_meta.json"), "{}").unwrap();
        // Não deve aparecer: outro job, e a pasta especial "blocks"
        fs::write(base.join("OutroJob_20260101_120000.zip"), "x").unwrap();
        fs::create_dir_all(base.join("blocks")).unwrap();

        let snapshots = discover_snapshots(base, "Job");
        assert_eq!(snapshots.len(), 4);

        // Mais recente primeiro
        assert_eq!(snapshots[0].kind, SnapshotKind::Cloud);
        assert_eq!(snapshots[1].kind, SnapshotKind::Folder);
        assert_eq!(snapshots[2].kind, SnapshotKind::Zip);
        assert_eq!(snapshots[3].kind, SnapshotKind::DeduplicatedBlock);
    }

    #[test]
    fn discover_snapshots_on_missing_dir_returns_empty() {
        let fake = Path::new("C:\\pasta_que_nao_existe_teste_xyz");
        assert!(discover_snapshots(fake, "Job").is_empty());
    }

    // --- restore_deduplicated ---

    #[test]
    fn restore_deduplicated_reconstructs_original_files() {
        let temp = tempfile::tempdir().unwrap();
        let backup_dir = temp.path().join("backup");
        let blocks_dir = backup_dir.join("blocks");
        fs::create_dir_all(&blocks_dir).unwrap();

        let content = b"conteudo original do arquivo restaurado";
        let hash = sha256_hex(content);
        fs::write(blocks_dir.join(&hash), content).unwrap();

        let mut files = BTreeMap::new();
        files.insert("docs/a.txt".to_string(), FileBlocks { size: content.len() as u64, modified: 0, blocks: vec![hash] });
        let manifest_path = backup_dir.join("Job_20260101_120000.manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&BlockManifest { files, cloud: None }).unwrap()).unwrap();

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        let result = restore_deduplicated(&manifest_path, &blocks_dir, &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_ok());
        let restored = fs::read(dest.join("docs").join("a.txt")).unwrap();
        assert_eq!(restored, content);
    }

    #[test]
    fn restore_deduplicated_reports_error_and_removes_partial_file_on_missing_block() {
        let temp = tempfile::tempdir().unwrap();
        let backup_dir = temp.path().join("backup");
        let blocks_dir = backup_dir.join("blocks");
        fs::create_dir_all(&blocks_dir).unwrap();

        let mut files = BTreeMap::new();
        files.insert("a.txt".to_string(), FileBlocks { size: 5, modified: 0, blocks: vec!["hash_inexistente".to_string()] });
        let manifest_path = backup_dir.join("Job_20260101_120000.manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&BlockManifest { files, cloud: None }).unwrap()).unwrap();

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        let result = restore_deduplicated(&manifest_path, &blocks_dir, &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_err(), "bloco ausente deve chegar como Err (a TUI mostrava sucesso)");
        assert!(!dest.join("a.txt").exists(), "arquivo parcial/corrompido nao deve ficar no destino");
    }

    #[test]
    fn restore_deduplicated_wrong_key_fails_gracefully() {
        let temp = tempfile::tempdir().unwrap();
        let backup_dir = temp.path().join("backup");
        let blocks_dir = backup_dir.join("blocks");
        fs::create_dir_all(&blocks_dir).unwrap();

        let key_correct = crate::backup::encryption::derive_key("senha_certa").unwrap();
        let key_wrong = crate::backup::encryption::derive_key("senha_errada").unwrap();
        let content = b"dados protegidos";
        let encrypted = crate::backup::encryption::encrypt_block(content, &key_correct).unwrap();
        let hash = sha256_hex(content);
        let hash = hash.as_str();
        fs::write(blocks_dir.join(hash), &encrypted).unwrap();

        let mut files = BTreeMap::new();
        files.insert("secreto.bin".to_string(), FileBlocks { size: content.len() as u64, modified: 0, blocks: vec![hash.to_string()] });
        let manifest_path = backup_dir.join("Job_20260101_120000.manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&BlockManifest { files, cloud: None }).unwrap()).unwrap();

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        let result = restore_deduplicated(&manifest_path, &blocks_dir, &dest, Some(&key_wrong), false, &tx);
        drain(&mut rx);

        assert!(result.is_err(), "senha errada deve chegar como Err");
        assert!(!dest.join("secreto.bin").exists(), "restauracao com senha errada nao deve deixar arquivo corrompido no destino");
    }

    // --- restore_zip / restore_folder ---

    #[test]
    fn restore_zip_extracts_files_and_preserves_structure() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("root.txt"), b"raiz").unwrap();
        fs::write(src.join("sub").join("nested.txt"), b"aninhado").unwrap();

        let zip_path = temp.path().join("backup.zip");
        crate::backup::compression::zip_specific_files(
            &src, &["root.txt".to_string(), "sub/nested.txt".to_string()], &zip_path, None, 0,
        ).unwrap();

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        restore_zip(&zip_path, &dest, &mut Restored::default(), &tx).unwrap();
        drain(&mut rx);

        assert_eq!(fs::read(dest.join("root.txt")).unwrap(), b"raiz");
        assert_eq!(fs::read(dest.join("sub").join("nested.txt")).unwrap(), b"aninhado");
    }

    #[test]
    fn restore_zip_rejects_path_traversal_entry() {
        // Zip malicioso (ex: baixado de um bucket comprometido) com uma entrada
        // tentando escapar de restore_dest via "..".
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("malicioso.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("../../evil.txt", options).unwrap();
            std::io::Write::write_all(&mut zip, b"payload malicioso").unwrap();
            zip.start_file("arquivo_legitimo.txt", options).unwrap();
            std::io::Write::write_all(&mut zip, b"conteudo normal").unwrap();
            zip.finish().unwrap();
        }

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        let result = restore_zip(&zip_path, &dest, &mut Restored::default(), &tx);
        drain(&mut rx);

        assert!(result.is_ok());
        assert!(dest.join("arquivo_legitimo.txt").exists(), "entrada legitima deve ser restaurada normalmente");
        assert!(
            !temp.path().join("evil.txt").exists(),
            "entrada com '..' nao pode escapar de restore_dest"
        );

        // Choosing it by hand must not end in "restored".
        let snapshot = RestoreSnapshot { display_name: "x".to_string(), kind: SnapshotKind::Zip, path: zip_path };
        let chosen = HashSet::from(["../../evil.txt".to_string()]);
        assert!(restore_selected_files(&snapshot, &chosen, &dest, None, false, &tx).is_err());
    }

    #[test]
    fn restore_deduplicated_rejects_path_traversal_in_manifest() {
        // manifest.json malicioso (ex: baixado da nuvem) com uma chave rel_path
        // tentando escapar de restore_dest via "..".
        let temp = tempfile::tempdir().unwrap();
        let backup_dir = temp.path().join("backup");
        let blocks_dir = backup_dir.join("blocks");
        fs::create_dir_all(&blocks_dir).unwrap();

        let content = b"payload malicioso";
        let hash = sha256_hex(content);
        fs::write(blocks_dir.join(&hash), content).unwrap();

        let mut files = BTreeMap::new();
        files.insert("../../evil.txt".to_string(), FileBlocks { size: content.len() as u64, modified: 0, blocks: vec![hash] });
        let manifest_path = backup_dir.join("Job_20260101_120000.manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&BlockManifest { files, cloud: None }).unwrap()).unwrap();

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        let result = restore_deduplicated(&manifest_path, &blocks_dir, &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_err(), "entrada rejeitada conta como erro da restauração");
        assert!(!temp.path().join("evil.txt").exists(), "entrada com '..' no manifesto nao pode escapar de restore_dest");
    }

    #[test]
    fn restore_folder_copies_recursively() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("Job_20260101_120000");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"1").unwrap();
        fs::write(src.join("sub").join("b.txt"), b"2").unwrap();

        let dest = temp.path().join("restore_dest");
        let (tx, mut rx) = chan();
        restore_folder(&src, &dest, &mut Restored::default(), &tx).unwrap();
        drain(&mut rx);

        assert!(dest.join("a.txt").exists(), "conteúdo do snapshot vai direto para o destino");
        assert!(dest.join("sub").join("b.txt").exists());
        assert!(!dest.join("Job_20260101_120000").exists(), "não deve criar subpasta com o nome do snapshot");
    }

    // --- execute_restore dispatch (kinds locais, sem nuvem) ---

    #[test]
    fn execute_restore_dispatches_to_zip_handler() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("f.txt"), b"conteudo").unwrap();

        let zip_path = temp.path().join("Job_20260101_120000.zip");
        crate::backup::compression::zip_specific_files(&src, &["f.txt".to_string()], &zip_path, None, 0).unwrap();

        let snapshot = RestoreSnapshot { display_name: "Job_20260101_120000".to_string(), kind: SnapshotKind::Zip, path: zip_path };
        let dest = temp.path().join("dest");
        let (tx, mut rx) = chan();
        let result = execute_restore_set(&[snapshot], &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_ok());
        assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"conteudo");
    }

    // --- list_snapshot_entries ---

    #[test]
    fn list_snapshot_entries_folder_lists_dirs_before_files_alphabetically() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("Job_20260101_120000");
        fs::create_dir_all(folder.join("zzz_dir")).unwrap();
        fs::write(folder.join("aaa_file.txt"), b"x").unwrap();

        let snapshot = RestoreSnapshot { display_name: "Job_20260101_120000".to_string(), kind: SnapshotKind::Folder, path: folder };
        let entries = list_snapshot_entries(&snapshot, "");

        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir, "diretorios devem vir antes de arquivos");
        assert_eq!(entries[0].name, "zzz_dir");
        assert_eq!(entries[1].name, "aaa_file.txt");
    }

    #[test]
    fn list_snapshot_entries_manifest_groups_nested_files_under_one_dir_entry() {
        let temp = tempfile::tempdir().unwrap();
        let mut files = BTreeMap::new();
        files.insert("docs/a.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec![] });
        files.insert("docs/b.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec![] });
        files.insert("root.txt".to_string(), FileBlocks { size: 1, modified: 0, blocks: vec![] });
        let manifest_path = temp.path().join("Job_20260101_120000.manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&BlockManifest { files, cloud: None }).unwrap()).unwrap();

        let snapshot = RestoreSnapshot { display_name: "Job_20260101_120000".to_string(), kind: SnapshotKind::DeduplicatedBlock, path: manifest_path };

        let root_entries = list_snapshot_entries(&snapshot, "");
        assert_eq!(root_entries.len(), 2, "duas entradas de 'docs/a.txt' e 'docs/b.txt' devem colapsar em uma unica pasta 'docs'");
        assert!(root_entries.iter().any(|e| e.name == "docs" && e.is_dir));
        assert!(root_entries.iter().any(|e| e.name == "root.txt" && !e.is_dir));

        let docs_entries = list_snapshot_entries(&snapshot, "docs");
        assert_eq!(docs_entries.len(), 2);
        assert!(docs_entries.iter().all(|e| !e.is_dir));
    }

    // --- restore_selected_files ---

    #[test]
    fn restore_selected_files_from_folder_restores_only_chosen_entries() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("Job_20260101_120000");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("keep.txt"), b"k").unwrap();
        fs::write(folder.join("skip.txt"), b"s").unwrap();

        let snapshot = RestoreSnapshot { display_name: "Job_20260101_120000".to_string(), kind: SnapshotKind::Folder, path: folder };
        let mut selected = HashSet::new();
        selected.insert("keep.txt".to_string());

        let dest = temp.path().join("dest");
        let (tx, mut rx) = chan();
        let result = restore_selected_files(&snapshot, &selected, &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_ok());
        assert!(dest.join("keep.txt").exists());
        assert!(!dest.join("skip.txt").exists());
    }

    #[test]
    fn restore_selected_files_from_blocks_restores_only_chosen_entries() {
        let temp = tempfile::tempdir().unwrap();
        let backup_dir = temp.path().join("backup");
        let blocks_dir = backup_dir.join("blocks");
        fs::create_dir_all(&blocks_dir).unwrap();

        let keep_content: &[u8] = b"conteudo mantido";
        let skip_content: &[u8] = b"conteudo ignorado";
        let keep_hash = sha256_hex(keep_content);
        let skip_hash = sha256_hex(skip_content);
        fs::write(blocks_dir.join(&keep_hash), keep_content).unwrap();
        fs::write(blocks_dir.join(&skip_hash), skip_content).unwrap();

        let mut files = BTreeMap::new();
        files.insert("keep.txt".to_string(), FileBlocks { size: keep_content.len() as u64, modified: 0, blocks: vec![keep_hash] });
        files.insert("skip.txt".to_string(), FileBlocks { size: skip_content.len() as u64, modified: 0, blocks: vec![skip_hash] });
        let manifest_path = backup_dir.join("Job_20260101_120000.manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&BlockManifest { files, cloud: None }).unwrap()).unwrap();

        let snapshot = RestoreSnapshot { display_name: "Job_20260101_120000".to_string(), kind: SnapshotKind::DeduplicatedBlock, path: manifest_path };
        let mut selected = HashSet::new();
        selected.insert("keep.txt".to_string());

        let dest = temp.path().join("dest");
        let (tx, mut rx) = chan();
        let result = restore_selected_files(&snapshot, &selected, &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_ok());
        assert_eq!(fs::read(dest.join("keep.txt")).unwrap(), keep_content);
        assert!(!dest.join("skip.txt").exists());
    }

    #[test]
    fn restore_selected_files_from_zip_restores_only_chosen_entries() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("keep.txt"), b"k").unwrap();
        fs::write(src.join("skip.txt"), b"s").unwrap();

        let zip_path = temp.path().join("Job_20260101_120000.zip");
        crate::backup::compression::zip_specific_files(&src, &["keep.txt".to_string(), "skip.txt".to_string()], &zip_path, None, 0).unwrap();

        let snapshot = RestoreSnapshot { display_name: "Job_20260101_120000".to_string(), kind: SnapshotKind::Zip, path: zip_path };
        let mut selected = HashSet::new();
        selected.insert("keep.txt".to_string());

        let dest = temp.path().join("dest");
        let (tx, mut rx) = chan();
        let result = restore_selected_files(&snapshot, &selected, &dest, None, false, &tx);
        drain(&mut rx);

        assert!(result.is_ok());
        assert!(dest.join("keep.txt").exists());
        assert!(!dest.join("skip.txt").exists());
    }

    #[test]
    fn restore_selected_files_cloud_kind_is_rejected() {
        let snapshot = RestoreSnapshot { display_name: "x".to_string(), kind: SnapshotKind::Cloud, path: std::path::PathBuf::from("x") };
        let dest = std::env::temp_dir();
        let (tx, mut rx) = chan();
        let result = restore_selected_files(&snapshot, &HashSet::new(), &dest, None, false, &tx);
        drain(&mut rx);
        assert!(result.is_err(), "restauracao granular de um backup so-na-nuvem deve ser rejeitada explicitamente");
    }
}

fn restore_selected_from_zip(
    zip_path: &Path,
    selected: &std::collections::HashSet<String>,
    dest: &Path,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<u64, String> {
    let file = File::open(zip_path).map_err(|e| format!("Erro ao abrir zip: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Erro ao ler zip: {}", e))?;

    let mut total = 0u64;
    let mut count = 0;
    let mut errors = 0;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let name_trimmed = name.trim_end_matches('/').to_string();

        let should_restore = selected.contains(&name_trimmed) ||
            selected.iter().any(|s| {
                let s_norm = s.replace('\\', "/");
                name_trimmed.starts_with(&format!("{}/", s_norm))
            });

        if !should_restore || entry.is_dir() { continue; }

        // H: nome de entrada dentro de um .zip não é confiável — pode ter sido baixado
        // da nuvem. Rejeitar entradas que tentem escapar de dest (Zip Slip).
        let dest_path = match crate::backup::utils::safe_join(dest, &name_trimmed) {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(format!("⚠ Entrada rejeitada no zip: {}", e));
                errors += 1;
                continue;
            }
        };
        if let Some(parent) = dest_path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let part = part_path(&dest_path);
        let written = File::create(&part)
            .and_then(|mut outfile| std::io::copy(&mut entry, &mut outfile))
            .map_err(|e| format!("Erro ao extrair {:?}: {}", name, e));
        total += *written.as_ref().unwrap_or(&0);
        finish_part(&part, &dest_path, written.map(|_| ()))?;
        count += 1;
    }

    if errors > 0 {
        return Err(format!("{} arquivo(s) selecionado(s) não puderam ser restaurados", errors));
    }
    let _ = tx.send(format!("✓ {} arquivos restaurados ({} bytes)", count, total));
    Ok(total)
}
