use serde::{Deserialize, Serialize};
use std::sync::{LazyLock, RwLock, Mutex};
use std::collections::HashMap;
use std::time::{Instant, Duration};

static DAEMON_STATUS_CACHE: Mutex<Option<(bool, Instant)>> = Mutex::new(None);

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct JobStatus {
    pub step: String,
    pub progress: f32, // 0 to 100
    #[serde(default = "default_multiplier")]
    pub multiplier: f32,
    #[serde(default)]
    pub offset: f32,
}

fn default_multiplier() -> f32 { 1.0 }

// Global RAM status storage for the IPC Server
pub static RAM_STATUS: LazyLock<RwLock<HashMap<String, JobStatus>>> = 
    LazyLock::new(|| RwLock::new(HashMap::new()));

impl JobStatus {
    pub fn write(job_id: &str, step: &str, progress: f32) {
        if let Ok(mut map) = RAM_STATUS.write() {
            let mut status = map.get(job_id).cloned().unwrap_or(Self { 
                step: String::new(), 
                progress: 0.0, 
                multiplier: 1.0, 
                offset: 0.0 
            });
            status.step = step.to_string();
            status.progress = progress;
            map.insert(job_id.to_string(), status);
        }
    }

    pub fn display_progress(&self) -> f32 {
        self.progress * self.multiplier + self.offset
    }

    // Called by TUI: connects to IPC Server to get status from Daemon RAM
    pub fn read(job_id: &str, ipc_port: u16) -> Option<Self> {
        // 1. Verificar cache do status do daemon
        let cache = DAEMON_STATUS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((online, last_check)) = *cache {
            if !online && last_check.elapsed() < Duration::from_secs(5) {
                return None;
            }
        }
        drop(cache);

        use std::io::{Read, Write};
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], ipc_port));
        
        match std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(50)) {
            Ok(mut stream) => {
                // Atualiza cache: Daemon está online
                let mut cache = DAEMON_STATUS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
                *cache = Some((true, Instant::now()));

                let req = serde_json::json!({"action": "get", "job_id": job_id}).to_string();
                if stream.write_all(req.as_bytes()).is_ok() {
                    let mut buf = String::new();
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(50)));
                    if stream.read_to_string(&mut buf).is_ok() {
                        if let Ok(status) = serde_json::from_str::<Self>(&buf) {
                            return Some(status);
                        }
                    }
                }
            }
            Err(_) => {
                // Atualiza cache: Daemon está offline
                let mut cache = DAEMON_STATUS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
                *cache = Some((false, Instant::now()));
            }
        }
        None
    }

    /// Define que pedaço da barra a etapa atual ocupa: o progresso dela (0 a 100) passa a
    /// aparecer como `offset + progresso * multiplier`.
    pub fn etapa(job_id: &str, offset: f32, multiplier: f32) {
        if let Ok(mut map) = RAM_STATUS.write() {
            let status = map.entry(job_id.to_string()).or_insert_with(|| Self {
                step: String::new(),
                progress: 0.0,
                multiplier: 1.0,
                offset: 0.0,
            });
            status.offset = offset;
            status.multiplier = multiplier;
            status.progress = 0.0;
        }
    }

    pub fn clear(job_id: &str) {
        if let Ok(mut map) = RAM_STATUS.write() {
            map.remove(job_id);
        }
    }
}

pub async fn start_ipc_server(port: u16) {
    use tokio::net::TcpListener;

    let addr = format!("127.0.0.1:{}", port);
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            // H: o daemon roda com a janela escondida, então este `eprintln!` não chega a
            // ninguém. Sem o servidor IPC a TUI nunca mostra progresso de backup, e o
            // usuário não tinha como descobrir que a porta estava ocupada.
            let msg = format!(
                "Não foi possível abrir a porta IPC {}: {}. A TUI não vai mostrar o progresso dos backups; troque a porta em Configurações.",
                addr, e
            );
            eprintln!("{}", msg);
            crate::system::log_startup_failure("ipc_bind", &msg);
            return;
        }
    };
    serve_ipc(listener).await
}

/// Atende os pedidos da TUI num listener já aberto. Separado do `bind` para o teste abrir
/// a porta ele mesmo: sondar uma porta efêmera antes do `bind` podia, no Linux, conectar a
/// sonda nela mesma (self-connect) e quebrar o teste.
async fn serve_ipc(listener: tokio::net::TcpListener) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Deserialize)]
    struct IpcRequest {
        action: String,
        job_id: String,
    }

    loop {
        if let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0; 512];
                if let Ok(n) = socket.read(&mut buf).await {
                    if n > 0 {
                        if let Ok(req_str) = std::str::from_utf8(&buf[..n]) {
                            if let Ok(req) = serde_json::from_str::<IpcRequest>(req_str) {
                                if req.action == "get" {
                                    let json = if let Ok(map) = RAM_STATUS.read() {
                                        if let Some(status) = map.get(&req.job_id) {
                                            serde_json::to_string(status).unwrap_or_else(|_| "{}".to_string())
                                        } else {
                                            "{}".to_string()
                                        }
                                    } else {
                                        "{}".to_string()
                                    };
                                    let _ = socket.write_all(json.as_bytes()).await;
                                }
                            }
                        }
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_progress_aplica_multiplicador_e_deslocamento() {
        // Usado quando uma etapa ocupa só um pedaço da barra: 50% de uma etapa que vale
        // 40% da barra e começa nos 20% é 40% do total.
        let s = JobStatus { step: "x".into(), progress: 50.0, multiplier: 0.4, offset: 20.0 };
        assert_eq!(s.display_progress(), 40.0);
    }

    #[test]
    fn multiplicador_ausente_no_json_vale_um() {
        let s: JobStatus = serde_json::from_str(r#"{"step":"a","progress":10.0}"#).unwrap();
        assert_eq!(s.multiplier, 1.0);
        assert_eq!(s.display_progress(), 10.0);
    }

    #[test]
    fn segunda_etapa_continua_de_onde_a_primeira_parou() {
        let id = "job-etapas";
        JobStatus::etapa(id, 0.0, 0.5);
        JobStatus::write(id, "Compactando", 100.0);
        let fim_da_primeira = RAM_STATUS.read().unwrap()[id].display_progress();

        JobStatus::etapa(id, 50.0, 0.5);
        let inicio_da_segunda = RAM_STATUS.read().unwrap()[id].display_progress();
        JobStatus::write(id, "Enviando", 40.0);
        let meio_da_segunda = RAM_STATUS.read().unwrap()[id].display_progress();
        JobStatus::clear(id);

        assert_eq!(fim_da_primeira, 50.0);
        assert_eq!(inicio_da_segunda, 50.0, "a barra não pode voltar a zero ao trocar de etapa");
        assert_eq!(meio_da_segunda, 70.0);
    }

    #[test]
    fn write_preserva_multiplicador_e_deslocamento_ja_definidos() {
        let id = "job-preserva";
        RAM_STATUS.write().unwrap().insert(
            id.to_string(),
            JobStatus { step: "antes".into(), progress: 0.0, multiplier: 0.5, offset: 10.0 },
        );

        JobStatus::write(id, "depois", 80.0);

        let map = RAM_STATUS.read().unwrap();
        let s = map.get(id).unwrap();
        assert_eq!(s.step, "depois");
        assert_eq!(s.progress, 80.0);
        assert_eq!((s.multiplier, s.offset), (0.5, 10.0), "a faixa da etapa não pode ser perdida");
    }

    /// Caminho completo daemon → TUI: o daemon guarda o progresso na RAM, a TUI abre o
    /// socket e lê. Tudo num teste só porque `read` tem um cache global de 5 s para o
    /// daemon offline — testes paralelos envenenariam um ao outro.
    #[tokio::test(flavor = "multi_thread")]
    async fn ipc_leva_o_progresso_do_daemon_ate_a_tui() {
        // Porta efêmera já aberta antes de o servidor subir: nada de sondar.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let porta = listener.local_addr().unwrap().port();
        let servidor = tokio::spawn(serve_ipc(listener));

        JobStatus::write("job-ipc", "Enviando para a nuvem", 73.5);

        let lido = tokio::task::spawn_blocking(move || JobStatus::read("job-ipc", porta))
            .await
            .unwrap()
            .expect("a TUI deveria receber o status pelo socket");
        assert_eq!(lido.step, "Enviando para a nuvem");
        assert_eq!(lido.progress, 73.5);

        // Job que o daemon não conhece: o servidor responde "{}", que não é um JobStatus.
        let desconhecido = tokio::task::spawn_blocking(move || JobStatus::read("nao-existe", porta))
            .await
            .unwrap();
        assert!(desconhecido.is_none(), "job sem progresso não pode virar barra em branco");

        // clear() apaga de verdade.
        JobStatus::write("job-ipc", "x", 1.0);
        JobStatus::clear("job-ipc");
        let apagado = tokio::task::spawn_blocking(move || JobStatus::read("job-ipc", porta))
            .await
            .unwrap();
        assert!(apagado.is_none());

        // Daemon fora do ar: sem servidor, a TUI não trava nem inventa progresso.
        servidor.abort();
        let _ = servidor.await;
        let offline = tokio::task::spawn_blocking(move || JobStatus::read("job-ipc", porta))
            .await
            .unwrap();
        assert!(offline.is_none());
    }
}
