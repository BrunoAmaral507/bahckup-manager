use std::path::Path;
use std::fs::File;
// No std::io imports needed since we use std::io::copy
use zip::{ZipWriter, CompressionMethod};

pub fn zip_specific_files(src: &Path, files: &[String], dst: &Path, job_id: Option<&str>, total_bytes: u64) -> Result<(), String> {
    // Sem o total a barra ficava parada em 0% durante a compactação inteira.
    let total_bytes = if total_bytes > 0 || job_id.is_none() {
        total_bytes
    } else {
        files.iter().filter_map(|f| std::fs::metadata(src.join(f)).ok()).map(|m| m.len()).sum()
    };
    // O modo Pasta cria o destino; o Zip falhava com "os error 3" se a pasta não existisse.
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = File::create(dst).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // M6: Rastrear diretórios já adicionados para evitar duplicatas
    let mut added_dirs = std::collections::HashSet::new();
    
    let mut processed_bytes = 0u64;
    // We assume the source is the root of the zip
    for rel_path in files {
        let path = src.join(rel_path);
        if path.is_file() {
            let name = rel_path.replace("\\", "/");
            // Create parent directories in zip
            let mut parts: Vec<&str> = name.split('/').collect();
            parts.pop(); // remove filename
            let mut current_dir = String::new();
            for part in parts {
                current_dir.push_str(part);
                current_dir.push('/');
                if added_dirs.insert(current_dir.clone()) {
                    let _ = zip.add_directory(&current_dir, options);
                }
            }
            
            // H11: Streaming copy — evita carregar arquivo inteiro na RAM
            let mut f = File::open(&path).map_err(|e| e.to_string())?;
            // Zip64 só para arquivos que passam do limite de 4 GiB do formato clássico —
            // sem isso o zip falhava com "Large file option has not been set".
            let is_large = f.metadata().map(|m| m.len() >= u32::MAX as u64).unwrap_or(false);
            zip.start_file(&name, options.large_file(is_large)).map_err(|e| e.to_string())?;
            let bytes_copied = std::io::copy(&mut f, &mut zip).map_err(|e| e.to_string())?;
            
            processed_bytes += bytes_copied;
            if let Some(id) = job_id {
                let progress = if total_bytes > 0 { (processed_bytes as f64 / total_bytes as f64 * 100.0) as f32 } else { 0.0 };
                crate::models::JobStatus::write(id, "Compactando arquivos...", progress);
            }
        }
    }
    
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn read_zip_entry(zip_path: &Path, entry_name: &str) -> Vec<u8> {
        let file = File::open(zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut entry = archive.by_name(entry_name).unwrap();
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).unwrap();
        buf
    }

    #[test]
    fn zip_specific_files_preserves_content_and_nested_paths() {
        let src = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(src.path().join("sub")).unwrap();
        std::fs::write(src.path().join("root.txt"), b"conteudo raiz").unwrap();
        std::fs::write(src.path().join("sub").join("nested.txt"), b"conteudo aninhado").unwrap();

        let dst = src.path().join("out.zip");
        let files = vec!["root.txt".to_string(), "sub/nested.txt".to_string()];
        zip_specific_files(src.path(), &files, &dst, None, 0).unwrap();

        assert_eq!(read_zip_entry(&dst, "root.txt"), b"conteudo raiz");
        assert_eq!(read_zip_entry(&dst, "sub/nested.txt"), b"conteudo aninhado");
    }

    #[test]
    fn zip_specific_files_skips_missing_files_without_failing() {
        let src = tempfile::tempdir().unwrap();
        std::fs::write(src.path().join("existe.txt"), b"ok").unwrap();

        let dst = src.path().join("out.zip");
        let files = vec!["existe.txt".to_string(), "nao_existe.txt".to_string()];
        let result = zip_specific_files(src.path(), &files, &dst, None, 0);

        assert!(result.is_ok());
        assert_eq!(read_zip_entry(&dst, "existe.txt"), b"ok");
    }

    #[cfg(windows)]
    #[test]
    fn zip_specific_files_normalizes_windows_path_separators() {
        let src = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(src.path().join("sub")).unwrap();
        std::fs::write(src.path().join("sub").join("f.txt"), b"x").unwrap();

        let dst = src.path().join("out.zip");
        let files = vec!["sub\\f.txt".to_string()];
        zip_specific_files(src.path(), &files, &dst, None, 0).unwrap();

        // Deve estar acessível com separador '/' dentro do zip (padrão do formato)
        assert_eq!(read_zip_entry(&dst, "sub/f.txt"), b"x");
    }

    #[test]
    fn progresso_da_compactacao_anda_sem_total_informado() {
        let src = tempfile::tempdir().unwrap();
        std::fs::write(src.path().join("a.txt"), b"aaaa").unwrap();
        std::fs::write(src.path().join("b.txt"), b"bbbb").unwrap();
        let dst = src.path().join("out.zip");
        let id = "job-progresso-zip";

        zip_specific_files(src.path(), &["a.txt".to_string(), "b.txt".to_string()], &dst, Some(id), 0).unwrap();

        let progresso = crate::models::status::RAM_STATUS.read().unwrap()[id].progress;
        crate::models::JobStatus::clear(id);
        assert_eq!(progresso, 100.0, "com total 0 a barra ficava parada em 0%");
    }

    #[test]
    fn zip_specific_files_creates_missing_destination_folder() {
        let src = tempfile::tempdir().unwrap();
        std::fs::write(src.path().join("f.txt"), b"x").unwrap();

        let dst = src.path().join("nao").join("existe").join("out.zip");
        zip_specific_files(src.path(), &["f.txt".to_string()], &dst, None, 0).unwrap();

        assert_eq!(read_zip_entry(&dst, "f.txt"), b"x");
    }
}

