//! Testes `#[ignore]` que dependem de recursos externos ou caros:
//! - arquivo grande (vários GB) com medição de memória;
//! - VSS real com arquivo bloqueado (precisa de administrador);
//! - nuvem real (S3/Cloudflare R2 e Google Drive), usando os perfis do `config.json` da
//!   pasta isolada, sempre numa pasta remota exclusiva `BahmanE2E-*` apagada no final.

use std::fs;
use std::io::Write;
use std::path::Path;

use super::*;
use crate::models::{AppConfig, BackupFormat, BackupMode, CloudProfile, JobCloudOption, UploadMode};
#[cfg(windows)]
use crate::models::JobVssOption;

// ---------------------------------------------------------------------------------------
// Memória do processo
// ---------------------------------------------------------------------------------------

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[cfg(windows)]
extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
}

/// (working set atual, pico de working set) em MB.
#[cfg(windows)]
fn memory_mb() -> (usize, usize) {
    let mut c = ProcessMemoryCounters { cb: std::mem::size_of::<ProcessMemoryCounters>() as u32, ..Default::default() };
    unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb);
    }
    (c.working_set_size / 1_048_576, c.peak_working_set_size / 1_048_576)
}

/// (VmRSS, VmHWM) de /proc/self/status em MB: o equivalente Linux do working set.
#[cfg(not(windows))]
fn memory_mb() -> (usize, usize) {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = |campo: &str| status.lines()
        .find_map(|l| l.strip_prefix(campo)?.trim().strip_suffix("kB")?.trim().parse::<usize>().ok())
        .unwrap_or(0);
    (kb("VmRSS:") / 1024, kb("VmHWM:") / 1024)
}

/// Amostra o working set a cada 100 ms enquanto `fut` roda; devolve o resultado e o pico.
async fn with_peak_memory<F: std::future::Future>(fut: F) -> (F::Output, usize) {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop2 = stop.clone();
    let sampler = std::thread::spawn(move || {
        let mut peak = 0;
        while !stop2.load(std::sync::atomic::Ordering::Relaxed) {
            peak = peak.max(memory_mb().0);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        peak
    });
    let out = fut.await;
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    (out, sampler.join().unwrap())
}

fn write_big_file(path: &Path, bytes: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut f = std::io::BufWriter::with_capacity(8 << 20, fs::File::create(path).unwrap());
    let chunk = pseudo_random(4 << 20, 42);
    let mut written = 0u64;
    let mut i = 0u8;
    while written < bytes {
        let n = (bytes - written).min(chunk.len() as u64) as usize;
        // Varia o primeiro byte de cada bloco para que a dedup não colapse tudo num bloco só.
        let mut c = chunk[..n].to_vec();
        c[0] = i;
        c[n / 2] = i.wrapping_mul(7);
        f.write_all(&c).unwrap();
        written += n as u64;
        i = i.wrapping_add(1);
    }
    f.flush().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_large_file() {
    let _db = db_lock();
    let gib: f64 = std::env::var("BAHMAN_E2E_LARGE_GB").ok().and_then(|v| v.parse().ok()).unwrap_or(4.5);
    let size = (gib * 1_073_741_824.0) as u64;
    let w = workdir();
    let src = w.path().join("origem");
    write_big_file(&src.join("enorme.bin"), size);
    fs::write(src.join("pequeno.txt"), b"ao lado do arquivo grande").unwrap();
    let expected = tree_hashes(&src);
    eprintln!("[large] arquivo de {:.2} GiB criado; memória base {:?} MB", gib, memory_mb());

    let mut report = Vec::new();
    for (label, mode, format, compress, key) in [
        ("Dedup zstd+AES", BackupMode::DeduplicatedBlock, BackupFormat::Folder, true, Some("senha-grande")),
        ("Full Zip", BackupMode::Full, BackupFormat::Zip, true, None),
    ] {
        let dest = w.path().join(format!("destino-{}", label.replace(' ', "_")));
        let gs = global_settings(&dest);
        let mut j = job("Grande", &src, &dest, mode, format);
        j.enable_compression = compress;
        j.encryption_key = key.unwrap_or("").to_string();
        let _c = CatalogGuard(j.job_id.clone());

        let base = memory_mb().0;
        let t = std::time::Instant::now();
        let (r, peak) = with_peak_memory(run(&j, &gs)).await;
        let secs = t.elapsed().as_secs_f64();
        let status = match &r.outcome {
            Ok(o) => o.status.to_string(),
            Err(e) => format!("ERRO: {}", e),
        };
        let restore_ok = if r.outcome.is_ok() {
            let out = w.path().join(format!("restaurado-{}", label.replace(' ', "_")));
            let snaps = snapshots(&dest, &j);
            let k = key.and_then(derive);
            let res = restore(&snaps[0], &out, k.as_ref(), compress);
            let ok = res.as_ref().is_ok_and(|root| tree_hashes(root) == expected);
            let _ = fs::remove_dir_all(&out);
            if let Err(e) = res { format!("falhou: {}", e) } else if ok { "idêntico".to_string() } else { "DIFERENTE".to_string() }
        } else {
            "-".to_string()
        };
        let line = format!(
            "{}: status={} tempo={:.0}s ({:.0} MB/s) memória: base={} MB pico={} MB (+{} MB) restauração={}",
            label, status, secs, size as f64 / 1_048_576.0 / secs, base, peak, peak.saturating_sub(base), restore_ok
        );
        eprintln!("[large] {}", line);
        report.push((line, r.outcome.is_ok() && restore_ok == "idêntico", peak.saturating_sub(base)));
        let _ = fs::remove_dir_all(&dest);
    }

    let failures: Vec<_> = report.iter().filter(|(_, ok, _)| !ok).map(|(l, _, _)| l.clone()).collect();
    assert!(failures.is_empty(), "falhas com arquivo grande:\n{}", failures.join("\n"));
    let over: Vec<_> = report.iter().filter(|(_, _, extra)| *extra > 512).map(|(l, _, _)| l.clone()).collect();
    assert!(over.is_empty(), "uso de memória acima de 512 MB extras:\n{}", over.join("\n"));
}

// ---------------------------------------------------------------------------------------
// VSS
// ---------------------------------------------------------------------------------------

#[cfg(windows)]
pub(super) fn lock_exclusively(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new().read(true).write(true).share_mode(0).open(path).unwrap()
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_vss_locked_file() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let locked_path = src.join("bloqueado.db");
    fs::write(&locked_path, b"conteudo de um arquivo aberto em uso exclusivo").unwrap();
    let _lock = lock_exclusively(&locked_path);
    assert!(fs::read(&locked_path).is_err(), "o arquivo deveria estar bloqueado para leitura");

    // Sem VSS: o arquivo bloqueado fica de fora e o log registra PARTIAL com o motivo.
    let dest = w.path().join("sem-vss");
    let gs = global_settings(&dest);
    let j = job("Lock", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let r = run(&j, &gs).await;
    assert_eq!(r.ok().status, "PARTIAL", "{:?}", r.messages);
    let log = logs_for(&j.job_id, 1).pop().unwrap();
    assert_eq!(log.status, "PARTIAL");
    assert!(log.error_message.unwrap_or_default().contains("1 arquivo"));

    // Com VSS: o arquivo bloqueado entra no backup.
    let dest = w.path().join("com-vss");
    let gs = global_settings(&dest);
    let mut j = job("Lock", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.vss_option = JobVssOption::Enabled;
    let r = run(&j, &gs).await;
    assert!(r.has_message("VSS criado com sucesso"), "VSS não foi criado (rodar como administrador): {:?}", r.messages);
    assert_eq!(r.ok().status, "SUCCESS", "{:?}", r.messages);
    let out = restore(&snapshots(&dest, &j)[0], &w.path().join("r"), None, false).unwrap();
    assert_eq!(fs::read(out.join("bloqueado.db")).unwrap(), b"conteudo de um arquivo aberto em uso exclusivo");
}

// ---------------------------------------------------------------------------------------
// Nuvem real
// ---------------------------------------------------------------------------------------

/// Perfis dos servidores que `scripts/testa-tudo.sh` sobe nesta máquina. Usuário e senha
/// são os de `scripts/test-servers`: descartáveis, só em 127.0.0.1.
fn perfis_locais() -> Vec<CloudProfile> {
    use crate::models::CloudProvider;
    [("FTP Local", CloudProvider::Ftp, 2121), ("FTP Subpasta", CloudProvider::Ftp, 2121), ("SFTP Local", CloudProvider::Sftp, 2222), ("S3 Local", CloudProvider::S3, 0)]
        .into_iter()
        .map(|(nome, provider, port)| {
            // CloudSettings implementa Drop, então sem `..Default::default()`.
            let mut s = crate::models::CloudSettings::default();
            s.enabled = true;
            s.provider = provider;
            s.host = "127.0.0.1".to_string();
            s.port = port;
            s.bucket = "bahman-teste".to_string();
            s.region = "us-east-1".to_string();
            s.endpoint = "http://127.0.0.1:5555".to_string();
            // This login starts in /casa/bahman instead of /.
            s.access_key = if nome == "FTP Subpasta" { "bahman-casa" } else { "bahman" }.to_string();
            s.secret_key = "senha-teste".to_string();
            CloudProfile { id: nome.replace(' ', "-"), name: nome.to_string(), settings: s }
        })
        .collect()
}

/// Com `BAHMAN_E2E_SERVIDORES_LOCAIS=1`, grava um `config.json` com os perfis locais. O
/// backup relê os perfis do disco, então não basta passá-los em memória.
fn gravar_perfis_locais() {
    let cfg = AppConfig {
        global_settings: global_settings(&e2e_root().join("destino-global")),
        cloud_profiles: perfis_locais(),
        jobs: vec![],
        secrets_needs_unlock: false,
    };
    cfg.save_merged().unwrap();
}

fn cloud_profile(name: &str) -> Option<CloudProfile> {
    isolated_data_dir_or_skip("e2e_cloud")?;
    let cfg = AppConfig::load().ok()?;
    let p = cfg.cloud_profiles.into_iter().find(|p| p.name == name);
    if p.is_none() {
        eprintln!("[e2e_cloud] perfil '{}' não encontrado — pulado", name);
    }
    p
}

async fn remote_list(op: &opendal::Operator, folder: &str) -> Vec<String> {
    // Pasta inexistente: no OpenDAL 0.59 a listagem recursiva emulada (FTP) entra em laço
    // infinito no NotFound; a simples devolve o erro.
    if op.list(&format!("{}/", folder)).await.is_err() {
        return vec![];
    }
    match op.list_with(&format!("{}/", folder)).recursive(true).await {
        Ok(entries) => entries.into_iter().map(|e| e.path().to_string()).collect(),
        Err(_) => vec![],
    }
}

async fn remote_cleanup(op: &opendal::Operator, folder: &str) {
    let path = format!("{}/", folder);
    if op.delete_with(&path).recursive(true).await.is_err() {
        crate::backup::retention::opendal::opendal_remove_recursive(op, folder.to_string()).await;
    }
}

/// O SFTP usa caminhos com `./` na frente (ver `sftp_path`); os demais, não.
fn caminho_remoto(cloud: &crate::models::CloudSettings, folder: &str, rest: &str) -> String {
    if cloud.provider == crate::models::CloudProvider::Sftp {
        crate::backup::cloud::sftp::sftp_path(folder, rest)
    } else {
        crate::backup::cloud::cloud_path(folder, rest)
    }
}

/// Conferência do destino remoto nos testes. O OpenDAL cobre S3, Google Drive e FTP;
/// o SFTP não tem serviço no OpenDAL, então usa o mesmo cliente que o app usa.
enum Remoto {
    Dal(opendal::Operator),
    Sftp(crate::models::CloudSettings),
}

impl Remoto {
    async fn novo(cloud: &crate::models::CloudSettings) -> Self {
        if cloud.provider == crate::models::CloudProvider::Sftp {
            Remoto::Sftp(cloud.clone())
        } else {
            Remoto::Dal(crate::backup::cloud::opendal::setup_opendal(cloud).await.expect("perfil inválido"))
        }
    }

    async fn list(&self, folder: &str) -> Vec<String> {
        match self {
            Remoto::Dal(op) => remote_list(op, folder).await,
            Remoto::Sftp(c) => {
                let sftp = sftp_conectar(c).await;
                let mut saida = Vec::new();
                sftp_listar(&sftp, folder.to_string(), &mut saida).await;
                saida
            }
        }
    }

    async fn cleanup(&self, folder: &str) {
        match self {
            Remoto::Dal(op) => remote_cleanup(op, folder).await,
            Remoto::Sftp(c) => {
                let sftp = sftp_conectar(c).await;
                crate::backup::retention::sftp::sftp_remove_recursive(&sftp, folder.to_string()).await;
            }
        }
    }
}

async fn sftp_conectar(cloud: &crate::models::CloudSettings) -> russh_sftp::client::SftpSession {
    let config = std::sync::Arc::new(russh::client::Config::default());
    let sh = crate::backup::cloud::sftp::SftpClientHandler { host: cloud.host.clone() };
    let endpoint = format!("{}:{}", cloud.host, if cloud.port > 0 { cloud.port } else { 22 });
    let mut sessao = russh::client::connect(config, endpoint, sh).await.expect("conexão SFTP");
    let ok = sessao
        .authenticate_password(&cloud.access_key, &cloud.secret_key)
        .await
        .expect("autenticação SFTP")
        .success();
    assert!(ok, "autenticação SFTP recusada");
    let canal = sessao.channel_open_session().await.expect("canal SFTP");
    canal.request_subsystem(true, "sftp").await.expect("subsistema sftp");
    russh_sftp::client::SftpSession::new(canal.into_stream()).await.expect("sessão sftp")
}

/// Listagem recursiva por SFTP, no mesmo formato do `remote_list` do OpenDAL: pastas
/// terminam em barra, arquivos não.
fn sftp_listar<'a>(
    sftp: &'a russh_sftp::client::SftpSession,
    dir: String,
    saida: &'a mut Vec<String>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        let Ok(entradas) = sftp.read_dir(&dir).await else { return; };
        for e in entradas {
            let nome = e.file_name();
            if nome == "." || nome == ".." { continue; }
            let filho = format!("{}/{}", dir.trim_end_matches('/'), nome);
            if sftp.read_dir(&filho).await.is_ok() {
                saida.push(format!("{}/", filho));
                sftp_listar(sftp, filho, saida).await;
            } else {
                saida.push(filho);
            }
        }
    })
}


struct CloudCase {
    label: &'static str,
    mode: BackupMode,
    format: BackupFormat,
    upload: UploadMode,
}

async fn cloud_suite(profile_name: &str) {
    let Some(dir) = isolated_data_dir_or_skip("e2e_cloud") else { return; };
    let _lock = config_lock();
    let _snap = super::settings::ConfigSnapshot::take(&dir);
    if std::env::var("BAHMAN_E2E_SERVIDORES_LOCAIS").as_deref() == Ok("1") {
        gravar_perfis_locais();
    }
    let Some(profile) = cloud_profile(profile_name) else { return; };
    let _db = db_lock();
    let remoto = Remoto::novo(&profile.settings).await;
    let folder = format!("BahmanE2E-{}-{}", chrono::Utc::now().format("%Y%m%d%H%M%S"), profile_name.replace(' ', ""));
    let w = workdir();
    let src = make_source(w.path());
    let expected = tree_hashes(&src);

    let cases = [
        CloudCase { label: "Full Zip / Staging", mode: BackupMode::Full, format: BackupFormat::Zip, upload: UploadMode::StagingLocal },
        CloudCase { label: "Full Pasta / Staging", mode: BackupMode::Full, format: BackupFormat::Folder, upload: UploadMode::StagingLocal },
        CloudCase { label: "Full Zip / Direto", mode: BackupMode::Full, format: BackupFormat::Zip, upload: UploadMode::DirectToCloud },
        CloudCase { label: "Full Pasta / Direto", mode: BackupMode::Full, format: BackupFormat::Folder, upload: UploadMode::DirectToCloud },
        CloudCase { label: "Dedup / Staging", mode: BackupMode::DeduplicatedBlock, format: BackupFormat::Folder, upload: UploadMode::StagingLocal },
        CloudCase { label: "Dedup / Direto", mode: BackupMode::DeduplicatedBlock, format: BackupFormat::Folder, upload: UploadMode::DirectToCloud },
    ];

    let mut report: Vec<(String, bool)> = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        // Two new levels, so each case has to create the parent too.
        let sub = format!("{}/c{}/nova", folder, i);
        let dest = w.path().join(format!("destino-{}", i));
        let gs = global_settings(&dest);
        let mut j = job(&format!("Nuvem{}", i), &src, &dest, case.mode.clone(), case.format.clone());
        j.cloud_option = JobCloudOption::Profile(profile.id.clone());
        j.cloud_folder_name = sub.clone();
        j.upload_mode = case.upload;
        let _c = CatalogGuard(j.job_id.clone());

        let r = run(&j, &gs).await;
        let backup = match &r.outcome {
            Ok(o) => o.status.to_string(),
            Err(e) => format!("ERRO: {}", e),
        };
        let remote = remoto.list(&sub).await;
        let remote_files = remote.iter().filter(|p| !p.ends_with('/')).count();

        // Restauração: pelo snapshot que a TUI mostraria (Cloud quando é direto) e, para
        // Staging, também baixando o artefato remoto, para provar que a cópia da nuvem presta.
        let restore_result = if r.outcome.is_ok() {
            let snaps = snapshots(&dest, &j);
            let out = w.path().join(format!("r-{}", i));
            match snaps.first() {
                None => "nenhum snapshot local/cloud_meta para restaurar".to_string(),
                Some(s) => match restore(s, &out, None, false) {
                    Ok(root) if tree_hashes(&root) == expected => format!("ok ({:?})", s.kind),
                    Ok(_) => format!("DIFERENTE ({:?})", s.kind),
                    Err(e) => format!("falhou ({:?}): {}", s.kind, e),
                },
            }
        } else {
            "-".to_string()
        };

        let is_dedup = case.mode == BackupMode::DeduplicatedBlock;
        let remote_copy = if r.outcome.is_ok() && is_dedup {
            // O manifesto precisa estar lá; no staging, apagar `blocks/` local obriga a
            // restauração a buscar os blocos na nuvem — prova que a cópia remota presta.
            let has_manifest = remote.iter().any(|p| p.ends_with(".manifest.json"));
            if !has_manifest {
                "manifesto NÃO enviado".to_string()
            } else if case.upload == UploadMode::StagingLocal {
                let _ = fs::remove_dir_all(dest.join("blocks"));
                let out = w.path().join(format!("r-sem-blocos-{}", i));
                match snapshots(&dest, &j).first().map(|s| restore(s, &out, None, false)) {
                    Some(Ok(root)) if tree_hashes(&root) == expected => "cópia remota ok".to_string(),
                    Some(Ok(_)) => "cópia remota DIFERENTE".to_string(),
                    Some(Err(e)) => format!("restauração sem blocos locais falhou: {}", e),
                    None => "sem snapshot".to_string(),
                }
            } else {
                String::new()
            }
        } else if r.outcome.is_ok() && case.upload == UploadMode::StagingLocal {
            let snaps = snapshots(&dest, &j);
            let name = snaps.first().map(|s| s.display_name.clone()).unwrap_or_default();
            let is_zip = case.format == BackupFormat::Zip;
            let remote_name = if is_zip { format!("{}.zip", name) } else { name };
            let local = if is_zip { w.path().join(format!("baixado-{}.zip", i)) } else { w.path().join(format!("baixado-{}", i)) };
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            match crate::backup::cloud::download::download_from_cloud(&profile.settings, &caminho_remoto(&profile.settings, &sub, &remote_name), &local, is_zip, &mut crate::backup::restore::Restored::default(), &tx).await {
                Ok(()) => {
                    let tree = if is_zip {
                        let out = w.path().join(format!("baixado-ext-{}", i));
                        crate::backup::restore::restore_zip(&local, &out, &mut crate::backup::restore::Restored::default(), &tx).map(|_| tree_hashes(&out))
                    } else {
                        Ok(tree_hashes(&local))
                    };
                    match tree {
                        Ok(t) if t == expected => "cópia remota ok".to_string(),
                        Ok(_) => "cópia remota DIFERENTE".to_string(),
                        Err(e) => format!("cópia remota ilegível: {}", e),
                    }
                }
                Err(e) => format!("download falhou: {}", e),
            }
        } else {
            String::new()
        };

        let log = logs_for(&j.job_id, 1).pop();
        let log_status = log.map(|l| l.status).unwrap_or_else(|| "sem log".to_string());
        let ok = backup == "SUCCESS"
            && remote_files > 0
            && restore_result.starts_with("ok")
            && (remote_copy.is_empty() || remote_copy == "cópia remota ok")
            && log_status == "SUCCESS";
        let line = format!(
            "{}: backup={} arquivos_remotos={} restauração={} {} log={}",
            case.label, backup, remote_files, restore_result, remote_copy, log_status
        );
        eprintln!("[{}] {}", profile_name, line);
        report.push((line, ok));
    }

    // Arquivo grande direto para a nuvem: o envio precisa ir em pedaços. Antes, no Google
    // Drive, o arquivo inteiro ia para a memória (200 MB de arquivo = +200 MB de RAM).
    let big_src = w.path().join("origem-grande");
    write_big_file(&big_src.join("grande.bin"), 200 * 1_048_576);
    let big_expected = tree_hashes(&big_src);
    for (label, format) in [("Zip", BackupFormat::Zip), ("Pasta", BackupFormat::Folder)] {
        let sub = format!("{}/grande-{}", folder, label);
        let dest = w.path().join(format!("destino-grande-{}", label));
        let gs = global_settings(&dest);
        let mut j = job(&format!("NuvemGrande{}", label), &big_src, &dest, BackupMode::Full, format);
        j.cloud_option = JobCloudOption::Profile(profile.id.clone());
        j.cloud_folder_name = sub.clone();
        j.upload_mode = UploadMode::DirectToCloud;
        let _c = CatalogGuard(j.job_id.clone());

        let base = memory_mb().0;
        let (r, peak) = with_peak_memory(run(&j, &gs)).await;
        let extra = peak.saturating_sub(base);
        let restored = match (&r.outcome, snapshots(&dest, &j).first()) {
            (Ok(_), Some(s)) => match restore(s, &w.path().join(format!("r-grande-{}", label)), None, false) {
                Ok(root) if tree_hashes(&root) == big_expected => "ok".to_string(),
                Ok(_) => "DIFERENTE".to_string(),
                Err(e) => format!("falhou: {}", e),
            },
            (Err(e), _) => format!("backup falhou: {}", e),
            (Ok(_), None) => "sem snapshot".to_string(),
        };
        let line = format!(
            "Arquivo de 200 MB, {} / Direto: memória +{} MB restauração={}",
            label, extra, restored
        );
        eprintln!("[{}] {}", profile_name, line);
        report.push((line, restored == "ok" && extra < 100));
    }
    let _ = fs::remove_dir_all(&big_src);

    // Exclusão com destino na nuvem: a regra é aplicada na varredura, antes de qualquer
    // decisão de destino, mas só a restauração do que subiu prova que nada vazou para lá.
    let sub = format!("{}/exclusao", folder);
    let dest = w.path().join("destino-excl");
    let gs = global_settings(&dest);
    let mut j = job("NuvemExcl", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.cloud_option = JobCloudOption::Profile(profile.id.clone());
    j.cloud_folder_name = sub.clone();
    j.upload_mode = UploadMode::DirectToCloud;
    j.exclude_rules = "*.tmp, excluir".to_string();
    let _c_excl = CatalogGuard(j.job_id.clone());
    let r = run(&j, &gs).await;
    let sem_excluidos = without(expected.clone(), &["lixo.tmp", "sub/x.tmp", "excluir"]);
    let restaurado = match (&r.outcome, snapshots(&dest, &j).first()) {
        (Ok(_), Some(s)) => match restore(s, &w.path().join("r-excl"), None, false) {
            Ok(root) if tree_hashes(&root) == sem_excluidos => "ok".to_string(),
            Ok(root) => format!("DIFERENTE ({} arquivos)", tree_hashes(&root).len()),
            Err(e) => format!("falhou: {}", e),
        },
        (Err(e), _) => format!("backup falhou: {}", e),
        (Ok(_), None) => "sem snapshot".to_string(),
    };
    let remotos = remoto.list(&sub).await;
    let vazou = remotos.iter().any(|p| p.ends_with(".tmp") || p.contains("/excluir/"));
    let line = format!(
        "Exclusão (*.tmp, excluir) / Direto: restauração={} arquivo excluído na nuvem={}",
        restaurado, vazou
    );
    eprintln!("[{}] {}", profile_name, line);
    report.push((line, restaurado == "ok" && !vazou));

    // Retenção na nuvem: limite 1, duas execuções → 1 zip remoto.
    let sub = format!("{}/retencao", folder);
    let dest = w.path().join("destino-ret");
    let gs = global_settings(&dest);
    let mut j = job("NuvemRet", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    j.cloud_option = JobCloudOption::Profile(profile.id.clone());
    j.cloud_folder_name = sub.clone();
    j.retention_limit = 1;
    run(&j, &gs).await;
    next_second().await;
    run(&j, &gs).await;
    let zips = remoto.list(&sub).await.into_iter().filter(|p| p.ends_with(".zip")).count();
    let line = format!("Retenção na nuvem (limite 1, 2 execuções): zips remotos={}", zips);
    eprintln!("[{}] {}", profile_name, line);
    report.push((line, zips == 1));

    // Incremental with limit 2 is copy, change, copy, change: after four backups the first two
    // can go, here and in the cloud, and the set of the last one rebuilds the source.
    for format in [BackupFormat::Folder, BackupFormat::Zip] {
        let sub = format!("{}/inc-{:?}", folder, format);
        let dest = w.path().join(format!("destino-inc-{:?}", format));
        let gs = global_settings(&dest);
        let mut j = job("NuvemInc", &src, &dest, BackupMode::IncrementalFile, format.clone());
        j.cloud_option = JobCloudOption::Profile(profile.id.clone());
        j.cloud_folder_name = sub.clone();
        j.upload_mode = UploadMode::DirectToCloud;
        j.retention_limit = 2;
        let _c = CatalogGuard(j.job_id.clone());
        for i in 1..=4 {
            write(&src.join("a.txt"), format!("incremental {}", i).as_bytes());
            run(&j, &gs).await;
            next_second().await;
        }
        let snaps = snapshots(&dest, &j);
        let in_cloud: std::collections::HashSet<String> = remoto.list(&sub).await.iter()
            .filter_map(|p| p.split('/').find(|part| part.starts_with("NuvemInc_")))
            .map(|name| name.trim_end_matches(".zip").to_string())
            .collect();
        let names: std::collections::HashSet<String> = snaps.iter().map(|s| s.display_name.clone()).collect();
        let fulls: Vec<String> = snaps.last().map(|s| s.display_name.clone()).into_iter().collect();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let out = w.path().join(format!("r-inc-{:?}", format));
        let restored = crate::backup::execute_restore_set(&crate::backup::restore_set(&snaps, 0, &fulls), &out, None, false, &tx);
        let same = tree_hashes(&out) == tree_hashes(&src);
        let line = format!("Incremental {:?} / Direto (limite 2, 4 execuções): locais={} na nuvem={} restauração={:?} igual={}", format, names.len(), in_cloud.len(), restored, same);
        eprintln!("[{}] {}", profile_name, line);
        report.push((line, names.len() == 2 && in_cloud == names && restored.is_ok() && same));
    }
    write(&src.join("a.txt"), b"conteudo original de a\n");

    // Retenção no deduplicado direto: limite 1, troca o conteúdo de grande.bin entre as
    // execuções → o manifesto antigo sai da nuvem e os blocos só dele são apagados lá pelo
    // GC (no envio direto não existe `blocks/` local para guiar a limpeza).
    let sub = format!("{}/dedup-ret", folder);
    let dest = w.path().join("destino-dedup-ret");
    let gs = global_settings(&dest);
    let mut j = job("NuvemDedupRet", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.cloud_option = JobCloudOption::Profile(profile.id.clone());
    j.cloud_folder_name = sub.clone();
    j.upload_mode = UploadMode::DirectToCloud;
    j.retention_limit = 1;
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await;
    next_second().await;
    write(&src.join("grande.bin"), &pseudo_random(9 * 1024 * 1024 + 123, 3));
    let expected_new = tree_hashes(&src);
    run(&j, &gs).await;

    let remote = remoto.list(&sub).await;
    let manifests = remote.iter().filter(|p| p.ends_with(".manifest.json")).count();
    let remote_blocks = remote.iter().filter(|p| p.contains("/blocks/") && !p.ends_with('/')).count();
    let snaps = snapshots(&dest, &j);
    let referenced: std::collections::HashSet<String> = snaps
        .first()
        .and_then(|s| fs::read_to_string(&s.path).ok())
        .and_then(|d| serde_json::from_str::<crate::backup::deduplication::BlockManifest>(&d).ok())
        .map(|m| m.files.values().flat_map(|f| f.blocks.clone()).collect())
        .unwrap_or_default();
    let restored = match snaps.first() {
        Some(s) => match restore(s, &w.path().join("r-dedup-ret"), None, false) {
            Ok(root) if tree_hashes(&root) == expected_new => "ok".to_string(),
            Ok(_) => "DIFERENTE".to_string(),
            Err(e) => format!("falhou: {}", e),
        },
        None => "sem snapshot".to_string(),
    };
    let line = format!(
        "Retenção Dedup / Direto (limite 1): manifestos remotos={} snapshots locais={} blocos remotos={} (referenciados={}) restauração={}",
        manifests, snaps.len(), remote_blocks, referenced.len(), restored
    );
    eprintln!("[{}] {}", profile_name, line);
    report.push((line, manifests == 1 && snaps.len() == 1 && remote_blocks == referenced.len() && restored == "ok"));

    // The account was changed or the remote folder emptied: the index still says the blocks were
    // sent, but the next backup must send them again.
    remoto.cleanup(&format!("{}/blocks", sub)).await;
    write(&src.join("a.txt"), b"mudou de conta");
    next_second().await;
    run(&j, &gs).await;
    let restored = match snapshots(&dest, &j).first().map(|s| restore(s, &w.path().join("r-conta"), None, false)) {
        Some(Ok(root)) if tree_hashes(&root) == tree_hashes(&src) => "ok".to_string(),
        other => format!("falhou: {:?}", other),
    };
    report.push((format!("Dedup / Direto depois de esvaziar a nuvem: restauração={}", restored), restored == "ok"));

    // While another computer sends to the same folder, nothing is deleted there. A marker from
    // two months ago is of a computer that is gone.
    let api = crate::backup::cloud::Remote::connect(&profile.settings).await.unwrap();
    let marker = |age: i64| {
        let date = chrono::Utc::now() - chrono::Duration::days(age);
        format!("{}/_enviando-OutroPC_{}", sub, date.format("%Y%m%d_%H%M%S"))
    };
    let blocks = || async { api.list(&format!("{}/blocks", sub)).await.unwrap().len() };
    let in_use = blocks().await;
    let live = marker(0);
    api.write(&live, b"x").await.unwrap();
    write(&src.join("grande.bin"), &pseudo_random(9 * 1024 * 1024 + 123, 5));
    next_second().await;
    let r = run(&j, &gs).await;
    let postponed = r.has_message("GC Nuvem adiado") && blocks().await > in_use;
    api.delete(&live).await.unwrap();
    api.write(&marker(60), b"x").await.unwrap();
    write(&src.join("a.txt"), b"depois do outro PC");
    next_second().await;
    run(&j, &gs).await;
    let cleaned = blocks().await == in_use;
    let own_left = api.list(&sub).await.unwrap().iter().any(|n| n.starts_with("_enviando-NuvemDedupRet"));
    let line = format!("Limpeza com outro PC enviando: adiada={} feita depois={} marcador próprio sobrou={}", postponed, cleaned, own_left);
    eprintln!("[{}] {}", profile_name, line);
    report.push((line, postponed && cleaned && !own_left));

    // A block deleted by someone else during the upload is noticed at the end.
    let snap = snapshots(&dest, &j).remove(0);
    let manifest: crate::backup::deduplication::BlockManifest = serde_json::from_slice(&fs::read(&snap.path).unwrap()).unwrap();
    let block = manifest.files["a.txt"].blocks[0].clone();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let whole = crate::backup::deduplication::finish_upload(&profile.settings, &sub, &snap.display_name, &manifest, &tx).await;
    api.delete(&format!("{}/blocks/{}", sub, block)).await.unwrap();
    let broken = crate::backup::deduplication::finish_upload(&profile.settings, &sub, &snap.display_name, &manifest, &tx).await;
    let manifest_left = api.list(&sub).await.unwrap().contains(&format!("{}.manifest.json", snap.display_name));
    let line = format!("Bloco apagado durante o envio: inteiro={:?} faltando={:?} manifesto na nuvem={}", whole, broken, manifest_left);
    eprintln!("[{}] {}", profile_name, line);
    report.push((line, whole.is_ok() && broken.is_err() && !manifest_left));

    // Two destinations sharing one remote folder: when the first one drops an old backup, the
    // blocks the second one still uses must stay.
    let sub = format!("{}/dois-destinos", folder);
    let mut pair = Vec::new();
    for (name, limit) in [("NuvemDivideA", 1), ("NuvemDivideB", 3)] {
        let dest = w.path().join(name);
        let mut j = job(name, &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
        j.cloud_option = JobCloudOption::Profile(profile.id.clone());
        j.cloud_folder_name = sub.clone();
        j.upload_mode = UploadMode::DirectToCloud;
        j.retention_limit = limit;
        run(&j, &global_settings(&dest)).await;
        pair.push((CatalogGuard(j.job_id.clone()), j, dest));
    }
    let shared = tree_hashes(&src);
    write(&src.join("grande.bin"), &pseudo_random(9 * 1024 * 1024 + 123, 4));
    next_second().await;
    run(&pair[0].1, &global_settings(&pair[0].2)).await;
    let restored = match snapshots(&pair[1].2, &pair[1].1).first().map(|s| restore(s, &w.path().join("r-divide"), None, false)) {
        Some(Ok(root)) if tree_hashes(&root) == shared => "ok".to_string(),
        other => format!("falhou: {:?}", other),
    };
    report.push((format!("Dois destinos na mesma pasta remota: restauração do segundo={}", restored), restored == "ok"));

    remoto.cleanup(&folder).await;
    let left = remoto.list(&folder).await;
    eprintln!("[{}] limpeza: {} itens restantes em {}", profile_name, left.len(), folder);

    let failures: Vec<_> = report.iter().filter(|(_, ok)| !ok).map(|(l, _)| l.clone()).collect();
    assert!(failures.is_empty(), "[{}] casos com problema:\n{}", profile_name, failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_s3_r2() {
    cloud_suite("CloudFlare R2").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_gdrive() {
    cloud_suite("GDrive Pessoal").await;
}

/// An upload that outlives the access token, which Google limits to one hour. Run it behind a
/// slow connection (`HTTPS_PROXY`) with `BAHMAN_E2E_GDRIVE_MB` large enough to take that long.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_gdrive_longer_than_the_token() {
    let Ok(mb) = std::env::var("BAHMAN_E2E_GDRIVE_MB") else { return };
    let Some(profile) = cloud_profile("GDrive Pessoal") else { return };
    let _db = db_lock();
    let w = workdir();
    let src = w.path().join("origem");
    write(&src.join("a-grande.bin"), &pseudo_random(mb.parse::<usize>().unwrap() * 1024 * 1024, 11));
    for i in 0..5 {
        write(&src.join(format!("sub/z{}.txt", i)), format!("depois do grande {}", i).as_bytes());
    }
    let folder = format!("BahmanE2E-{}-longo", chrono::Utc::now().format("%Y%m%d%H%M%S"));
    let dest = w.path().join("destino");
    let mut j = job("DriveLongo", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    j.cloud_option = JobCloudOption::Profile(profile.id.clone());
    j.cloud_folder_name = folder.clone();
    j.upload_mode = UploadMode::DirectToCloud;
    let started = std::time::Instant::now();
    let r = run(&j, &global_settings(&dest)).await;
    let took = started.elapsed();
    let restored = snapshots(&dest, &j).first().map(|s| restore(s, &w.path().join("volta"), None, false));
    let remote = Remoto::novo(&profile.settings).await;
    remote.cleanup(&folder).await;
    let left = remote.list(&folder).await.len();
    eprintln!("[gdrive longo] {:?} em {} s, itens restantes: {}", r.outcome.as_ref().map(|o| o.status), took.as_secs(), left);

    assert_eq!(r.outcome.unwrap().status, "SUCCESS");
    let root = restored.expect("no snapshot").unwrap();
    assert!(tree_hashes(&root) == tree_hashes(&src), "the restored files are different");
    assert!(took.as_secs() > 3700, "too fast to prove anything: {} s", took.as_secs());
}

/// S3 simulado (moto) nesta máquina: cobre o provedor S3 sem conta nem credencial.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_s3_local() {
    cloud_suite("S3 Local").await;
}

/// Servidor FTP local do ambiente de teste: o envio usa `suppaftp` e a conferência
/// usa o OpenDAL — bibliotecas diferentes, então um erro de formato de caminho numa
/// delas aparece em vez de se cancelar com o da outra.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_ftp() {
    cloud_suite("FTP Local").await;
}

/// The same server with a login that does not start in `/`, as on most hosting services.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_ftp_login_in_a_subfolder() {
    cloud_suite("FTP Subpasta").await;
}

/// Servidor SFTP local do ambiente de teste. Diferente dos outros provedores, aqui o
/// envio, a listagem e a limpeza usam todos o cliente SFTP do próprio app.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cloud_sftp() {
    cloud_suite("SFTP Local").await;
}

// ---------------------------------------------------------------------------------------
// Segredos no formato antigo (secrets.dat = blob DPAPI puro, sem secrets.key)
// ---------------------------------------------------------------------------------------

/// Descreve a forma do JSON (só nomes de campo e se estão preenchidos), nunca os valores.
fn describe_shape(v: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, val) in m {
                describe_shape(val, &format!("{}{}.", prefix, k), out);
            }
        }
        serde_json::Value::String(s) => out.push(format!("{} {}", prefix.trim_end_matches('.'), if s.is_empty() { "(vazio)" } else { "(preenchido)" })),
        other => out.push(format!("{} <{}>", prefix.trim_end_matches('.'), if other.is_null() { "null" } else { "valor" })),
    }
}

/// Converte o `secrets.dat` antigo (apontado por `BAHMAN_E2E_LEGACY_SECRETS`) para o
/// formato atual na pasta isolada, para os testes de nuvem conseguirem as credenciais.
#[test]
#[ignore]
fn e2e_prepare_isolated_secrets_from_legacy() {
    let Some(dir) = isolated_data_dir_or_skip("e2e_prepare_isolated_secrets_from_legacy") else { return; };
    let legacy = std::env::var("BAHMAN_E2E_LEGACY_SECRETS").expect("defina BAHMAN_E2E_LEGACY_SECRETS");
    let blob = fs::read(&legacy).unwrap();
    let plain = crate::secrets::dpapi::unprotect(&blob).expect("DPAPI não abriu o secrets.dat antigo (outro usuário?)");
    let value: serde_json::Value = serde_json::from_slice(&plain).expect("conteúdo antigo não é JSON");
    let mut shape = Vec::new();
    describe_shape(&value, "", &mut shape);
    eprintln!("[legacy] forma do secrets.dat antigo:\n  {}", shape.join("\n  "));

    let secrets: crate::secrets::envelope::ProtectedSecrets = serde_json::from_value(value).expect("formato antigo difere de ProtectedSecrets");
    let _ = fs::remove_file(dir.join("secrets.dat"));
    let _ = fs::remove_file(dir.join("secrets.key"));
    let mut cfg = AppConfig::load().unwrap();
    for p in &mut cfg.cloud_profiles {
        if let Some(s) = secrets.cloud_profiles.get(&p.id) {
            p.settings.access_key = s.access_key.clone();
            p.settings.secret_key = s.secret_key.clone();
            p.settings.refresh_token = s.refresh_token.clone();
        }
    }
    cfg.save_merged().unwrap();
    let reloaded = AppConfig::load().unwrap();
    for p in &reloaded.cloud_profiles {
        eprintln!("[legacy] perfil '{}': credenciais {}", p.name,
            if p.settings.access_key.is_empty() && p.settings.refresh_token.is_empty() { "AUSENTES" } else { "carregadas" });
    }
    assert!(dir.join("secrets.key").exists());
}

#[test]
fn secrets_legacy_dpapi_blob_is_read_after_upgrade() {
    // Instalação feita com a versão anterior: secrets.dat é o JSON dos segredos protegido
    // direto com DPAPI, sem secrets.key. Depois de atualizar, os segredos precisam
    // continuar acessíveis (ou ser migrados), não sumir em silêncio.
    let w = workdir();
    let mut legacy = crate::secrets::envelope::ProtectedSecrets::default();
    legacy.cloud_profiles.insert(
        "perfil-1".to_string(),
        crate::secrets::envelope::CloudSecrets { access_key: "AKIA-TESTE".to_string(), secret_key: "segredo".to_string(), refresh_token: String::new() },
    );
    let blob = crate::secrets::dpapi::protect(&serde_json::to_vec(&legacy).unwrap()).unwrap();
    fs::write(w.path().join("secrets.dat"), blob).unwrap();

    // CloudSettings implementa Drop (zera credenciais), então sem `..Default::default()`.
    let mut settings = crate::models::CloudSettings::default();
    settings.provider = crate::models::CloudProvider::S3;
    let mut cfg = AppConfig {
        global_settings: global_settings(&w.path().join("destino")),
        cloud_profiles: vec![CloudProfile { id: "perfil-1".to_string(), name: "R2".to_string(), settings }],
        jobs: vec![],
        secrets_needs_unlock: false,
    };
    crate::secrets::inject(&mut cfg, w.path(), &crate::secrets::DekCache::new());
    assert_eq!(cfg.cloud_profiles[0].settings.access_key, "AKIA-TESTE", "segredos do formato anterior sumiram após a atualização (secrets_needs_unlock={})", cfg.secrets_needs_unlock);
}

#[test]
fn secrets_legacy_file_is_migrated_to_envelope_format() {
    // JSON exatamente como a versão anterior gravava (src/secrets.rs do branch
    // codex/correcoes-integridade-seguranca), protegido direto com DPAPI.
    let w = workdir();
    let legacy_json = serde_json::json!({
        "global_encryption_key": "chave-global",
        "job_encryption_keys": { "job-1": "chave-job" },
        "cloud_profiles": { "perfil-1": { "access_key": "AKIA-TESTE", "secret_key": "segredo", "refresh_token": "" } },
        "webhook_url": "",
        "telegram_bot_token": "",
        "telegram_chat_id": ""
    });
    let blob = crate::secrets::dpapi::protect(&serde_json::to_vec(&legacy_json).unwrap()).unwrap();
    fs::write(w.path().join("secrets.dat"), &blob).unwrap();

    let make_cfg = || {
        let mut settings = crate::models::CloudSettings::default();
        settings.provider = crate::models::CloudProvider::S3;
        let mut j = job("Legado", &w.path().join("origem"), &w.path().join("destino"), BackupMode::Full, BackupFormat::Folder);
        j.job_id = "job-1".to_string();
        AppConfig {
            global_settings: global_settings(&w.path().join("destino")),
            cloud_profiles: vec![CloudProfile { id: "perfil-1".to_string(), name: "R2".to_string(), settings }],
            jobs: vec![j],
            secrets_needs_unlock: false,
        }
    };

    let mut cfg = make_cfg();
    crate::secrets::inject(&mut cfg, w.path(), &crate::secrets::DekCache::new());
    assert_eq!(cfg.cloud_profiles[0].settings.access_key, "AKIA-TESTE");
    assert_eq!(cfg.global_settings.encryption_key, "chave-global");
    assert_eq!(cfg.jobs[0].encryption_key, "chave-job");

    crate::secrets::migrate_if_needed(&cfg, w.path()).unwrap();
    assert!(w.path().join("secrets.key").exists(), "migração deve gerar secrets.key");
    assert_eq!(fs::read(w.path().join("secrets.dat.legacy.bak")).unwrap(), blob, "cópia do arquivo antigo deve ser preservada");
    let config_json = fs::read_to_string(w.path().join("config.json")).unwrap();
    assert!(!config_json.contains("AKIA-TESTE"), "config.json não pode ficar com segredo em texto puro");

    // Depois de migrado, uma leitura nova (sem cache) pelo formato novo traz tudo de volta.
    let mut reloaded = make_cfg();
    crate::secrets::inject(&mut reloaded, w.path(), &crate::secrets::DekCache::new());
    assert_eq!(reloaded.cloud_profiles[0].settings.secret_key, "segredo");
    assert_eq!(reloaded.jobs[0].encryption_key, "chave-job");
    assert!(crate::secrets::legacy::try_read(&fs::read(w.path().join("secrets.dat")).unwrap()).is_none(), "secrets.dat deve estar no formato novo");
}
