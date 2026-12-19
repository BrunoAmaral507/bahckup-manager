use std::path::Path;
use std::fs;
use serde::{Serialize, Deserialize};

use crate::models::{JobConfig, GlobalSettings};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyReport {
    pub job_name: String,
    pub total_blocks: usize,
    pub ok_blocks: usize,
    pub corrupt_blocks: Vec<String>,
    pub missing_blocks: Vec<String>,
    pub duration_ms: u128,
}

impl VerifyReport {
    pub fn is_healthy(&self) -> bool {
        self.corrupt_blocks.is_empty() && self.missing_blocks.is_empty()
    }
}

pub fn verify_job_integrity(
    job: &JobConfig,
    global_settings: &GlobalSettings,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<VerifyReport, String> {
    let start = std::time::Instant::now();
    let _ = tx.send(format!("🔍 Iniciando verificação de integridade: {}", job.name));

    let base_dest = if job.use_global_destination {
        &global_settings.destination
    } else {
        &job.destination_path
    };

    let blocks_dir = Path::new(base_dest).join("blocks");

    if !blocks_dir.exists() {
        // H: no envio direto para a nuvem não existe `blocks/` local, e isto devolvia erro
        // a cada intervalo de verificação. O usuário via a opção ligada e achava que os
        // backups estavam sendo conferidos, quando nada era conferido nunca. O recado
        // agora é explícito e o relatório sai vazio em vez de virar erro repetido.
        let upload_mode = if job.use_global_upload_mode { global_settings.upload_mode } else { job.upload_mode };
        if upload_mode == crate::models::UploadMode::DirectToCloud {
            let _ = tx.send(format!(
                "ℹ Verificação de integridade não se aplica a '{}': no envio direto para a nuvem os blocos não ficam no disco local. Use o modo 'Staging Local' para poder conferi-los.",
                job.name
            ));
            return Ok(VerifyReport {
                job_name: job.name.clone(),
                total_blocks: 0,
                ok_blocks: 0,
                corrupt_blocks: Vec::new(),
                missing_blocks: Vec::new(),
                duration_ms: start.elapsed().as_millis(),
            });
        }
        return Err("Pasta de blocos não encontrada. A verificação só funciona com o modo Deduplicado (Blocos).".to_string());
    }

    // Encontrar o manifesto mais recente
    let manifest_path = find_latest_manifest(Path::new(base_dest), &job.name)?;
    let _ = tx.send(format!("📄 Usando manifesto: {:?}", manifest_path.file_name().unwrap_or_default()));

    let manifest_content = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Erro ao ler manifesto: {}", e))?;
    let manifest: crate::backup::deduplication::BlockManifest = serde_json::from_str(&manifest_content)
        .map_err(|e| format!("Erro ao parsear manifesto: {}", e))?;

    // Coletar todos os hashes únicos referenciados
    let mut all_hashes_set = std::collections::HashSet::new();
    for file_blocks in manifest.files.values() {
        for hash in &file_blocks.blocks {
            all_hashes_set.insert(hash.clone());
        }
    }
    
    let all_hashes: Vec<String> = all_hashes_set.into_iter().collect();

    let total_blocks = all_hashes.len();
    let mut ok_blocks = 0;
    let mut corrupt_blocks: Vec<String> = Vec::new();
    let mut missing_blocks: Vec<String> = Vec::new();

    // H: respeitar a chave e a compressão específicas do job (mesma resolução usada em
    // execute_backup) — usar só a configuração global fazia jobs com chave/compressão
    // próprias reportarem falso-positivo de blocos corrompidos.
    let enc_key = crate::backup::utils::job_encryption_key(job, global_settings)?;
    let enable_compression = crate::backup::utils::resolve_dedup_compression(job.use_global_compression, job.enable_compression, global_settings.enable_compression);

    // Senha trocada depois do último backup: não dá para conferir, e chamar os blocos de
    // corrompidos seria alarme falso. O próximo backup regrava tudo com a senha nova.
    if all_hashes.iter().any(|h| crate::backup::encryption::bloco_de_outra_senha(h, enc_key.as_ref())) {
        return Err(format!("O último backup de '{}' foi feito com outra senha e não pode ser conferido. Rode um backup para gravá-lo com a senha atual.", job.name));
    }

    for (i, hash) in all_hashes.iter().enumerate() {
        let block_path = blocks_dir.join(hash);

        if !block_path.exists() {
            missing_blocks.push(hash.clone());
            continue;
        }

        match fs::read(&block_path) {
            Ok(data) => {
                match crate::backup::encryption::abrir_bloco(&data, hash, enc_key.as_ref(), enable_compression) {
                    Ok(_) => ok_blocks += 1,
                    Err(_) => corrupt_blocks.push(hash.clone()),
                }
            }
            Err(_) => {
                missing_blocks.push(hash.clone());
            }
        }

        if (i + 1) % 500 == 0 || i + 1 == total_blocks {
            let _ = tx.send(format!("🔍 Verificando bloco {}/{}", i + 1, total_blocks));
        }
    }

    let duration_ms = start.elapsed().as_millis();

    let report = VerifyReport {
        job_name: job.name.clone(),
        total_blocks,
        ok_blocks,
        corrupt_blocks,
        missing_blocks,
        duration_ms,
    };

    if report.is_healthy() {
        let _ = tx.send(format!("✅ Verificação concluída: {} blocos verificados, todos íntegros ({}ms)", total_blocks, duration_ms));
    } else {
        let _ = tx.send(format!("Verificação concluída: {} corrompidos, {} ausentes ({}ms)", report.corrupt_blocks.len(), report.missing_blocks.len(), duration_ms));
    }

    Ok(report)
}

fn find_latest_manifest(base_dest: &Path, job_name: &str) -> Result<std::path::PathBuf, String> {
    let mut manifests: Vec<std::path::PathBuf> = Vec::new();
    
    if let Ok(entries) = fs::read_dir(base_dest) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if crate::backup::utils::backup_belongs_to_job(&name, job_name) && name.ends_with(".manifest.json") {
                manifests.push(entry.path());
            }
        }
    }

    manifests.sort();
    manifests.last().cloned()
        .ok_or_else(|| format!("Nenhum manifesto encontrado para o job '{}'. Certifique-se de que o job usa o modo Deduplicado (Blocos).", job_name))
}
