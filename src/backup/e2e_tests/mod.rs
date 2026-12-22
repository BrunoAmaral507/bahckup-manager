//! Testes de ponta a ponta do motor de backup: executam `execute_backup` de verdade em
//! pastas temporárias, restauram o snapshot e comparam a árvore restaurada com a origem
//! byte a byte (SHA-256 por arquivo).
//!
//! - `local`: matriz de modos/formatos locais, retenção, verificação, dry run, logs e a
//!   resolução "usar global × valor do job". Roda no `cargo test` normal.
//! - `settings`: menus da TUI (Configurações Globais e formulário de job). `#[ignore]` —
//!   grava `config.json` na pasta de dados, então só roda numa instalação isolada
//!   (ver `isolated_data_dir_or_skip`).
//! - `special`: arquivo grande, VSS real (admin) e nuvem real (S3/Google Drive). `#[ignore]`.
//!
//! Variáveis de ambiente:
//! - `BAHMAN_E2E_ROOT`: pasta onde as árvores temporárias são criadas (padrão: temp do SO).
//! - `BAHMAN_E2E_ISOLATED=1`: confirma que o binário de teste está numa pasta isolada e
//!   pode gravar `config.json`/`secrets.dat` ao lado dele.

mod daemon;
mod local;
mod settings;
mod special;
mod telas;
mod tui;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::backup::{BackupOutcome, RestoreSnapshot};
use crate::database::LogEntry;
use crate::models::{
    BackupFormat, BackupMode, GFSConfig, GlobalSettings, JobCloudOption, JobConfig, JobVssOption,
    NotificationSettings, RetentionMode, ScheduleMode, UploadMode,
};

/// Os testes de banco (`database::tests`) apagam a tabela `Logs` inteira no setup; os
/// testes daqui leem logs por job. Os dois grupos compartilham a mesma trava para não se
/// atropelarem quando o `cargo test` roda em paralelo.
pub(super) fn db_lock() -> std::sync::MutexGuard<'static, ()> {
    let guard = crate::database::tests::TEST_DB_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    crate::database::init_db().unwrap();
    guard
}

pub(super) fn e2e_root() -> PathBuf {
    let root = std::env::var_os("BAHMAN_E2E_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    fs::create_dir_all(&root).unwrap();
    root
}

pub(super) fn workdir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("bahman-e2e-")
        .tempdir_in(e2e_root())
        .unwrap()
}

/// Retorna a pasta de dados se o binário estiver rodando numa instalação isolada
/// (`BAHMAN_E2E_ISOLATED=1`); senão imprime o motivo e retorna `None` para o teste pular.
pub(super) fn isolated_data_dir_or_skip(test: &str) -> Option<PathBuf> {
    if std::env::var("BAHMAN_E2E_ISOLATED").as_deref() != Ok("1") {
        eprintln!("[{}] pulado: defina BAHMAN_E2E_ISOLATED=1 e rode o binário de teste numa pasta isolada", test);
        return None;
    }
    Some(crate::system::get_data_dir())
}

/// Serializa todo teste que grava `config.json` na pasta de dados: `settings`, as telas
/// que salvam e o daemon rodam no mesmo binário e compartilham esse arquivo.
pub(super) fn config_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Remove o catálogo incremental do job (gravado na pasta de dados) ao sair do teste.
pub(super) struct CatalogGuard(pub String);

impl Drop for CatalogGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(crate::system::get_data_dir().join(format!("catalog_{}.json", self.0)));
    }
}

pub(super) fn global_settings(dest: &Path) -> GlobalSettings {
    fs::create_dir_all(dest).unwrap();
    GlobalSettings {
        destination: dest.to_string_lossy().to_string(),
        interval_seconds: 3600,
        retention_limit: 50,
        run_delayed_backups: false,
        language: crate::i18n::Language::PtBr,
        timezone: "UTC".to_string(),
        global_cloud_profile: None,
        ipc_port: 51423,
        use_vss: false,
        encryption_key: String::new(),
        enable_compression: false,
        notifications: NotificationSettings::default(),
        verify_interval_hours: 0,
        retention_mode: RetentionMode::Simple,
        gfs_config: GFSConfig { keep_daily: 7, keep_weekly: 4, keep_monthly: 12 },
        last_seen_version: String::new(),
        debug_log: false,
        check_updates: true,
        cloud_folder_name: "BahckupManager".to_string(),
        upload_mode: UploadMode::StagingLocal,
        max_concurrent_backups: 3,
        low_priority_backups: true,
    }
}

/// Job com todos os valores próprios (nenhum `use_global_*`), sem nuvem e sem VSS.
/// Cria a pasta de destino, como acontece quando o usuário escolhe uma pasta existente
/// (o caso de destino inexistente tem teste próprio: `e2e_zip_to_new_destination_folder`).
pub(super) fn job(name: &str, src: &Path, dest: &Path, mode: BackupMode, format: BackupFormat) -> JobConfig {
    fs::create_dir_all(dest).unwrap();
    JobConfig {
        job_id: uuid::Uuid::new_v4().to_string(),
        name: name.to_string(),
        source_path: src.to_string_lossy().to_string(),
        destination_path: dest.to_string_lossy().to_string(),
        enable_compression: format == BackupFormat::Zip,
        backup_format: format,
        backup_mode: mode,
        retention_limit: 50,
        interval_seconds: 3600,
        is_enabled: true,
        enable_notifications: false,
        use_global_interval: false,
        use_global_destination: false,
        use_global_limit: false,
        use_global_cloud_folder: false,
        cloud_folder_name: String::new(),
        cloud_option: JobCloudOption::None,
        use_global_upload_mode: false,
        upload_mode: UploadMode::StagingLocal,
        vss_option: JobVssOption::Disabled,
        use_global_encryption: false,
        encryption_key: String::new(),
        retention_mode: RetentionMode::Simple,
        gfs_config: GFSConfig { keep_daily: 7, keep_weekly: 4, keep_monthly: 12 },
        use_global_compression: false,
        last_backup_time: None,
        next_backup_time: None,
        schedule_mode: ScheduleMode::Interval,
        cron_expression: String::new(),
        exclude_rules: String::new(),
        last_verify_time: None,
    }
}

fn write(path: &Path, data: &[u8]) {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(path, data).unwrap();
}

pub(super) fn pseudo_random(len: usize, seed: u64) -> Vec<u8> {
    use rand::{RngCore, SeedableRng};
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let mut buf = vec![0u8; len];
    rng.fill_bytes(&mut buf);
    buf
}

/// Árvore de origem com os casos que costumam quebrar backup: arquivo vazio, acento e
/// espaço no nome, aninhamento profundo, binário maior que dois blocos de dedup (4 MB),
/// além de arquivos/pastas que as regras de exclusão devem filtrar.
pub(super) fn make_source(root: &Path) -> PathBuf {
    let src = root.join("origem");
    write(&src.join("a.txt"), b"conteudo original de a\n");
    write(&src.join("vazio.dat"), b"");
    write(&src.join("sub").join("ação e espaço.txt"), "texto com acentuação: ção ã é".as_bytes());
    write(&src.join("sub").join("deep").join("nested").join("n.bin"), &pseudo_random(100 * 1024, 1));
    write(&src.join("grande.bin"), &pseudo_random(9 * 1024 * 1024 + 123, 2));
    write(&src.join("lixo.tmp"), b"temporario");
    write(&src.join("sub").join("x.tmp"), b"temporario 2");
    write(&src.join("excluir").join("dentro.txt"), b"nao deveria ir com a regra de exclusao");
    src
}

pub(super) fn tree_hashes(root: &Path) -> BTreeMap<String, String> {
    use sha2::{Digest, Sha256};
    let mut out = BTreeMap::new();
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // Em streaming: o teste de arquivo grande compara arquivos de vários GB.
        let mut hasher = Sha256::new();
        let mut file = fs::File::open(entry.path()).unwrap();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = std::io::Read::read(&mut file, &mut buf).unwrap();
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let hash: String = hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect();
        out.insert(rel, hash);
    }
    out
}

pub(super) fn without(mut tree: BTreeMap<String, String>, excluded: &[&str]) -> BTreeMap<String, String> {
    tree.retain(|k, _| !excluded.iter().any(|e| k == e || k.starts_with(&format!("{}/", e))));
    tree
}

pub(super) struct RunResult {
    pub outcome: anyhow::Result<BackupOutcome>,
    pub messages: Vec<String>,
}

impl RunResult {
    pub fn ok(&self) -> &BackupOutcome {
        match &self.outcome {
            Ok(o) => o,
            Err(e) => panic!("backup falhou: {}\nmensagens:\n{}", e, self.messages.join("\n")),
        }
    }

    pub fn has_message(&self, needle: &str) -> bool {
        self.messages.iter().any(|m| m.contains(needle))
    }
}

pub(super) async fn run(job: &JobConfig, gs: &GlobalSettings) -> RunResult {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let outcome = crate::backup::execute_backup(job, gs, &tx).await;
    drop(tx);
    let mut messages = Vec::new();
    while let Ok(m) = rx.try_recv() {
        messages.push(m);
    }
    RunResult { outcome, messages }
}

/// O nome do snapshot usa timestamp com resolução de segundos; duas execuções do mesmo
/// job dentro do mesmo segundo colidiriam.
pub(super) async fn next_second() {
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
}

/// Logs do job no `history.db`. O registro de `SKIPPED` é feito em `spawn_blocking` sem
/// `await`, então espera até `expected` entradas aparecerem (até 3 s).
pub(super) fn logs_for(job_id: &str, expected: usize) -> Vec<LogEntry> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let logs: Vec<LogEntry> = crate::database::get_logs(100_000)
            .unwrap()
            .into_iter()
            .filter(|l| l.job_id == job_id)
            .collect();
        if logs.len() >= expected || std::time::Instant::now() > deadline {
            // get_logs ordena do mais novo para o mais antigo; devolve em ordem cronológica.
            return logs.into_iter().rev().collect();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

pub(super) fn snapshots(dest: &Path, job: &JobConfig) -> Vec<RestoreSnapshot> {
    crate::backup::discover_snapshots(dest, &job.name)
}

pub(super) fn derive(key: &str) -> Option<[u8; 32]> {
    crate::backup::utils::resolve_encryption_key(key, "").unwrap()
}

/// Restaura e devolve a pasta onde os arquivos ficaram. A restauração de snapshot em
/// pasta cria uma subpasta com o nome do snapshot dentro do destino (Zip e Dedup
/// extraem direto no destino) — ver `local::e2e_folder_restore_lands_in_chosen_folder`.
pub(super) fn restore(snapshot: &RestoreSnapshot, into: &Path, key: Option<&[u8; 32]>, compressed: bool) -> Result<PathBuf, String> {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    crate::backup::execute_restore_set(std::slice::from_ref(snapshot), into, key, compressed, &tx)?;
    let nested = into.join(&snapshot.display_name);
    if snapshot.kind == crate::backup::SnapshotKind::Folder && nested.is_dir() {
        Ok(nested)
    } else {
        Ok(into.to_path_buf())
    }
}

/// Restaura o snapshot mais recente numa pasta nova e devolve a árvore restaurada.
pub(super) fn restore_latest(dest: &Path, job: &JobConfig, out: &Path, key: Option<&str>, compressed: bool) -> BTreeMap<String, String> {
    let snaps = snapshots(dest, job);
    assert!(!snaps.is_empty(), "nenhum snapshot encontrado em {:?}", dest);
    let key = key.and_then(derive);
    let root = restore(&snaps[0], out, key.as_ref(), compressed).unwrap_or_else(|e| panic!("restauração falhou: {}", e));
    tree_hashes(&root)
}

pub(super) fn count_files(dir: &Path) -> usize {
    fs::read_dir(dir).map(|e| e.flatten().count()).unwrap_or(0)
}
