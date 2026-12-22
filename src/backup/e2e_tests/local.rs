//! Matriz de backup local: backup real → restauração → comparação byte a byte, mais logs,
//! retenção, verificação de integridade, dry run e a resolução "usar global × job".

use std::fs;
use std::path::Path;

use super::*;
use crate::backup::SnapshotKind;
use crate::models::{BackupFormat, BackupMode, JobVssOption, RetentionMode};

fn modify_source(src: &Path) {
    // Tamanho diferente: a detecção de mudança usa (mtime em segundos, tamanho).
    fs::write(src.join("a.txt"), b"conteudo ALTERADO de a, agora maior\n").unwrap();
    fs::write(src.join("novo.txt"), b"arquivo novo").unwrap();
}

fn assert_trees_eq(restored: &BTreeMap<String, String>, expected: &BTreeMap<String, String>, ctx: &str) {
    if restored != expected {
        let missing: Vec<_> = expected.keys().filter(|k| !restored.contains_key(*k)).collect();
        let extra: Vec<_> = restored.keys().filter(|k| !expected.contains_key(*k)).collect();
        let differ: Vec<_> = expected
            .iter()
            .filter(|(k, v)| restored.get(*k).is_some_and(|r| r != *v))
            .map(|(k, _)| k)
            .collect();
        panic!("[{}] árvore restaurada difere da origem\nfaltando: {:?}\nsobrando: {:?}\nconteúdo diferente: {:?}", ctx, missing, extra, differ);
    }
}

async fn full_roundtrip(format: BackupFormat) {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Full", &src, &dest, BackupMode::Full, format.clone());
    let _c = CatalogGuard(j.job_id.clone());

    let r = run(&j, &gs).await;
    assert_eq!(r.ok().status, "SUCCESS");
    assert!(r.has_message("Destino final gerado"));

    let snaps = snapshots(&dest, &j);
    assert_eq!(snaps.len(), 1);
    let expected_kind = if format == BackupFormat::Zip { SnapshotKind::Zip } else { SnapshotKind::Folder };
    assert_eq!(snaps[0].kind, expected_kind);

    let restored = restore_latest(&dest, &j, &w.path().join("restaurado"), None, false);
    assert_trees_eq(&restored, &tree_hashes(&src), "Full");

    // Full não usa catálogo: a 2ª execução sem mudanças gera outro snapshot completo.
    next_second().await;
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");
    assert_eq!(snapshots(&dest, &j).len(), 2);

    let logs = logs_for(&j.job_id, 2);
    assert_eq!(logs.len(), 2, "cada execução deve gerar exatamente 1 log");
    assert!(logs.iter().all(|l| l.status == "SUCCESS" && l.error_message.is_none()));
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_full_folder() {
    full_roundtrip(BackupFormat::Folder).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_full_zip() {
    full_roundtrip(BackupFormat::Zip).await;
}

async fn incremental(format: BackupFormat) {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Incr", &src, &dest, BackupMode::IncrementalFile, format);
    let _c = CatalogGuard(j.job_id.clone());

    // 1ª execução: tudo.
    let r1 = run(&j, &gs).await;
    assert_eq!(r1.ok().status, "SUCCESS");
    let total = tree_hashes(&src).len();
    assert!(r1.has_message(&format!("Backup Incremental: {} arquivos", total)), "mensagens: {:?}", r1.messages);

    // 2ª execução: só o alterado e o novo.
    next_second().await;
    modify_source(&src);
    let r2 = run(&j, &gs).await;
    assert_eq!(r2.ok().status, "SUCCESS");
    assert!(r2.has_message("Backup Incremental: 2 arquivos"), "mensagens: {:?}", r2.messages);

    let snaps = snapshots(&dest, &j);
    assert_eq!(snaps.len(), 2);
    let delta_root = restore(&snaps[0], &w.path().join("delta"), None, false).unwrap();
    let delta_tree = tree_hashes(&delta_root);
    assert_eq!(delta_tree.keys().cloned().collect::<Vec<_>>(), vec!["a.txt".to_string(), "novo.txt".to_string()]);

    // Base + delta, aplicados em ordem, reconstroem a origem atual.
    let base_root = restore(&snaps[1], &w.path().join("base"), None, false).unwrap();
    let mut rebuilt = tree_hashes(&base_root);
    rebuilt.extend(delta_tree);
    assert_trees_eq(&rebuilt, &tree_hashes(&src), "Incremental base+delta");

    // 3ª execução sem mudanças: SKIPPED, sem snapshot novo.
    next_second().await;
    let r3 = run(&j, &gs).await;
    let o3 = r3.ok();
    assert_eq!(o3.status, "SKIPPED");
    assert_eq!(o3.size_bytes, 0);
    assert_eq!(snapshots(&dest, &j).len(), 2);

    let logs = logs_for(&j.job_id, 3);
    let statuses: Vec<_> = logs.iter().map(|l| l.status.as_str()).collect();
    assert_eq!(statuses, vec!["SUCCESS", "SUCCESS", "SKIPPED"]);
    assert_eq!(logs[2].backup_size_bytes, 0);
    assert_eq!(logs[2].error_message.as_deref(), Some("Nenhuma alteração"));
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_incremental_folder() {
    incremental(BackupFormat::Folder).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_incremental_zip() {
    incremental(BackupFormat::Zip).await;
}

async fn smart_full(format: BackupFormat) {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Smart", &src, &dest, BackupMode::SmartFull, format);
    let _c = CatalogGuard(j.job_id.clone());

    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");
    next_second().await;
    assert_eq!(run(&j, &gs).await.ok().status, "SKIPPED", "sem mudanças o SmartFull deve pular");

    next_second().await;
    modify_source(&src);
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");
    assert_eq!(snapshots(&dest, &j).len(), 2);

    // O snapshot novo é completo (não só o delta).
    let restored = restore_latest(&dest, &j, &w.path().join("restaurado"), None, false);
    assert_trees_eq(&restored, &tree_hashes(&src), "SmartFull");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_smart_full_folder() {
    smart_full(BackupFormat::Folder).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_smart_full_zip() {
    smart_full(BackupFormat::Zip).await;
}

async fn dedup(compress: bool, key: Option<&str>) {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("Dedup", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.enable_compression = compress;
    j.encryption_key = key.unwrap_or("").to_string();
    let _c = CatalogGuard(j.job_id.clone());
    let ctx = format!("Dedup compress={} key={}", compress, key.is_some());

    let r1 = run(&j, &gs).await;
    assert_eq!(r1.ok().status, "SUCCESS", "[{}]", ctx);
    let snaps = snapshots(&dest, &j);
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].kind, SnapshotKind::DeduplicatedBlock);
    let blocks_dir = dest.join("blocks");
    let blocks_after_1 = count_files(&blocks_dir);
    assert!(blocks_after_1 > 0);

    let restored = restore_latest(&dest, &j, &w.path().join("r1"), key, compress);
    assert_trees_eq(&restored, &tree_hashes(&src), &ctx);

    // Mudança pequena num arquivo grande: só os blocos afetados são novos.
    next_second().await;
    let mut big = fs::read(src.join("grande.bin")).unwrap();
    let n = big.len();
    big[n - 10..].copy_from_slice(b"0123456789");
    fs::write(src.join("grande.bin"), &big).unwrap();
    modify_source(&src);
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS", "[{}]", ctx);
    let new_blocks = count_files(&blocks_dir) - blocks_after_1;
    assert!(new_blocks <= 3, "[{}] esperava ≤3 blocos novos (último bloco do grande + a.txt + novo.txt), vieram {}", ctx, new_blocks);

    let restored = restore_latest(&dest, &j, &w.path().join("r2"), key, compress);
    assert_trees_eq(&restored, &tree_hashes(&src), &ctx);

    // Senha errada (ou nenhuma) não pode devolver o conteúdo. Se a restauração retorna
    // erro ou não sinaliza nada é coberto em `e2e_dedup_wrong_password_reports_error`.
    if key.is_some() {
        let snaps = snapshots(&dest, &j);
        let wrong = derive("senha-errada");
        assert!(leaked(&snaps[0], &w.path().join("r-errada"), wrong.as_ref(), compress, &tree_hashes(&src)).is_empty(), "[{}] senha errada restaurou arquivos", ctx);
        assert!(leaked(&snaps[0], &w.path().join("r-sem"), None, compress, &tree_hashes(&src)).is_empty(), "[{}] restaurou sem senha", ctx);
    }

    // Verificação de integridade: íntegro → corrompido → ausente.
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let report = crate::backup::verify::verify_job_integrity(&j, &gs, &tx).unwrap();
    assert!(report.is_healthy(), "[{}] {:?}", ctx, report);
    assert_eq!(report.ok_blocks, report.total_blocks);

    let manifest = &snapshots(&dest, &j)[0].path;
    let manifest: crate::backup::deduplication::BlockManifest = serde_json::from_str(&fs::read_to_string(manifest).unwrap()).unwrap();
    let mut referenced: Vec<String> = manifest.files.values().flat_map(|f| f.blocks.clone()).collect();
    referenced.sort();
    referenced.dedup();
    let victim = blocks_dir.join(&referenced[0]);
    let mut data = fs::read(&victim).unwrap();
    let mid = data.len() / 2;
    data[mid] ^= 0xFF;
    fs::write(&victim, &data).unwrap();
    fs::remove_file(blocks_dir.join(&referenced[1])).unwrap();

    let report = crate::backup::verify::verify_job_integrity(&j, &gs, &tx).unwrap();
    assert_eq!(report.corrupt_blocks, vec![referenced[0].clone()], "[{}]", ctx);
    assert_eq!(report.missing_blocks, vec![referenced[1].clone()], "[{}]", ctx);
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_plain() {
    dedup(false, None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_compressed() {
    dedup(true, None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_encrypted() {
    dedup(false, Some("senha-do-job-123")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_compressed_encrypted() {
    dedup(true, Some("senha-do-job-123")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_exclude_rules_apply_to_every_mode() {
    let _db = db_lock();
    for (mode, format) in [
        (BackupMode::Full, BackupFormat::Folder),
        (BackupMode::Full, BackupFormat::Zip),
        (BackupMode::DeduplicatedBlock, BackupFormat::Folder),
        (BackupMode::IncrementalFile, BackupFormat::Folder),
    ] {
        let w = workdir();
        let src = make_source(w.path());
        let dest = w.path().join("destino");
        let gs = global_settings(&dest);
        let mut j = job("Excl", &src, &dest, mode.clone(), format.clone());
        j.exclude_rules = "*.tmp, excluir".to_string();
        let _c = CatalogGuard(j.job_id.clone());

        run(&j, &gs).await.ok();
        let restored = restore_latest(&dest, &j, &w.path().join("r"), None, false);
        let expected = without(tree_hashes(&src), &["lixo.tmp", "sub/x.tmp", "excluir"]);
        assert_trees_eq(&restored, &expected, &format!("exclusão {:?}/{:?}", mode, format));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_simple_retention_keeps_newest() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("Ret", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    j.retention_limit = 2;
    let _c = CatalogGuard(j.job_id.clone());

    let mut names = Vec::new();
    for _ in 0..3 {
        run(&j, &gs).await.ok();
        names.push(snapshots(&dest, &j)[0].display_name.clone());
        next_second().await;
    }
    let left: Vec<_> = snapshots(&dest, &j).into_iter().map(|s| s.display_name).collect();
    assert_eq!(left, vec![names[2].clone(), names[1].clone()], "deveria manter os 2 mais novos");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_gfs_retention_keeps_one_per_day() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("Gfs", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.retention_mode = RetentionMode::GFS;
    j.gfs_config = GFSConfig { keep_daily: 1, keep_weekly: 0, keep_monthly: 0 };
    let _c = CatalogGuard(j.job_id.clone());

    let mut last = String::new();
    for _ in 0..3 {
        run(&j, &gs).await.ok();
        last = snapshots(&dest, &j)[0].display_name.clone();
        next_second().await;
    }
    let left: Vec<_> = snapshots(&dest, &j).into_iter().map(|s| s.display_name).collect();
    assert_eq!(left, vec![last], "GFS diário=1 deve manter só o mais novo do dia");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dry_run_reports_changes() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Dry", &src, &dest, BackupMode::IncrementalFile, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());

    let before = crate::backup::run_dry_run(&j, &gs, &[]).unwrap();
    assert_eq!(before.new_files.len(), tree_hashes(&src).len(), "sem catálogo, tudo é novo");
    assert_eq!(before.next_full_in, Some(0), "the first one copies everything");

    run(&j, &gs).await.ok();
    next_second().await;
    modify_source(&src);
    fs::remove_file(src.join("vazio.dat")).unwrap();

    let report = crate::backup::run_dry_run(&j, &gs, &[]).unwrap();
    assert_eq!(report.new_files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), vec!["novo.txt"]);
    assert_eq!(report.modified_files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), vec!["a.txt"]);
    assert_eq!(report.deleted_files, vec!["vazio.dat".to_string()]);
    let mut j3 = j.clone();
    j3.retention_limit = 3;
    assert_eq!(crate::backup::run_dry_run(&j3, &gs, &[]).unwrap().next_full_in, Some(2));
    assert_eq!(snapshots(&dest, &j).len(), 1, "dry run não pode gravar nada");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_missing_source_fails_clearly() {
    let _db = db_lock();
    let w = workdir();
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Sumiu", &w.path().join("nao-existe"), &dest, BackupMode::Full, BackupFormat::Folder);
    let r = run(&j, &gs).await;
    let err = r.outcome.err().expect("origem inexistente deveria falhar").to_string();
    assert!(err.contains("origem"), "mensagem pouco clara: {}", err);
    assert!(snapshots(&dest, &j).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_vss_enabled_still_backs_up() {
    // Sem admin: VSS falha e o backup cai para cópia normal. Com admin: VSS real.
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("Vss", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.vss_option = JobVssOption::Enabled;
    let _c = CatalogGuard(j.job_id.clone());

    let r = run(&j, &gs).await;
    assert_eq!(r.ok().status, "SUCCESS");
    assert!(r.has_message("Tentando criar Volume Shadow Copy"));
    // Rodando elevado o VSS sai; sem elevação o backup segue sem cópia-sombra, e nos dois
    // casos tem de dizer qual dos dois foi. O texto do segundo caso também vai para o
    // histórico do job, justamente para o usuário não descobrir isso só na restauração.
    assert!(
        r.has_message("VSS criado com sucesso") || r.has_message("sem cópia-sombra (VSS)"),
        "{:?}",
        r.messages
    );
    let restored = restore_latest(&dest, &j, &w.path().join("r"), None, false);
    assert_trees_eq(&restored, &tree_hashes(&src), "VSS");
}

// ---------------------------------------------------------------------------------------
// Logs: tamanho e duração registrados para cada modo
// ---------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn e2e_logs_record_size_and_duration_for_every_mode() {
    let _db = db_lock();
    let mut failures = Vec::new();
    for (mode, format) in [
        (BackupMode::Full, BackupFormat::Folder),
        (BackupMode::Full, BackupFormat::Zip),
        (BackupMode::IncrementalFile, BackupFormat::Folder),
        (BackupMode::IncrementalFile, BackupFormat::Zip),
        (BackupMode::SmartFull, BackupFormat::Folder),
        (BackupMode::SmartFull, BackupFormat::Zip),
        (BackupMode::DeduplicatedBlock, BackupFormat::Folder),
    ] {
        let w = workdir();
        let src = make_source(w.path());
        let dest = w.path().join("destino");
        let gs = global_settings(&dest);
        let j = job("Log", &src, &dest, mode.clone(), format.clone());
        let _c = CatalogGuard(j.job_id.clone());

        let r = run(&j, &gs).await;
        let o = r.ok();
        let log = logs_for(&j.job_id, 1).pop().unwrap();
        assert_eq!(log.status, "SUCCESS");
        assert_eq!(log.duration_ms as u64, o.duration_ms, "duração do log ≠ duração medida");
        if log.backup_size_bytes <= 0 {
            failures.push(format!("{:?}/{:?}: backup_size_bytes = {}", mode, format, log.backup_size_bytes));
        }
    }
    assert!(failures.is_empty(), "logs sem tamanho do backup:\n{}", failures.join("\n"));
}

// ---------------------------------------------------------------------------------------
// Configuração: "usar global" × valor próprio do job
// ---------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn e2e_setting_destination_global_vs_job() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let global_dest = w.path().join("destino-global");
    let job_dest = w.path().join("destino-job");
    let gs = global_settings(&global_dest);

    let mut j = job("Dest", &src, &job_dest, BackupMode::Full, BackupFormat::Zip);
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&job_dest, &j).len(), 1);
    assert!(snapshots(&global_dest, &j).is_empty());

    next_second().await;
    j.use_global_destination = true;
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&global_dest, &j).len(), 1);
    assert_eq!(snapshots(&job_dest, &j).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_setting_retention_limit_and_mode_global_vs_job() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut gs = global_settings(&dest);
    gs.retention_limit = 1;

    let mut j = job("Lim", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    j.retention_limit = 5;
    for _ in 0..2 {
        run(&j, &gs).await.ok();
        next_second().await;
    }
    assert_eq!(snapshots(&dest, &j).len(), 2, "limite do job (5) deveria valer");

    j.use_global_limit = true;
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&dest, &j).len(), 1, "limite global (1) deveria valer");

    // O modo de retenção também segue `use_global_limit`.
    next_second().await;
    gs.retention_limit = 50;
    gs.retention_mode = RetentionMode::GFS;
    gs.gfs_config = GFSConfig { keep_daily: 1, keep_weekly: 0, keep_monthly: 0 };
    run(&j, &gs).await.ok();
    next_second().await;
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&dest, &j).len(), 1, "GFS global (diário=1) deveria valer");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_setting_compression_global_vs_job() {
    let _db = db_lock();
    let zstd_magic = [0x28u8, 0xB5, 0x2F, 0xFD];
    for (use_global, job_value, global_value) in [(false, true, false), (true, false, true), (true, true, false)] {
        let w = workdir();
        let src = w.path().join("origem");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("texto.txt"), "repetitivo ".repeat(10_000)).unwrap();
        let dest = w.path().join("destino");
        let mut gs = global_settings(&dest);
        gs.enable_compression = global_value;
        let mut j = job("Comp", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
        j.use_global_compression = use_global;
        j.enable_compression = job_value;
        let _c = CatalogGuard(j.job_id.clone());

        run(&j, &gs).await.ok();
        let expected = if use_global { global_value } else { job_value };
        let block = fs::read_dir(dest.join("blocks")).unwrap().flatten().next().unwrap().path();
        let data = fs::read(block).unwrap();
        assert_eq!(data.starts_with(&zstd_magic), expected, "use_global={} job={} global={}", use_global, job_value, global_value);
        let restored = restore_latest(&dest, &j, &w.path().join("r"), None, expected);
        assert_eq!(restored, tree_hashes(&src));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_setting_encryption_global_key_is_used() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut gs = global_settings(&dest);
    gs.encryption_key = "chave-global".to_string();
    let mut j = job("EncG", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.use_global_encryption = true;
    let _c = CatalogGuard(j.job_id.clone());

    run(&j, &gs).await.ok();
    let snaps = snapshots(&dest, &j);
    assert!(leaked(&snaps[0], &w.path().join("sem"), None, false, &tree_hashes(&src)).is_empty(), "sem chave não deveria restaurar nada");
    let restored = restore_latest(&dest, &j, &w.path().join("r"), Some("chave-global"), false);
    assert_eq!(restored, tree_hashes(&src));
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_setting_encryption_use_global_ignores_stale_job_key() {
    // Job marcado como "usar chave global", mas com uma chave própria antiga guardada
    // (ex.: o usuário trocou de "própria" para "global" no formulário). O esperado é que
    // a chave global seja usada.
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let mut gs = global_settings(&dest);
    gs.encryption_key = "chave-global".to_string();
    let mut j = job("EncStale", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.use_global_encryption = true;
    j.encryption_key = "chave-antiga-do-job".to_string();
    let _c = CatalogGuard(j.job_id.clone());

    run(&j, &gs).await.ok();
    let snaps = snapshots(&dest, &j);
    let global = derive("chave-global");
    // Compara o conteúdo: `execute_restore` devolve Ok mesmo quando nenhum bloco abre.
    let opened = restore(&snaps[0], &w.path().join("r"), global.as_ref(), false).map(|root| tree_hashes(&root));
    assert_eq!(opened.ok(), Some(tree_hashes(&src)), "com use_global_encryption=true a chave global deveria abrir o backup (o job usou a chave própria antiga)");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_setting_vss_option_global_vs_job() {
    let _db = db_lock();
    for (option, global_vss, expect_attempt) in [
        (JobVssOption::Global, false, false),
        (JobVssOption::Global, true, true),
        (JobVssOption::Disabled, true, false),
        (JobVssOption::Enabled, false, true),
    ] {
        let w = workdir();
        let src = make_source(w.path());
        let dest = w.path().join("destino");
        let mut gs = global_settings(&dest);
        gs.use_vss = global_vss;
        let mut j = job("VssOpt", &src, &dest, BackupMode::Full, BackupFormat::Zip);
        j.vss_option = option.clone();

        let r = run(&j, &gs).await;
        r.ok();
        assert_eq!(r.has_message("Tentando criar Volume Shadow Copy"), expect_attempt, "{:?} com VSS global={}", option, global_vss);
    }
}

/// Restaura ignorando o resultado e devolve os arquivos restaurados com o conteúdo
/// original legível (texto puro igual ao da origem). Arquivos com lixo cifrado não contam.
fn leaked(snapshot: &crate::backup::RestoreSnapshot, out: &Path, key: Option<&[u8; 32]>, compressed: bool, original: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let _ = restore(snapshot, out, key, compressed);
    // Arquivo vazio não tem blocos nem conteúdo a proteger; só conta o que tem dados.
    let mut tree = if out.exists() { tree_hashes(out) } else { BTreeMap::new() };
    tree.retain(|k, h| h != EMPTY_SHA256 && original.get(k) == Some(h));
    tree
}

// ---------------------------------------------------------------------------------------
// Comportamentos que a TUI depende para avisar o usuário corretamente
// ---------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_wrong_password_reports_error() {
    // A tela de restauração mostra "sucesso" sempre que `execute_restore` devolve Ok.
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("Senha", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.encryption_key = "senha-certa".to_string();
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();

    let snaps = snapshots(&dest, &j);
    let wrong = derive("senha-errada");
    let res = restore(&snaps[0], &w.path().join("r"), wrong.as_ref(), false);
    assert!(res.is_err(), "senha errada: nenhum arquivo foi restaurado, mas a restauração retornou Ok (a TUI mostra sucesso)");
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_without_password_does_not_write_garbage() {
    // Backup cifrado sem compressão restaurado sem senha: os blocos cifrados são gravados
    // como se fossem o arquivo (lixo com o nome certo) e a restauração devolve Ok.
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("Lixo", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.encryption_key = "senha-certa".to_string();
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();

    let out = w.path().join("r");
    let res = restore(&snapshots(&dest, &j)[0], &out, None, false);
    let original = tree_hashes(&src);
    let garbage: Vec<_> = tree_hashes(&out).into_iter().filter(|(k, h)| original.get(k).is_some_and(|o| o != h)).map(|(k, _)| k).collect();
    assert!(garbage.is_empty() && res.is_err(), "restaurar sem senha retornou {:?} e gravou {} arquivo(s) com conteúdo cifrado: {:?}", res.map(|_| ()), garbage.len(), garbage);
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_folder_restore_lands_in_chosen_folder() {
    // Zip e Dedup extraem os arquivos direto na pasta escolhida; Pasta deveria fazer igual.
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Onde", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    run(&j, &gs).await.ok();

    let out = w.path().join("escolhida");
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    crate::backup::execute_restore_set(&snapshots(&dest, &j)[..1], &out, None, false, &tx).unwrap();
    assert!(out.join("a.txt").exists(), "arquivos ficaram em {:?} em vez da pasta escolhida", fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_zip_to_new_destination_folder() {
    // Destino digitado que ainda não existe: o modo Pasta cria; o Zip deveria criar também.
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino-novo").join("sub");
    let gs = global_settings(&w.path().join("global"));
    let mut j = job("Novo", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    fs::remove_dir_all(w.path().join("destino-novo")).unwrap();
    j.destination_path = dest.to_string_lossy().to_string();
    let r = run(&j, &gs).await;
    assert!(r.outcome.is_ok(), "Zip para pasta inexistente falhou: {}", r.outcome.as_ref().err().unwrap());
}

/// H: um arquivo que não pôde ser lido (travado por outro programa) entrava no catálogo
/// como se tivesse sido salvo. O backup seguinte então concluía "nenhuma alteração",
/// registrava SKIPPED, e o arquivo nunca mais entrava em backup nenhum — com o histórico
/// todo verde. Aqui o arquivo é travado de verdade (share_mode 0 do Windows).
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn e2e_locked_file_is_retried_in_the_next_backup() {
    use std::os::windows::fs::OpenOptionsExt;

    let _db = db_lock();
    let w = workdir();
    let src = w.path().join("origem");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("livre.txt"), b"arquivo normal").unwrap();
    fs::write(src.join("travado.txt"), b"arquivo em uso por outro programa").unwrap();

    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Travado", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());

    let catalog_path = crate::system::get_data_dir().join(format!("catalog_{}.json", j.job_id));
    let _ = fs::remove_file(&catalog_path);

    // share_mode(0): ninguém mais consegue abrir o arquivo enquanto este handle existir.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(src.join("travado.txt"))
        .unwrap();

    let r1 = run(&j, &gs).await;
    assert_eq!(r1.ok().status, "PARTIAL", "um arquivo ilegível não pode virar SUCCESS");
    assert_eq!(r1.ok().partial_failures, 1);

    let catalog: crate::backup::FileCatalog =
        serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
    assert!(catalog.files.contains_key("livre.txt"));
    assert!(
        !catalog.files.contains_key("travado.txt"),
        "o arquivo que falhou não pode ficar no catálogo como se tivesse sido salvo"
    );

    // Liberado o arquivo, o backup seguinte precisa pegá-lo — e não dizer "nada mudou".
    drop(lock);
    next_second().await;
    let r2 = run(&j, &gs).await;
    assert_ne!(r2.ok().status, "SKIPPED", "o backup seguinte não pode pular o arquivo que faltou");
    assert_eq!(r2.ok().status, "SUCCESS");

    let restored = restore_latest(&dest, &j, &w.path().join("restaurado"), None, false);
    assert!(
        restored.contains_key("travado.txt"),
        "o arquivo antes travado precisa estar no backup novo"
    );
}

/// Trocar senha ou compressão com backups já feitos: cada snapshot tem de abrir inteiro com
/// a configuração da época dele. Antes, o backup novo reaproveitava blocos gravados com a
/// configuração antiga e não abria com senha nenhuma, embora terminasse "SUCCESS".
#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_trocar_senha_ou_compressao_mantem_tudo_restauravel() {
    let _db = db_lock();
    for (rotulo, k1, k2, c1, c2) in [
        ("troca A->B", "senha-A", "senha-B", false, false),
        ("troca A->B com compressão", "senha-A", "senha-B", true, true),
        ("liga criptografia", "", "senha-B", false, false),
        ("desliga criptografia", "senha-A", "", false, false),
        ("liga compressão", "", "", false, true),
        ("desliga compressão", "senha-A", "senha-A", true, false),
    ] {
        let w = workdir();
        let src = make_source(w.path());
        let dest = w.path().join("d");
        let gs = global_settings(&dest);
        let mut j = job("Troca", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
        let _c = CatalogGuard(j.job_id.clone());

        j.encryption_key = k1.to_string();
        j.enable_compression = c1;
        assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");
        let antes = tree_hashes(&src);
        next_second().await;

        // Nenhum arquivo mudou, mas a configuração sim: não pode ser pulado.
        j.encryption_key = k2.to_string();
        j.enable_compression = c2;
        assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS", "[{}] a troca não gerou backup novo", rotulo);
        next_second().await;
        write(&src.join("novo.txt"), b"arquivo criado depois da troca");
        assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");
        let depois = tree_hashes(&src);

        let snaps = snapshots(&dest, &j);
        assert_eq!(snaps.len(), 3, "[{}]", rotulo);
        for (i, chave, comp, esperado) in [(2, k1, c1, &antes), (1, k2, c2, &antes), (0, k2, c2, &depois)] {
            let root = restore(&snaps[i], &w.path().join(format!("r{}", i)), derive(chave).as_ref(), comp)
                .unwrap_or_else(|e| panic!("[{}] snapshot {}: {}", rotulo, i, e));
            assert_eq!(&tree_hashes(&root), esperado, "[{}] snapshot {}", rotulo, i);
        }
        // Só a senha é preciso lembrar: a compressão da época é descoberta sozinha, e um
        // backup sem cifra abre mesmo com senha configurada depois.
        if k1 == k2 || k1.is_empty() {
            let root = restore(&snaps[2], &w.path().join("r-antigo"), derive(k2).as_ref(), c2)
                .unwrap_or_else(|e| panic!("[{}] antigo com a configuração atual: {}", rotulo, e));
            assert_eq!(tree_hashes(&root), antes, "[{}]", rotulo);
        }

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(crate::backup::verify::verify_job_integrity(&j, &gs, &tx).unwrap().is_healthy(), "[{}]", rotulo);
    }
}

/// O destino (e a pasta `blocks/`) é compartilhado por padrão: dois jobs com os mesmos
/// arquivos e senhas diferentes não podem usar os blocos um do outro.
#[tokio::test(flavor = "multi_thread")]
async fn e2e_dedup_dois_jobs_com_senhas_diferentes_no_mesmo_destino() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("d");
    let gs = global_settings(&dest);
    let mut jobs = Vec::new();
    for (nome, chave) in [("JobA", "senha-A"), ("JobB", "senha-B")] {
        let mut j = job(nome, &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
        j.encryption_key = chave.to_string();
        run(&j, &gs).await.ok();
        jobs.push((CatalogGuard(j.job_id.clone()), j, chave));
    }
    for (_c, j, chave) in &jobs {
        let restaurado = restore_latest(&dest, j, &w.path().join(format!("r-{}", j.name)), Some(chave), false);
        assert_eq!(restaurado, tree_hashes(&src), "{}", j.name);
    }
}

/// Entre a troca da senha e o backup seguinte, a verificação não pode acusar corrupção.
#[tokio::test(flavor = "multi_thread")]
async fn e2e_verificacao_logo_apos_trocar_a_senha_nao_acusa_corrupcao() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("d");
    let gs = global_settings(&dest);
    let mut j = job("VerTroca", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.encryption_key = "senha-A".to_string();
    run(&j, &gs).await.ok();
    j.encryption_key = "senha-B".to_string();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let erro = crate::backup::verify::verify_job_integrity(&j, &gs, &tx).unwrap_err();
    assert!(erro.contains("outra senha"), "{}", erro);
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_modo_completo_com_senha_avisa_que_nao_cifra() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("d");
    let gs = global_settings(&dest);
    let mut j = job("SemCifra", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    j.encryption_key = "senha-A".to_string();
    assert!(run(&j, &gs).await.has_message("não é cifrado"));
}

/// Every incremental backup that retention keeps must still rebuild the source of its day, and
/// the ones nobody needs must go.
async fn incremental_retention(format: BackupFormat, mode: RetentionMode) {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("IncLimite", &src, &dest, BackupMode::IncrementalFile, format);
    j.retention_mode = mode;
    j.retention_limit = 3;
    // All backups are from today, so GFS wants only the newest: a complete copy every 3.
    j.gfs_config = GFSConfig { keep_daily: 1, keep_weekly: 1, keep_monthly: 1 };
    let _c = CatalogGuard(j.job_id.clone());

    let mut days = BTreeMap::new();
    let mut kept = Vec::new();
    for i in 1..=7 {
        fs::write(src.join("a.txt"), format!("versao {}", i)).unwrap();
        fs::write(src.join(format!("novo{}.txt", i)), format!("{}", i)).unwrap();
        let r = run(&j, &gs).await;
        assert_eq!(r.ok().status, "SUCCESS");
        assert_eq!(r.has_message("cópia completa"), i % 3 == 1, "backup {}: {:?}", i, r.messages);

        let snaps = snapshots(&dest, &j);
        days.insert(snaps[0].display_name.clone(), (i, tree_hashes(&src)));
        kept.push(snaps.iter().rev().map(|s| days[&s.display_name].0).collect::<Vec<_>>());
        let catalog = saved_catalog(&j);
        for (n, snap) in snaps.iter().enumerate() {
            let out = w.path().join(format!("r{}-{}", i, n));
            let set = crate::backup::restore_set(&snaps, n, &catalog.fulls);
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            crate::backup::execute_restore_set(&set, &out, None, false, &tx).unwrap();
            assert_trees_eq(&tree_hashes(&out), &days[&snap.display_name].1, &snap.display_name);
        }
        next_second().await;
    }
    let expected: [&[i32]; 7] = match mode {
        RetentionMode::Simple => [&[1], &[1, 2], &[1, 2, 3], &[1, 2, 3, 4], &[1, 2, 3, 4, 5], &[4, 5, 6], &[4, 5, 6, 7]],
        RetentionMode::GFS => [&[1], &[1, 2], &[1, 2, 3], &[4], &[4, 5], &[4, 5, 6], &[7]],
    };
    assert_eq!(kept, expected);
}

fn saved_catalog(j: &crate::models::JobConfig) -> crate::backup::FileCatalog {
    let path = crate::system::get_data_dir().join(format!("catalog_{}.json", j.job_id));
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn incremental_retention_simple_folder() {
    incremental_retention(BackupFormat::Folder, RetentionMode::Simple).await;
}

#[tokio::test]
async fn incremental_retention_gfs_zip() {
    incremental_retention(BackupFormat::Zip, RetentionMode::GFS).await;
}

/// The catalog of another mode knows the files, but there is no incremental copy of them yet.
#[tokio::test]
async fn a_job_that_changes_to_incremental_starts_with_a_complete_copy() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("TrocaModo", &src, &dest, BackupMode::SmartFull, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();
    next_second().await;
    j.backup_mode = BackupMode::IncrementalFile;
    fs::write(src.join("a.txt"), "mudou").unwrap();
    run(&j, &gs).await.ok();
    assert_trees_eq(&restore_latest(&dest, &j, &w.path().join("r"), None, false), &tree_hashes(&src), "troca de modo");
}

/// A complete copy that missed a file cannot retire the older backups: one of them may have the
/// only copy of that file.
#[cfg(windows)]
#[tokio::test]
async fn an_incomplete_full_copy_does_not_retire_older_backups() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("IncFalha", &src, &dest, BackupMode::IncrementalFile, BackupFormat::Folder);
    j.retention_limit = 2;
    let _c = CatalogGuard(j.job_id.clone());
    let mut lock = None;
    for i in 1..=6 {
        fs::write(src.join("a.txt"), format!("versao {}", i)).unwrap();
        if i == 3 {
            // Locked from the second complete copy on.
            lock = Some(super::special::lock_exclusively(&src.join("grande.bin")));
        }
        run(&j, &gs).await.ok();
        next_second().await;
    }
    assert_eq!(snapshots(&dest, &j).len(), 6, "nothing can go while the copies have failures");
    drop(lock);
    for i in 7..=9 {
        fs::write(src.join("a.txt"), format!("versao {}", i)).unwrap();
        run(&j, &gs).await.ok();
        next_second().await;
    }
    assert!(snapshots(&dest, &j).len() <= 3, "a complete copy frees the older ones");
}

/// Copying is blocking work: on the threads of the scheduler, a few big backups would keep every
/// other job from starting. Here there is a single thread, and it must stay free.
#[tokio::test(flavor = "current_thread")]
async fn a_running_backup_does_not_stop_the_scheduler() {
    let _db = db_lock();
    let w = workdir();
    let src = w.path().join("origem");
    write(&src.join("grande.bin"), &pseudo_random(40 * 1024 * 1024, 9));
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Livre", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut turns = 0;
    let backup = crate::engine::run_backup(&j, &gs, &tx);
    tokio::pin!(backup);
    let outcome = loop {
        tokio::select! {
            done = &mut backup => break done.unwrap(),
            _ = tokio::time::sleep(std::time::Duration::from_millis(1)) => turns += 1,
        }
    };
    assert_eq!(outcome.status, "SUCCESS");
    assert!(turns >= 8, "the scheduler ran only {} times", turns);
}

/// Another FTP or SFTP login may start in another folder, where nothing was sent yet. The login
/// itself is a secret and must not be written in the catalog.
#[test]
fn another_login_on_the_same_server_is_another_target() {
    use crate::models::{CloudProfile, CloudProvider, CloudSettings, JobCloudOption};
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut j = job("Login", w.path(), w.path(), BackupMode::IncrementalFile, BackupFormat::Folder);
    j.cloud_option = JobCloudOption::Profile("p".to_string());
    for provider in [CloudProvider::Ftp, CloudProvider::Sftp] {
        let target = |login: &str| {
            let mut settings = CloudSettings::default();
            settings.enabled = true;
            settings.provider = provider.clone();
            settings.host = "servidor".to_string();
            settings.access_key = login.to_string();
            let profile = CloudProfile { id: "p".to_string(), name: "P".to_string(), settings };
            crate::backup::job_target(&j, &gs, &[profile])
        };
        assert_eq!(target("maria"), target("maria"));
        assert_ne!(target("maria"), target("joao"));
        assert!(!target("maria").contains("maria"));
    }
}

/// The newest version of each file is restored first, so a failure in an older backup of the set
/// never leaves an old version over a current file.
#[tokio::test]
async fn a_set_that_fails_midway_never_puts_an_old_version_in_place() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("ConjuntoFalha", &src, &dest, BackupMode::IncrementalFile, BackupFormat::Zip);
    let _c = CatalogGuard(j.job_id.clone());
    for i in 1..=3 {
        fs::write(src.join("a.txt"), format!("versao {}", i)).unwrap();
        run(&j, &gs).await.ok();
        next_second().await;
    }
    let before = tree_hashes(&src);
    let snaps = snapshots(&dest, &j);
    fs::write(&snaps[1].path, b"zip danificado").unwrap();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let set = crate::backup::restore_set(&snaps, 0, &saved_catalog(&j).fulls);
    assert_eq!(set.len(), 3);
    assert!(crate::backup::execute_restore_set(&set, &src, None, false, &tx).is_err());
    assert_eq!(tree_hashes(&src), before);
}

/// The restore screen offers the source folder as destination: a restore that fails must leave
/// the files there as they were.
#[tokio::test]
async fn a_failed_restore_keeps_the_existing_files() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let before = tree_hashes(&src);

    let mut j = job("RestauraErrado", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    j.encryption_key = "senha-certa".into();
    run(&j, &gs).await.ok();
    let snap = &snapshots(&dest, &j)[0];
    let wrong = derive("senha-errada");
    assert!(restore(snap, &src, wrong.as_ref(), false).is_err());
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let selected = ["a.txt".to_string(), "sub".to_string()].into_iter().collect();
    assert!(crate::backup::restore_selected_files(snap, &selected, &src, wrong.as_ref(), false, &tx).is_err());
    // An empty file has no block to refuse, so it is restored; everything else is untouched.
    assert_eq!(tree_hashes(&src), before);

    let z = job("RestauraZip", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    run(&z, &gs).await.ok();
    let snap = snapshots(&dest, &z).remove(0);
    let mut bytes = fs::read(&snap.path).unwrap();
    // The incompressible part of grande.bin: the CRC check fails when the entry ends.
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::write(&snap.path, bytes).unwrap();
    assert!(restore(&snap, &src, None, false).is_err());
    assert_eq!(tree_hashes(&src), before);
}

#[tokio::test]
async fn an_empty_source_is_an_error_and_keeps_the_real_backups() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("DiscoSumiu", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.retention_limit = 1;
    run(&j, &gs).await.ok();
    next_second().await;
    let unmounted = w.path().join("vazia");
    fs::create_dir(&unmounted).unwrap();
    j.source_path = unmounted.to_string_lossy().to_string();

    assert!(run(&j, &gs).await.outcome.is_err());
    assert_eq!(restore_latest(&dest, &j, &w.path().join("r"), None, false), tree_hashes(&src));
}

#[tokio::test]
async fn retention_of_zero_does_not_delete_the_backup_just_made() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("LimiteZero", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.retention_limit = 0;
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&dest, &j).len(), 1);

    j.retention_mode = RetentionMode::GFS;
    j.gfs_config = GFSConfig { keep_daily: 0, keep_weekly: 0, keep_monthly: 0 };
    next_second().await;
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&dest, &j).len(), 2);
}

/// A new destination or a new name has no backup yet, even if the source did not change.
#[tokio::test]
async fn changing_destination_or_name_makes_a_complete_backup() {
    let _db = db_lock();
    for mode in [BackupMode::IncrementalFile, BackupMode::SmartFull, BackupMode::DeduplicatedBlock] {
        let w = workdir();
        let src = make_source(w.path());
        let dest = w.path().join("destino");
        let gs = global_settings(&dest);
        let mut j = job("Muda", &src, &dest, mode.clone(), BackupFormat::Folder);
        let _c = CatalogGuard(j.job_id.clone());
        run(&j, &gs).await.ok();
        assert_eq!(run(&j, &gs).await.ok().status, "SKIPPED", "{:?}", mode);

        let new_disk = w.path().join("disco-novo");
        j.destination_path = new_disk.to_string_lossy().to_string();
        assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS", "{:?}", mode);
        assert_eq!(restore_latest(&new_disk, &j, &w.path().join("r1"), None, false), tree_hashes(&src), "{:?}", mode);

        j.name = "Outro".into();
        assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS", "{:?}", mode);
        assert_eq!(restore_latest(&new_disk, &j, &w.path().join("r2"), None, false), tree_hashes(&src), "{:?}", mode);
    }
}

#[tokio::test]
async fn a_job_name_with_a_dot_keeps_every_zip() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("site.com", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    run(&j, &gs).await.ok();
    next_second().await;
    run(&j, &gs).await.ok();
    assert_eq!(snapshots(&dest, &j).len(), 2);
    assert_eq!(restore_latest(&dest, &j, &w.path().join("r"), None, false), tree_hashes(&src));
}

/// A shutdown leaves the backup under its provisional name: it is not offered for restore, does
/// not count for retention, and the next run removes it.
#[tokio::test]
async fn what_an_interrupted_backup_left_is_ignored_and_cleaned() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Caiu", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let left = dest.join(format!("{}Caiu_20260101_030000", crate::backup::utils::PARTIAL_PREFIX));
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join("a.txt"), b"metade").unwrap();
    assert!(snapshots(&dest, &j).is_empty());

    run(&j, &gs).await.ok();
    assert!(!left.exists());
    assert_eq!(count_files(&dest), 1, "only the finished backup may remain");
}

#[cfg(windows)]
#[tokio::test]
async fn a_failed_copy_or_zip_leaves_no_backup_behind() {
    let _db = db_lock();
    let w = workdir();
    let src = w.path().join("origem");
    fs::create_dir_all(&src).unwrap();
    let locked = src.join("em-uso.db");
    fs::write(&locked, b"aberto").unwrap();
    let _lock = super::special::lock_exclusively(&locked);
    for (mode, format) in [(BackupMode::Full, BackupFormat::Folder), (BackupMode::Full, BackupFormat::Zip), (BackupMode::DeduplicatedBlock, BackupFormat::Folder)] {
        let dest = w.path().join(format!("destino-{:?}-{:?}", mode, format));
        let gs = global_settings(&dest);
        let j = job("Falha", &src, &dest, mode, format);
        let _c = CatalogGuard(j.job_id.clone());
        assert!(run(&j, &gs).await.outcome.is_err());
        assert!(snapshots(&dest, &j).is_empty());
        assert!(!fs::read_dir(&dest).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(crate::backup::utils::PARTIAL_PREFIX)));
    }
}
