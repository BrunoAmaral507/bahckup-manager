use rusqlite::{Connection, Result, Row};
#[cfg(not(test))]
use crate::system::get_data_dir;
use std::sync::{Mutex, OnceLock};

static DB_CONN: OnceLock<Mutex<Connection>> = OnceLock::new();

fn get_conn() -> std::sync::MutexGuard<'static, Connection> {
    let mutex = DB_CONN.get_or_init(|| {
        // Em `cargo test`, nunca tocar no history.db real do usuário: usar
        // sempre um banco em memória isolado por processo de teste.
        #[cfg(test)]
        {
            Mutex::new(Connection::open_in_memory().expect("Falha ao inicializar banco de dados em memória para testes"))
        }
        #[cfg(not(test))]
        {
            let db_path = get_data_dir().join("history.db");
            match Connection::open(&db_path) {
                Ok(conn) => {
                    apply_pragmas(&conn);
                    Mutex::new(conn)
                }
                Err(e) => {
                    eprintln!("[DB] Falha ao abrir banco de dados físico em {:?}: {}. Usando banco em memória.", db_path, e);
                    Mutex::new(Connection::open_in_memory().expect("Falha ao inicializar banco de dados em memória"))
                }
            }
        }
    });
    // H1: Recupera de mutex envenenado em vez de panic
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            eprintln!("[DB] Mutex envenenado, recuperando...");
            poisoned.into_inner()
        }
    }
}

/// H: TUI e daemon são processos distintos abrindo o mesmo `history.db`.
/// Sem WAL, uma leitura da TUI que caia junto com uma escrita do daemon falha na hora, e
/// sem `busy_timeout` (padrão 0 no rusqlite) nem espera: a tela de logos, que recarrega a
/// cada segundo, engolia o erro e piscava vazia.
fn apply_pragmas(conn: &Connection) {
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
}

fn create_tables(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS Logs (
            id INTEGER PRIMARY KEY,
            job_id TEXT NOT NULL,
            execution_time TEXT NOT NULL,
            status TEXT NOT NULL,
            error_message TEXT,
            backup_size_bytes INTEGER DEFAULT 0,
            duration_ms INTEGER DEFAULT 0
        )",
        (),
    )?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS StorageHistory (
            id INTEGER PRIMARY KEY,
            timestamp TEXT NOT NULL,
            local_bytes INTEGER NOT NULL,
            cloud_bytes INTEGER NOT NULL
        )",
        (),
    )?;

    // H: `search_logs` filtra por job_id e por data, e o painel conta erros por status.
    // Sem índice tudo isso era varredura da tabela inteira, que só cresce.
    conn.execute("CREATE INDEX IF NOT EXISTS idx_logs_job_id ON Logs(job_id)", ())?;
    conn.execute("CREATE INDEX IF NOT EXISTS idx_logs_execution_time ON Logs(execution_time)", ())?;
    conn.execute("CREATE INDEX IF NOT EXISTS idx_logs_status ON Logs(status)", ())?;

    Ok(())
}

/// Mantém só as linhas mais recentes. A tabela não tinha poda nenhuma: num agendamento de
/// 10 em 10 minutos são ~50 mil linhas por ano, por job, crescendo para sempre.
const MAX_LOG_ROWS: i64 = 50_000;
const MAX_STORAGE_ROWS: i64 = 5_000;

fn prune_old_rows(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM Logs WHERE id <= (SELECT MAX(id) FROM Logs) - ?1",
        [MAX_LOG_ROWS],
    )?;
    conn.execute(
        "DELETE FROM StorageHistory WHERE id <= (SELECT MAX(id) FROM StorageHistory) - ?1",
        [MAX_STORAGE_ROWS],
    )?;
    Ok(())
}

/// Copia o banco para `dest_dir` de forma consistente, mesmo com o daemon escrevendo.
///
/// H: a troca de pasta de dados copiava `history.db` com `fs_extra` enquanto o daemon o
/// tinha aberto — e agora, com WAL ligado, parte do conteúdo mais recente nem está no
/// arquivo principal. A API de backup online do SQLite resolve os dois casos.
pub fn backup_to(dest_dir: &std::path::Path) -> std::result::Result<(), String> {
    let dest = dest_dir.join("history.db");
    let conn = get_conn();
    conn.backup(rusqlite::MAIN_DB, &dest, None::<fn(rusqlite::backup::Progress)>)
        .map_err(|e| format!("Falha ao copiar o banco de histórico: {}", e))?;
    // Sobras de uma cópia de arquivo anterior confundiriam o SQLite ao abrir o destino.
    for sufixo in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(dest_dir.join(format!("history.db{}", sufixo)));
    }
    Ok(())
}

pub fn init_db() -> Result<()> {
    let conn = get_conn();
    create_tables(&conn)?;
    prune_old_rows(&conn)
}

/// Reabre a conexão em um novo diretório de dados, substituindo a conexão atual.
///
/// `DB_CONN` é inicializada preguiçosamente apenas uma vez via `OnceLock` — chamar
/// `init_db()` de novo depois de mudar a pasta de dados NÃO reabre nada, porque
/// `get_or_init` só roda o inicializador na primeira chamada de toda a vida do processo.
/// Esta função existe justamente para o fluxo de "Configurações → Pasta de Dados": ela
/// abre a conexão no novo caminho e a troca dentro do Mutex já existente, então todas as
/// leituras/escritas seguintes (nesta mesma execução do processo) passam a usar o novo
/// arquivo, sem precisar reiniciar o app.
pub fn reopen_at(new_data_dir: &std::path::Path) -> std::result::Result<(), String> {
    let db_path = new_data_dir.join("history.db");
    let new_conn = Connection::open(&db_path).map_err(|e| e.to_string())?;
    apply_pragmas(&new_conn);
    create_tables(&new_conn).map_err(|e| e.to_string())?;

    match DB_CONN.get() {
        None => {
            // Nenhuma conexão foi aberta ainda nesta execução: inicializa direto.
            let _ = DB_CONN.set(Mutex::new(new_conn));
        }
        Some(mutex) => {
            let mut guard = match mutex.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            *guard = new_conn;
        }
    }
    Ok(())
}

pub fn log_execution(job_id: &str, status: &str, error_message: Option<&str>) -> Result<()> {
    let conn = get_conn();
    let now = chrono::Utc::now().to_rfc3339();
    
    conn.execute(
        "INSERT INTO Logs (job_id, execution_time, status, error_message) VALUES (?1, ?2, ?3, ?4)",
        (job_id, now, status, error_message),
    )?;
    
    Ok(())
}

pub fn log_execution_full(job_id: &str, status: &str, error_message: Option<&str>, size_bytes: u64, duration_ms: u64) -> Result<()> {
    let conn = get_conn();
    let now = chrono::Utc::now().to_rfc3339();
    
    conn.execute(
        "INSERT INTO Logs (job_id, execution_time, status, error_message, backup_size_bytes, duration_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (job_id, &now, status, error_message, size_bytes as i64, duration_ms as i64),
    )?;
    
    Ok(())
}

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct LogEntry {
    pub id: i64,
    pub job_id: String,
    pub execution_time: String,
    pub status: String,
    pub error_message: Option<String>,
    pub backup_size_bytes: i64,
    pub duration_ms: i64,
}

// M2: Helper extraído para eliminar duplicação do mapeamento de row → LogEntry
fn map_log_row(row: &Row) -> rusqlite::Result<LogEntry> {
    Ok(LogEntry {
        id: row.get(0)?,
        job_id: row.get(1)?,
        execution_time: row.get(2)?,
        status: row.get(3)?,
        error_message: row.get(4)?,
        backup_size_bytes: row.get(5)?,
        duration_ms: row.get(6)?,
    })
}

pub fn get_logs(limit: usize) -> Result<Vec<LogEntry>> {
    let conn = get_conn();
    
    let mut stmt = conn.prepare(
        "SELECT id, job_id, execution_time, status, error_message, 
                COALESCE(backup_size_bytes, 0), COALESCE(duration_ms, 0)
         FROM Logs ORDER BY id DESC LIMIT ?1"
    )?;
    
    let entries = stmt.query_map([limit as i64], map_log_row)?;
    entries.collect()
}

pub fn search_logs(
    limit: usize,
    text_query: &str,
    date_start: Option<&str>,
    date_end: Option<&str>,
    job_ids: &[String]
) -> Result<Vec<LogEntry>> {
    let conn = get_conn();
    
    let mut sql = "SELECT id, job_id, execution_time, status, error_message, 
                   COALESCE(backup_size_bytes, 0), COALESCE(duration_ms, 0)
                   FROM Logs WHERE 1=1".to_string();
    
    let mut params: Vec<rusqlite::types::Value> = Vec::new();
    
    if let Some(s) = date_start {
        sql.push_str(" AND execution_time >= ?");
        params.push(rusqlite::types::Value::Text(s.to_string()));
    }
    
    if let Some(e) = date_end {
        sql.push_str(" AND execution_time <= ?");
        params.push(rusqlite::types::Value::Text(format!("{}~", e)));
    }
    
    if !text_query.is_empty() {
        sql.push_str(" AND (status LIKE ? ESCAPE '\\' OR execution_time LIKE ? ESCAPE '\\' OR COALESCE(error_message, '') LIKE ? ESCAPE '\\'");
        let escaped_query = text_query.replace('%', "\\%").replace('_', "\\_");
        let like_query = format!("%{}%", escaped_query);
        let like_val = rusqlite::types::Value::Text(like_query);
        params.push(like_val.clone());
        params.push(like_val.clone());
        params.push(like_val);
        
        if !job_ids.is_empty() {
            sql.push_str(" OR job_id IN (");
            for (i, id) in job_ids.iter().enumerate() {
                if i > 0 { sql.push_str(", "); }
                sql.push('?');
                params.push(rusqlite::types::Value::Text(id.clone()));
            }
            sql.push(')');
        }
        sql.push(')');
    }
    
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    params.push(rusqlite::types::Value::Integer(limit as i64));
    
    let mut stmt = conn.prepare(&sql)?;
    
    let entries = stmt.query_map(rusqlite::params_from_iter(params.iter()), map_log_row)?;
    entries.collect()
}

pub fn get_all_logs() -> Result<Vec<LogEntry>> {
    let conn = get_conn();
    
    let mut stmt = conn.prepare(
        "SELECT id, job_id, execution_time, status, error_message, 
                COALESCE(backup_size_bytes, 0), COALESCE(duration_ms, 0)
         FROM Logs ORDER BY id DESC"
    )?;
    
    let entries = stmt.query_map([], map_log_row)?;
    entries.collect()
}


pub fn clear_all_logs() -> Result<()> {
    let conn = get_conn();
    conn.execute("DELETE FROM Logs", [])?;
    Ok(())
}

pub fn delete_log(id: i64) -> Result<()> {
    let conn = get_conn();
    conn.execute("DELETE FROM Logs WHERE id = ?1", [id])?;
    Ok(())
}

pub fn delete_logs(ids: &[i64]) -> Result<()> {
    let mut conn = get_conn();
    let tx = conn.transaction()?;
    for &id in ids {
        tx.execute("DELETE FROM Logs WHERE id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(())
}


#[allow(dead_code)]
pub fn get_log_count_for_job(job_id: &str) -> Result<i64> {
    let conn = get_conn();
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM Logs WHERE job_id = ?1",
        [job_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

pub fn get_total_error_count() -> Result<i64> {
    let conn = get_conn();
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM Logs WHERE status = 'ERROR'",
        [],
        |row| row.get(0),
    )?;
    Ok(count)
}

/// Total real de execuções registradas (não confundir com `db_logs.len()` na TUI,
/// que é limitado às últimas 100 linhas carregadas para exibição).
pub fn get_total_log_count() -> Result<i64> {
    let conn = get_conn();
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM Logs",
        [],
        |row| row.get(0),
    )?;
    Ok(count)
}

pub fn record_storage_stats(local: u64, cloud: u64) -> Result<()> {
    let conn = get_conn();
    let now = chrono::Utc::now().to_rfc3339();
    
    // Check if the last record is recent (less than 30 mins) to avoid excessive points
    let last_time: Option<String> = conn.query_row(
        "SELECT timestamp FROM StorageHistory ORDER BY id DESC LIMIT 1",
        [],
        |row| row.get(0)
    ).ok();

    if let Some(t) = last_time {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&t) {
            let diff = chrono::Utc::now().signed_duration_since(dt.with_timezone(&chrono::Utc));
            if diff.num_minutes() < 30 {
                return Ok(());
            }
        }
    }

    conn.execute(
        "INSERT INTO StorageHistory (timestamp, local_bytes, cloud_bytes) VALUES (?1, ?2, ?3)",
        (now, local as i64, cloud as i64),
    )?;
    
    Ok(())
}

pub fn get_storage_history(limit: usize) -> Result<Vec<(u64, u64)>> {
    let conn = get_conn();
    let mut stmt = conn.prepare(
        "SELECT local_bytes, cloud_bytes FROM StorageHistory ORDER BY id DESC LIMIT ?1"
    )?;
    
    let entries = stmt.query_map([limit as i64], |row| {
        Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64))
    })?;
    
    let mut result: Vec<(u64, u64)> = entries.collect::<Result<_>>()?;
    result.reverse(); // Older to newer
    Ok(result)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // `DB_CONN` é um singleton por processo (mesmo em memória): sem essa trava,
    // testes rodando em paralelo (padrão do `cargo test`) leriam/escreveriam
    // nas mesmas tabelas ao mesmo tempo e se corromperiam mutuamente.
    pub(crate) static TEST_DB_LOCK: Mutex<()> = Mutex::new(());

    /// Trava a suíte de testes de banco e devolve as tabelas a um estado limpo.
    fn setup() -> std::sync::MutexGuard<'static, ()> {
        let guard = TEST_DB_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        init_db().unwrap();
        let conn = get_conn();
        conn.execute("DELETE FROM Logs", []).unwrap();
        conn.execute("DELETE FROM StorageHistory", []).unwrap();
        drop(conn);
        guard
    }

    #[test]
    fn init_db_is_idempotent() {
        let _g = setup();
        assert!(init_db().is_ok());
        assert!(init_db().is_ok());
    }

    #[test]
    fn log_execution_full_roundtrips_through_get_logs() {
        let _g = setup();
        log_execution_full("job-a", "SUCCESS", None, 1024, 500).unwrap();

        let logs = get_logs(10).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].job_id, "job-a");
        assert_eq!(logs[0].status, "SUCCESS");
        assert_eq!(logs[0].error_message, None);
        assert_eq!(logs[0].backup_size_bytes, 1024);
        assert_eq!(logs[0].duration_ms, 500);
    }

    #[test]
    fn log_execution_stores_error_message() {
        let _g = setup();
        log_execution("job-b", "ERROR", Some("falha simulada")).unwrap();

        let logs = get_logs(10).unwrap();
        assert_eq!(logs[0].error_message, Some("falha simulada".to_string()));
        // log_execution (sem _full) não seta tamanho/duração: devem vir zerados via COALESCE.
        assert_eq!(logs[0].backup_size_bytes, 0);
        assert_eq!(logs[0].duration_ms, 0);
    }

    #[test]
    fn get_logs_respects_limit_and_newest_first_order() {
        let _g = setup();
        for i in 0..5 {
            log_execution("job-c", &format!("STATUS_{}", i), None).unwrap();
        }

        let logs = get_logs(2).unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].status, "STATUS_4", "o mais recente (maior id) deve vir primeiro");
        assert_eq!(logs[1].status, "STATUS_3");
    }

    #[test]
    fn search_logs_filters_by_text_query() {
        let _g = setup();
        log_execution("job-d", "SUCCESS", None).unwrap();
        log_execution("job-e", "ERROR", Some("disco cheio")).unwrap();

        let results = search_logs(10, "disco", None, None, &[]).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].job_id, "job-e");
    }

    #[test]
    fn search_logs_escapes_percent_and_underscore_in_query() {
        let _g = setup();
        log_execution("job-f", "ERROR", Some("100% cheio")).unwrap();
        log_execution("job-g", "ERROR", Some("100X cheio")).unwrap();

        // Sem escaping, "%" e "_" seriam wildcards do LIKE e casariam com ambos.
        let results = search_logs(10, "100% cheio", None, None, &[]).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].job_id, "job-f");
    }

    #[test]
    fn search_logs_filters_by_job_ids_when_text_query_present() {
        let _g = setup();
        log_execution("job-target", "SUCCESS", None).unwrap();
        log_execution("job-other", "SUCCESS", None).unwrap();

        let results = search_logs(10, "algo_que_nao_bate_em_nada", None, None, &["job-target".to_string()]).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].job_id, "job-target");
    }

    #[test]
    fn search_logs_filters_by_date_range() {
        let _g = setup();
        let conn = get_conn();
        conn.execute(
            "INSERT INTO Logs (job_id, execution_time, status) VALUES (?1, ?2, ?3)",
            ("job-old", "2020-01-01T00:00:00+00:00", "SUCCESS"),
        ).unwrap();
        conn.execute(
            "INSERT INTO Logs (job_id, execution_time, status) VALUES (?1, ?2, ?3)",
            ("job-new", "2030-01-01T00:00:00+00:00", "SUCCESS"),
        ).unwrap();
        drop(conn);

        let results = search_logs(10, "", Some("2025-01-01"), None, &[]).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].job_id, "job-new");
    }

    #[test]
    fn clear_all_logs_removes_everything() {
        let _g = setup();
        log_execution("job-h", "SUCCESS", None).unwrap();
        clear_all_logs().unwrap();
        assert!(get_logs(10).unwrap().is_empty());
    }

    #[test]
    fn delete_log_removes_only_the_targeted_row() {
        let _g = setup();
        log_execution("job-i", "SUCCESS", None).unwrap();
        log_execution("job-j", "SUCCESS", None).unwrap();
        let logs = get_logs(10).unwrap();
        let id_to_delete = logs.iter().find(|l| l.job_id == "job-i").unwrap().id;

        delete_log(id_to_delete).unwrap();

        let remaining = get_logs(10).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].job_id, "job-j");
    }

    #[test]
    fn delete_logs_batch_removes_all_targeted_rows_transactionally() {
        let _g = setup();
        log_execution("job-k", "SUCCESS", None).unwrap();
        log_execution("job-l", "SUCCESS", None).unwrap();
        log_execution("job-m", "SUCCESS", None).unwrap();
        let ids: Vec<i64> = get_logs(10).unwrap().iter().map(|l| l.id).collect();

        delete_logs(&ids[..2]).unwrap();

        assert_eq!(get_logs(10).unwrap().len(), 1);
    }

    #[test]
    fn get_total_error_count_counts_only_error_status() {
        let _g = setup();
        log_execution("job-n", "SUCCESS", None).unwrap();
        log_execution("job-o", "ERROR", Some("x")).unwrap();
        log_execution("job-p", "ERROR", Some("y")).unwrap();

        assert_eq!(get_total_error_count().unwrap(), 2);
    }

    #[test]
    fn get_total_log_count_counts_all_regardless_of_get_logs_limit() {
        let _g = setup();
        for i in 0..5 {
            log_execution(&format!("job-{}", i), "SUCCESS", None).unwrap();
        }

        // get_logs(2) simula a UI paginando, mas o total real deve contar tudo.
        assert_eq!(get_logs(2).unwrap().len(), 2);
        assert_eq!(get_total_log_count().unwrap(), 5);
    }

    #[test]
    fn get_log_count_for_job_filters_by_job_id() {
        let _g = setup();
        log_execution("job-q", "SUCCESS", None).unwrap();
        log_execution("job-q", "SUCCESS", None).unwrap();
        log_execution("job-r", "SUCCESS", None).unwrap();

        assert_eq!(get_log_count_for_job("job-q").unwrap(), 2);
        assert_eq!(get_log_count_for_job("job-r").unwrap(), 1);
    }

    #[test]
    fn record_storage_stats_skips_insert_within_30_minute_window() {
        let _g = setup();
        record_storage_stats(100, 200).unwrap();
        record_storage_stats(999, 999).unwrap(); // chamada logo em seguida: deve ser ignorada

        let history = get_storage_history(10).unwrap();
        assert_eq!(history.len(), 1, "a segunda chamada dentro de 30min nao deveria gerar um novo ponto");
        assert_eq!(history[0], (100, 200));
    }

    #[test]
    fn get_storage_history_returns_oldest_to_newest() {
        let _g = setup();
        let conn = get_conn();
        conn.execute(
            "INSERT INTO StorageHistory (timestamp, local_bytes, cloud_bytes) VALUES (?1, ?2, ?3)",
            ("2020-01-01T00:00:00+00:00", 1i64, 1i64),
        ).unwrap();
        conn.execute(
            "INSERT INTO StorageHistory (timestamp, local_bytes, cloud_bytes) VALUES (?1, ?2, ?3)",
            ("2020-01-02T00:00:00+00:00", 2i64, 2i64),
        ).unwrap();
        drop(conn);

        let history = get_storage_history(10).unwrap();
        assert_eq!(history, vec![(1, 1), (2, 2)], "mais antigo primeiro, apos o reverse()");
    }
}
