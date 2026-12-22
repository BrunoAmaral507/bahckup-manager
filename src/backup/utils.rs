use std::path::{Path, PathBuf};
use std::fs;
use std::collections::HashMap;
use serde::{Serialize, Deserialize};

#[derive(Serialize, Deserialize, Default)]
pub struct FileCatalog {
    pub files: HashMap<String, FileState>,
    /// `encryption::variante` do último backup deduplicado. Trocar a senha ou a compressão
    /// conta como mudança, mesmo com os arquivos iguais.
    #[serde(default)]
    pub variante: String,
    /// Where that backup went (see `job_target`). A new destination, job name or cloud has none
    /// of the files yet, even if the source did not change. Catalogs from older versions have
    /// this blank, so the first backup after the update copies everything once.
    #[serde(default)]
    pub target: String,
    /// Incremental: names of the backups that hold every file, with no failure. Retention and
    /// restore need them to know where the set of a backup starts.
    #[serde(default)]
    pub fulls: Vec<String>,
    /// Incremental: how many backups since the last complete copy, counting it. 0 in the other
    /// modes, so a job that changes to Incremental starts with a complete copy.
    #[serde(default)]
    pub since_full: u32,
    /// Google Drive: the account that received that backup. Not part of `target` because only
    /// Google can tell it.
    #[serde(default)]
    pub account: String,
}

impl FileCatalog {
    /// The catalog of the last backup of `job_id`, or `None` when there is none for `target`.
    pub fn load(job_id: &str, target: &str) -> Option<Self> {
        let data = fs::read_to_string(crate::system::get_data_dir().join(format!("catalog_{}.json", job_id))).ok()?;
        serde_json::from_str::<Self>(&data).ok().filter(|c| c.target == target)
    }

    /// Whether that backup went to another account than `account`.
    pub fn account_changed(&self, account: &str) -> bool {
        !self.account.is_empty() && self.account != account
    }

    /// Whether the next Incremental copies every file, which happens every `every` backups
    /// (0 = only the first).
    pub fn full_due(&self, every: u32) -> bool {
        self.since_full == 0 || (every > 0 && self.since_full >= every)
    }
}

/// Start of the name of a backup still being written. It never matches a job name plus date, so
/// retention and restore ignore what a shutdown left halfway.
pub const PARTIAL_PREFIX: &str = ".parcial-";

/// Deletes what interrupted backups of this job left in the destination.
pub fn remove_partial_backups(base_dest: &Path, job_name: &str) {
    let Ok(entries) = fs::read_dir(base_dest) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.strip_prefix(PARTIAL_PREFIX).is_some_and(|n| backup_belongs_to_job(n, job_name)) {
            remove_any(&entry.path());
        }
    }
}

pub fn remove_any(path: &Path) {
    let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}

/// Gives a finished backup its real name. Retries because an antivirus or indexer may still
/// hold a file inside it for a moment.
pub async fn publish_backup(partial: &Path, final_path: &Path) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..10 {
        match fs::rename(partial, final_path) {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    Err(format!("Não foi possível concluir o backup em {:?}: {}", final_path, last))
}

/// Sibling of `dest` where a restored file is written before it replaces `dest`.
pub fn part_path(dest: &Path) -> PathBuf {
    dest.with_file_name(format!(".bahman-{}.part", std::process::id()))
}

/// Replaces `dest` with `part` if `written` is Ok; otherwise deletes `part` and leaves the
/// existing file alone.
pub fn finish_part(part: &Path, dest: &Path, written: Result<(), String>) -> Result<(), String> {
    let result = written.and_then(|_| {
        // Keep following a link and keep the mode, as writing over the file did.
        let target = if dest.is_symlink() { fs::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf()) } else { dest.to_path_buf() };
        #[cfg(unix)]
        if let Ok(meta) = fs::metadata(&target) {
            let _ = fs::set_permissions(part, meta.permissions());
        }
        fs::rename(part, &target).map_err(|e| format!("Erro ao gravar {:?}: {}", dest, e))
    });
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

/// Verifica se `name` (arquivo/pasta na pasta de destino) pertence a `job_name`, exigindo
/// não só o prefixo `"{job_name}_"` mas que o restante comece com um timestamp válido no
/// formato `AAAAMMDD_HHMMSS` gerado por `system::now_timestamp_in_tz`. Sem essa checagem,
/// dois jobs em que um nome é prefixo do outro (ex: "Backup" e "Backup_2") fazem arquivos
/// do segundo serem contados/restaurados como se fossem do primeiro, já que
/// "Backup_2_20260101_120000" também começa com "Backup_".
pub fn backup_belongs_to_job(name: &str, job_name: &str) -> bool {
    let prefix = format!("{}_", job_name);
    let Some(rest) = name.strip_prefix(&prefix) else { return false; };
    let bytes = rest.as_bytes();
    if bytes.len() < 15 {
        return false;
    }
    let is_digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
    is_digits(&bytes[0..8]) && bytes[8] == b'_' && is_digits(&bytes[9..15])
}

/// Resolve qual chave de criptografia usar, priorizando `primary_key` (ex: chave própria
/// do job, ou senha digitada manualmente na restauração) e caindo para `fallback_key`
/// (ex: chave global) se `primary_key` estiver vazia. Retorna `Ok(None)` se nenhuma das
/// duas estiver definida.
///
/// Usado por `execute_backup`, `verify_job_integrity` e as telas de restauração da TUI —
/// centralizado para que os três caminhos sempre concordem sobre qual chave pertence a
/// qual job, e para que uma falha ao derivar a chave (Argon2) aborte a operação em vez de
/// silenciosamente prosseguir sem criptografia.
pub fn resolve_encryption_key(primary_key: &str, fallback_key: &str) -> Result<Option<[u8; 32]>, String> {
    let raw_key = if !primary_key.is_empty() {
        Some(primary_key)
    } else if !fallback_key.is_empty() {
        Some(fallback_key)
    } else {
        None
    };

    match raw_key {
        None => Ok(None),
        Some(k) => crate::backup::encryption::derive_key(k)
            .map(Some)
            .map_err(|e| format!("Falha ao derivar chave de criptografia: {}", e)),
    }
}

/// Chave (texto) que o job usa: com "usar chave global" ligado é sempre a global — antes a
/// chave própria antiga do job, se ainda existisse, era usada mesmo com o flag ligado.
/// Desligado, vale a chave do job, caindo para a global se ela estiver vazia.
pub fn job_encryption_key(job: &crate::models::JobConfig, global: &crate::models::GlobalSettings) -> Result<Option<[u8; 32]>, String> {
    if job.use_global_encryption {
        resolve_encryption_key(&global.encryption_key, "")
    } else {
        resolve_encryption_key(&job.encryption_key, &global.encryption_key)
    }
}

/// Resolve se a compressão (Zstd) deve ser aplicada, priorizando a configuração
/// específica do job quando `use_global` é `false`, senão a configuração global.
///
/// Mesma lógica usada em `execute_backup` para decidir se compacta ao gravar — centralizada
/// aqui para que `verify_job_integrity` (que precisa saber se descompacta ao ler de volta)
/// nunca fique fora de sincronia com o que foi de fato usado no backup.
pub fn resolve_dedup_compression(use_global: bool, job_value: bool, global_value: bool) -> bool {
    if use_global { global_value } else { job_value }
}

/// Junta `rel` a `base` de forma segura, rejeitando caminhos que escapariam de `base`
/// (componentes `..`, prefixo de drive ou raiz absoluta).
///
/// Usado sempre que `rel` vem de uma fonte não confiável (nome de entrada dentro de um
/// `.zip`, chave de um `manifest.json`, nome de arquivo/pasta listado por um provedor de
/// nuvem) — sem essa checagem, um backup malicioso ou uma listagem remota comprometida
/// pode escrever fora da pasta de destino da restauração ("Zip Slip").
pub fn safe_join(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = Path::new(rel.trim_start_matches(['/', '\\']));
    for component in rel_path.components() {
        match component {
            std::path::Component::ParentDir => {
                return Err(format!("Caminho inseguro rejeitado (contém '..'): {}", rel));
            }
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                return Err(format!("Caminho absoluto rejeitado: {}", rel));
            }
            std::path::Component::CurDir | std::path::Component::Normal(_) => {}
        }
    }
    Ok(base.join(rel_path))
}

/// Estado de um arquivo usado para detectar mudança entre dois backups.
///
/// H: a data era guardada em **segundos** inteiros. Um arquivo editado duas vezes dentro
/// do mesmo segundo, mantendo o mesmo tamanho, ficava idêntico ao do backup anterior e a
/// segunda edição nunca era copiada. Agora em milissegundos.
///
/// O campo foi renomeado junto: um `catalog_*.json` gravado pela versão anterior (que
/// tinha `modified`) carrega com `modified_ms = 0`, o que faz o primeiro backup depois da
/// atualização reprocessar tudo uma vez — que é exatamente o desejado, já que não dá para
/// converter segundos em milissegundos sem inventar precisão.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct FileState {
    #[serde(default)]
    pub modified_ms: i64,
    pub size: u64,
}

/// Varre `dir` recursivamente preenchendo `catalog`.
///
/// Devolve quantas entradas foram **puladas por erro** (pasta sem permissão de leitura,
/// entrada ilegível). Antes um `read_dir` que falhava virava `return Ok(())` silencioso: a
/// subárvore inteira sumia do backup e o job ainda era registrado como "SUCCESS". Quem
/// chama soma esse número em `partial_failures` para que o histórico não minta.
pub fn scan_directory(dir: &Path, base: &Path, catalog: &mut HashMap<String, FileState>, exclude_set: &Option<globset::GlobSet>) -> Result<u32, String> {
    let mut unreadable: u32 = 0;
    if dir.is_dir() {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return Ok(1),
        };
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    unreadable += 1;
                    continue;
                }
            };
            let path = entry.path();
            
            // Verificar se o caminho relativo bate com as regras de exclusão
            let should_exclude = if let Some(set) = exclude_set {
                if let Ok(relative) = path.strip_prefix(base) {
                    let rel_str = relative.to_string_lossy().to_string();
                    set.is_match(&rel_str)
                } else {
                    false
                }
            } else {
                false
            };
            
            if should_exclude {
                continue;
            }
            
            if path.is_dir() {
                // H4: Pular symlinks para evitar recursão infinita em links circulares
                if let Ok(meta) = fs::symlink_metadata(&path) {
                    if meta.file_type().is_symlink() {
                        continue;
                    }
                }
                unreadable += scan_directory(&path, base, catalog, exclude_set)?;
            } else {
                if let Ok(metadata) = entry.metadata() {
                    let modified_ms = metadata.modified()
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                        .duration_since(std::time::SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64;
                    let size = metadata.len();

                    if let Ok(relative) = path.strip_prefix(base) {
                        catalog.insert(relative.to_string_lossy().to_string(), FileState { modified_ms, size });
                    }
                }
            }
        }
    }
    Ok(unreadable)
}

/// Trava que impede o garbage collector de apagar blocos de um backup ainda em andamento.
///
/// Um backup deduplicado segura a trava **compartilhada** enquanto grava blocos e o
/// manifesto; o GC tenta a trava **exclusiva** e desiste se não conseguir. Sem isso, com
/// `max_concurrent_backups > 1` e destino compartilhado (o padrão), o GC de um job
/// apagava os blocos recém-gravados de outro job cujo manifesto ainda não existia,
/// deixando esse backup impossível de restaurar.
pub struct BlockLock(#[allow(dead_code)] fs::File);

fn open_block_lock_file(base_dest: &Path) -> Option<fs::File> {
    let _ = fs::create_dir_all(base_dest);
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(base_dest.join("blocks.lock"))
        .ok()
}

/// Segurada durante a gravação dos blocos. Vários backups podem segurá-la ao mesmo tempo.
pub fn lock_blocks_shared(base_dest: &Path) -> Option<BlockLock> {
    let file = open_block_lock_file(base_dest)?;
    fs2::FileExt::lock_shared(&file).ok()?;
    Some(BlockLock(file))
}

/// Usada pelo GC. Devolve `None` se algum backup estiver gravando blocos agora.
pub fn try_lock_blocks_exclusive(base_dest: &Path) -> Option<BlockLock> {
    let file = open_block_lock_file(base_dest)?;
    fs2::FileExt::try_lock_exclusive(&file).ok()?;
    Some(BlockLock(file))
}

impl Drop for BlockLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

/// Identifica **para onde** os blocos foram enviados, para que `cloud_index.json` não
/// confunda nuvens diferentes. Deriva do perfil em si (provedor + destino + pasta) em vez
/// do id do perfil, assim renomear o perfil não invalida o índice, mas trocar de nuvem ou
/// de pasta remota sim.
pub fn cloud_scope_key(cloud: &crate::models::CloudSettings, folder: &str) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}",
        cloud.provider.display(),
        cloud.endpoint,
        cloud.bucket,
        cloud.host,
        cloud.port,
        folder
    )
}


pub fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;
    if path.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    total += dir_size(&p);
                } else {
                    total += entry.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        }
    } else {
        total = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    total
}

pub fn calculate_total_storage(config: &crate::models::AppConfig) -> u64 {
    let mut total: u64 = 0;
    for job in &config.jobs {
        let base_dest = if job.use_global_destination {
            &config.global_settings.destination
        } else {
            &job.destination_path
        };
        if let Ok(entries) = std::fs::read_dir(base_dest) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if backup_belongs_to_job(&name, &job.name) {
                    let p = entry.path();
                    if p.is_dir() {
                        total += dir_size(&p);
                    } else {
                        total += entry.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
            }
        }
    }
    total
}

// M3: Helper extraído para eliminar duplicação de parsing de exclude_rules
pub fn build_exclude_set(rules: &str) -> Option<globset::GlobSet> {
    if rules.is_empty() {
        return None;
    }
    let mut builder = globset::GlobSetBuilder::new();
    for rule in rules.split(',') {
        let rule = rule.trim();
        if !rule.is_empty() {
            if let Ok(glob) = globset::Glob::new(rule) {
                builder.add(glob);
            }
        }
    }
    builder.build().ok()
}

// M8: Formatação de tamanho centralizada (elimina duplicação entre notifications.rs e app.rs)
pub fn format_size(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.2} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.2} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_backups_are_invisible_and_only_this_jobs_are_removed() {
        let d = tempfile::tempdir().unwrap();
        let mine = format!("{}Docs_20260101_120000", PARTIAL_PREFIX);
        let other = format!("{}Docs_2_20260101_120000", PARTIAL_PREFIX);
        fs::create_dir(d.path().join(&mine)).unwrap();
        fs::write(d.path().join(&other), b"x").unwrap();
        fs::create_dir(d.path().join("Docs_20260101_110000")).unwrap();
        assert!(!backup_belongs_to_job(&mine, "Docs"));

        remove_partial_backups(d.path(), "Docs");

        assert!(!d.path().join(&mine).exists());
        assert!(d.path().join(&other).exists());
        assert!(d.path().join("Docs_20260101_110000").exists());
    }

    #[test]
    fn format_size_bytes() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
    }

    #[test]
    fn only_a_different_known_account_counts_as_changed() {
        let mut catalog = FileCatalog::default();
        assert!(!catalog.account_changed("A"), "nothing known yet");
        catalog.account = "A".to_string();
        assert!(!catalog.account_changed("A"));
        assert!(catalog.account_changed("B"));
    }

    #[test]
    fn backup_belongs_to_job_accepts_own_valid_timestamp() {
        assert!(backup_belongs_to_job("Backup_20260114_153000", "Backup"));
        assert!(backup_belongs_to_job("Backup_20260114_153000.zip", "Backup"));
        assert!(backup_belongs_to_job("Backup_20260114_153000.manifest.json", "Backup"));
    }

    #[test]
    fn backup_belongs_to_job_rejects_other_job_name() {
        assert!(!backup_belongs_to_job("OutroJob_20260114_153000", "Backup"));
    }

    #[test]
    fn backup_belongs_to_job_rejects_prefix_collision_between_similar_job_names() {
        // "Backup_2" também começa com "Backup_", mas o restante não é um timestamp válido.
        assert!(!backup_belongs_to_job("Backup_2_20260114_153000", "Backup"));
        assert!(backup_belongs_to_job("Backup_2_20260114_153000", "Backup_2"));
    }

    #[test]
    fn backup_belongs_to_job_rejects_malformed_timestamp() {
        assert!(!backup_belongs_to_job("Backup_naoehdata", "Backup"));
        assert!(!backup_belongs_to_job("Backup_", "Backup"));
    }

    #[test]
    fn resolve_encryption_key_prefers_primary_over_fallback() {
        let k = resolve_encryption_key("senha_job", "senha_global").unwrap();
        assert!(k.is_some());
        let expected = crate::backup::encryption::derive_key("senha_job").unwrap();
        assert_eq!(k.unwrap(), expected);
    }

    #[test]
    fn resolve_encryption_key_falls_back_when_primary_empty() {
        let k = resolve_encryption_key("", "senha_global").unwrap();
        let expected = crate::backup::encryption::derive_key("senha_global").unwrap();
        assert_eq!(k.unwrap(), expected);
    }

    #[test]
    fn resolve_encryption_key_none_when_both_empty() {
        assert_eq!(resolve_encryption_key("", "").unwrap(), None);
    }

    #[test]
    fn resolve_dedup_compression_uses_job_value_when_not_global() {
        assert!(resolve_dedup_compression(false, true, false));
        assert!(!resolve_dedup_compression(false, false, true));
    }

    #[test]
    fn resolve_dedup_compression_uses_global_value_when_global() {
        assert!(resolve_dedup_compression(true, false, true));
        assert!(!resolve_dedup_compression(true, true, false));
    }

    #[test]
    fn safe_join_allows_normal_relative_paths() {
        let base = Path::new("C:\\dest");
        assert_eq!(safe_join(base, "docs/a.txt").unwrap(), base.join("docs/a.txt"));
        assert_eq!(safe_join(base, "a.txt").unwrap(), base.join("a.txt"));
    }

    #[test]
    fn safe_join_rejects_parent_dir_traversal() {
        let base = Path::new("C:\\dest");
        assert!(safe_join(base, "../evil.txt").is_err());
        assert!(safe_join(base, "docs/../../evil.txt").is_err());
        // No Windows a barra invertida separa pastas; no Linux "..\evil.txt" é só um nome
        // de arquivo, que fica dentro do destino.
        #[cfg(windows)]
        assert!(safe_join(base, "..\\evil.txt").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn safe_join_rejects_drive_absolute_paths() {
        let base = Path::new("C:\\dest");
        assert!(safe_join(base, "C:\\Windows\\System32\\evil.dll").is_err());
    }

    #[test]
    fn safe_join_strips_leading_slash_from_zip_style_entries() {
        // Entradas de zip às vezes vêm com barra inicial; deve continuar relativo a base.
        let base = Path::new("C:\\dest");
        assert_eq!(safe_join(base, "/docs/a.txt").unwrap(), base.join("docs/a.txt"));
    }

    #[test]
    fn format_size_kb_mb_gb_boundaries() {
        assert_eq!(format_size(1024), "1.00 KB");
        assert_eq!(format_size(1_048_576), "1.00 MB");
        assert_eq!(format_size(1_073_741_824), "1.00 GB");
    }

    #[test]
    fn build_exclude_set_empty_rules_is_none() {
        assert!(build_exclude_set("").is_none());
    }

    #[test]
    fn build_exclude_set_matches_glob_patterns() {
        let set = build_exclude_set("*.tmp, node_modules/**").unwrap();
        assert!(set.is_match("cache.tmp"));
        assert!(set.is_match("node_modules/pkg/index.js"));
        assert!(!set.is_match("src/main.rs"));
    }

    #[test]
    fn build_exclude_set_ignores_invalid_glob() {
        // Um padrão inválido não deve derrubar o parsing dos demais.
        let set = build_exclude_set("[invalid, *.log").unwrap();
        assert!(set.is_match("app.log"));
    }

    #[test]
    fn scan_directory_finds_nested_files_with_relative_paths() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("root.txt"), b"a").unwrap();
        fs::write(base.join("sub").join("nested.txt"), b"bb").unwrap();

        let mut catalog = HashMap::new();
        let unreadable = scan_directory(base, base, &mut catalog, &None).unwrap();

        assert_eq!(unreadable, 0, "uma arvore legivel nao deve reportar entradas puladas");
        assert_eq!(catalog.len(), 2);
        assert!(catalog.contains_key("root.txt"));
        let nested_key = catalog.keys().find(|k| k.contains("nested.txt")).expect("nested.txt deveria estar no catalogo");
        assert_eq!(catalog[nested_key].size, 2);
    }

    #[test]
    fn scan_directory_detects_a_change_within_the_same_second() {
        // H: a data era guardada em segundos. Duas edições no mesmo segundo, com o mesmo
        // tamanho, deixavam o catálogo idêntico e a segunda nunca entrava no backup.
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        fs::write(base.join("f.txt"), b"versao1").unwrap();

        let mut antes = HashMap::new();
        scan_directory(base, base, &mut antes, &None).unwrap();

        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(base.join("f.txt"), b"versao2").unwrap(); // mesmo tamanho

        let mut depois = HashMap::new();
        scan_directory(base, base, &mut depois, &None).unwrap();

        assert_eq!(antes["f.txt"].size, depois["f.txt"].size, "o teste so vale se o tamanho nao mudar");
        assert_ne!(antes, depois, "a alteracao dentro do mesmo segundo precisa ser detectada");
    }

    #[test]
    fn scan_directory_respects_exclude_set() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        fs::write(base.join("keep.txt"), b"a").unwrap();
        fs::write(base.join("skip.tmp"), b"a").unwrap();

        let exclude = build_exclude_set("*.tmp");
        let mut catalog = HashMap::new();
        scan_directory(base, base, &mut catalog, &exclude).unwrap();

        assert!(catalog.contains_key("keep.txt"));
        assert!(!catalog.contains_key("skip.tmp"));
    }

    #[test]
    fn scan_directory_on_nonexistent_dir_returns_empty_catalog() {
        let mut catalog = HashMap::new();
        let fake = Path::new("C:\\dir_que_nao_existe_xyz_teste");
        let result = scan_directory(fake, fake, &mut catalog, &None);
        assert!(result.is_ok());
        assert!(catalog.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn scan_directory_skips_symlinks_to_avoid_cycles() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        fs::create_dir_all(base.join("real")).unwrap();
        fs::write(base.join("real").join("f.txt"), b"a").unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();

        let mut catalog = HashMap::new();
        scan_directory(base, base, &mut catalog, &None).unwrap();

        // Deve encontrar o arquivo real uma vez só (via "real/f.txt"), nunca via "link/f.txt"
        assert_eq!(catalog.len(), 1);
        assert!(catalog.keys().next().unwrap().contains("real"));
    }
}
