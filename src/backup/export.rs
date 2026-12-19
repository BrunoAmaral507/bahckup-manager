use std::path::Path;
use std::fs::File;
use std::io::Write;
use crate::database::get_all_logs;

pub fn export_logs_json(path: &Path) -> Result<(), String> {
    let logs = get_all_logs().map_err(|e| format!("Erro ao buscar logs: {}", e))?;
    let json = serde_json::to_string_pretty(&logs).map_err(|e| format!("Erro ao gerar JSON: {}", e))?;
    
    let mut file = File::create(path).map_err(|e| format!("Erro ao criar arquivo: {}", e))?;
    file.write_all(json.as_bytes()).map_err(|e| format!("Erro ao escrever arquivo: {}", e))?;
    
    Ok(())
}

pub fn export_logs_csv(path: &Path) -> Result<(), String> {
    let logs = get_all_logs().map_err(|e| format!("Erro ao buscar logs: {}", e))?;
    
    let mut file = File::create(path).map_err(|e| format!("Erro ao criar arquivo: {}", e))?;
    
    // Header
    writeln!(file, "ID,JobID,Data,Status,Erro,Tamanho(Bytes),Duracao(ms)")
        .map_err(|e| format!("Erro ao escrever header CSV: {}", e))?;
    
    for log in logs {
        let err = csv_escape(&log.error_message.unwrap_or_default());
        writeln!(
            file, 
            "{},{},{},{},{},{},{}",
            log.id,
            csv_escape(&log.job_id),
            csv_escape(&log.execution_time),
            csv_escape(&log.status),
            err,
            log.backup_size_bytes,
            log.duration_ms
        ).map_err(|e| format!("Erro ao escrever linha CSV: {}", e))?;
    }
    
    Ok(())
}

// M12: Escaping RFC 4180 — envolve em aspas se contém vírgula, aspas ou newline.
//
// H: além disso, prefixa com apóstrofo um campo que comece com '=', '+', '-' ou '@'.
// Excel e LibreOffice tratam esse campo como fórmula ao abrir o arquivo, e a mensagem de
// erro de um backup é texto que vem de fora (caminho de arquivo, resposta do servidor):
// um erro contendo `=cmd|...` viraria comando ao abrir a planilha.
fn csv_escape(field: &str) -> String {
    let needs_formula_guard = field.starts_with(['=', '+', '-', '@']);
    let escaped = if needs_formula_guard {
        format!("'{}", field)
    } else {
        field.to_string()
    };
    if escaped.contains(',') || escaped.contains('"') || escaped.contains('\n') || escaped.contains('\r') {
        format!("\"{}\"", escaped.replace('"', "\"\""))
    } else {
        escaped
    }
}

#[cfg(test)]
mod tests {
    use super::csv_escape;

    #[test]
    fn csv_escape_quotes_fields_with_separators() {
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("diz \"oi\""), "\"diz \"\"oi\"\"\"");
        assert_eq!(csv_escape("simples"), "simples");
    }

    #[test]
    fn csv_escape_neutralizes_spreadsheet_formulas() {
        for perigoso in ["=1+1", "+1", "-1", "@SUM(A1)"] {
            let out = csv_escape(perigoso);
            assert!(out.starts_with('\''), "{} deveria virar texto, veio {}", perigoso, out);
        }
    }
}
