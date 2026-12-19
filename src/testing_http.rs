//! Servidor HTTP mínimo para os testes de entrega (webhook, Telegram, token do Google).
//!
//! Sem dependência nova: o que esses envios precisam de um servidor é aceitar a conexão,
//! ler o pedido inteiro e responder uma linha de status com um corpo.

use std::io::{Read, Write};
use std::sync::mpsc::Receiver;

pub const FIM_DO_CABECALHO: &str = "\r\n\r\n";

/// Sobe um servidor de um pedido só. Devolve a porta e o canal pelo qual o pedido
/// recebido (cabeçalho + corpo) chega ao teste.
pub fn servidor_de_um_pedido(status: &'static str, corpo: &'static str) -> (u16, Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let porta = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else { return };
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let mut recebido = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            recebido.extend_from_slice(&buf[..n]);
            let texto = String::from_utf8_lossy(&recebido);
            // Para de ler quando o corpo inteiro chegou; o cliente mantém a conexão
            // aberta, então esperar o fim do fluxo travaria até o timeout.
            if let Some(corte) = texto.find(FIM_DO_CABECALHO) {
                let tamanho: usize = texto
                    .lines()
                    .find_map(|l| {
                        let baixa = l.to_ascii_lowercase();
                        baixa.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))
                    })
                    .unwrap_or(0);
                if texto.len() - corte - FIM_DO_CABECALHO.len() >= tamanho {
                    break;
                }
            }
        }
        let resposta = format!(
            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            status,
            corpo.len(),
            corpo
        );
        let _ = stream.write_all(resposta.as_bytes());
        let _ = stream.flush();
        let _ = tx.send(String::from_utf8_lossy(&recebido).to_string());
    });
    (porta, rx)
}

/// Uma porta sem ninguém escutando: conectar nela falha na hora.
pub fn porta_fechada() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

/// O corpo do pedido, já interpretado como JSON.
pub fn corpo_json(pedido: &str) -> serde_json::Value {
    let body = pedido.split(FIM_DO_CABECALHO).nth(1).unwrap_or("");
    serde_json::from_str(body).unwrap_or_else(|e| panic!("corpo não era JSON ({}): {:?}", e, body))
}

/// O corpo do pedido como texto cru (formulário `application/x-www-form-urlencoded`).
pub fn corpo_texto(pedido: &str) -> String {
    pedido.split(FIM_DO_CABECALHO).nth(1).unwrap_or("").to_string()
}

/// A linha de pedido (`POST /caminho HTTP/1.1`).
pub fn caminho(pedido: &str) -> String {
    pedido
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or_default()
        .to_string()
}
