use crate::models::JobConfig;
use std::path::Path;
use std::collections::HashMap;
use crate::backup::utils::{scan_directory, FileCatalog};
use std::fs;

#[derive(Debug, Clone)]
pub struct DryRunReport {
    pub job_name: String,
    pub new_files: Vec<(String, u64)>,
    pub modified_files: Vec<(String, u64)>,
    pub deleted_files: Vec<String>,
    pub total_bytes_to_copy: u64,
    pub estimated_duration_secs: f64,
}

pub fn run_dry_run(
    job: &JobConfig,
) -> Result<DryRunReport, String> {
    if !Path::new(&job.source_path).exists() {
        return Err(format!("Origem inacessível: {}", job.source_path));
    }

    let catalog_path = crate::system::get_data_dir().join(format!("catalog_{}.json", job.job_id));
    let mut old_catalog = FileCatalog::default();
    
    if let Ok(data) = fs::read_to_string(&catalog_path) {
        if let Ok(parsed) = serde_json::from_str(&data) {
            old_catalog = parsed;
        }
    }

    // M3: Usar helper centralizado
    let exclude_set = crate::backup::utils::build_exclude_set(&job.exclude_rules);

    let mut current_catalog = HashMap::new();
    scan_directory(Path::new(&job.source_path), Path::new(&job.source_path), &mut current_catalog, &exclude_set)?;
    
    let mut new_files = Vec::new();
    let mut modified_files = Vec::new();
    let mut deleted_files = Vec::new();
    let mut total_bytes_to_copy = 0;

    let is_incremental = job.backup_mode == crate::models::BackupMode::IncrementalFile || 
                         job.backup_mode == crate::models::BackupMode::DeduplicatedBlock ||
                         job.backup_mode == crate::models::BackupMode::SmartFull;

    if is_incremental {
        for (path, state) in &current_catalog {
            match old_catalog.files.get(path) {
                Some(old_state) => {
                    if old_state != state {
                        modified_files.push((path.clone(), state.size));
                        total_bytes_to_copy += state.size;
                    }
                }
                None => {
                    new_files.push((path.clone(), state.size));
                    total_bytes_to_copy += state.size;
                }
            }
        }
        for path in old_catalog.files.keys() {
            if !current_catalog.contains_key(path) {
                deleted_files.push(path.clone());
            }
        }
    } else {
        for (path, state) in &current_catalog {
            new_files.push((path.clone(), state.size));
            total_bytes_to_copy += state.size;
        }
    }

    let speed_mb_s = 100.0;
    let mb_to_copy = total_bytes_to_copy as f64 / 1_048_576.0;
    let estimated_duration_secs = mb_to_copy / speed_mb_s;

    Ok(DryRunReport {
        job_name: job.name.clone(),
        new_files,
        modified_files,
        deleted_files,
        total_bytes_to_copy,
        estimated_duration_secs,
    })
}
