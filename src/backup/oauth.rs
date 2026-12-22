use std::net::TcpListener;
use std::io::{Read, Write};
use std::process::Command;

pub fn authorize_google_drive(client_id: &str, client_secret: &str) -> Result<String, String> {
    if client_id.is_empty() || client_secret.is_empty() {
        return Err("Client ID ou Secret estão vazios.".to_string());
    }

    let port = 31415;
    let redirect_uri = format!("http://localhost:{}", port);

    // H: `state` aleatório. Sem ele, qualquer outro programa ou página aberta na máquina
    // podia chegar primeiro em http://localhost:31415/?code=... e entregar o código dele,
    // ligando os backups do usuário ao Google Drive de outra pessoa.
    let state = {
        use rand::RngCore;
        let mut bytes = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        bytes.iter().map(|b| format!("{:02x}", b)).collect::<String>()
    };

    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope=https://www.googleapis.com/auth/drive&access_type=offline&prompt=consent&state={}",
        url_encode(client_id),
        url_encode(&redirect_uri),
        url_encode(&state)
    );

    // Open browser (Windows)
    Command::new("cmd")
        .args(["/C", "start", &auth_url.replace("&", "^&")])
        .spawn()
        .map_err(|e| format!("Erro ao abrir navegador: {}", e))?;

    // Start TCP listener
    let listener = TcpListener::bind(format!("127.0.0.1:{}", port))
        .map_err(|e| format!("Erro ao iniciar servidor local na porta {}: {}", port, e))?;

    listener.set_nonblocking(true).map_err(|e| format!("Erro config socket: {}", e))?;

    // Wait for connection (3 min timeout)
    let mut code = String::new();
    let mut state_received = String::new();
    let start = std::time::Instant::now();
    loop {
        if start.elapsed().as_secs() > 180 {
            return Err("Timeout de 3 minutos excedido. Tente novamente.".to_string());
        }

        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buffer = [0; 2048];
                // Set read timeout
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                if let Ok(bytes_read) = stream.read(&mut buffer) {
                    let request = String::from_utf8_lossy(&buffer[..bytes_read]);
                    (code, state_received) = parametros_do_redirect(&request);
                    
                    // Send response
                    let response = "HTTP/1.1 200 OK\r\n\r\n<html><body><h1>Autorizado com sucesso!</h1><p>Pode fechar esta janela e voltar ao Bahman.</p><script>window.close();</script></body></html>";
                    let _ = stream.write_all(response.as_bytes());
                }
                break;
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => {
                return Err(format!("Erro aguardando conexão: {}", e));
            }
        }
    }

    let code = validar_redirect(&code, &state_received, &state)?;

    let body = format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code",
        code, url_encode(client_id), url_encode(client_secret), url_encode(&redirect_uri)
    );
    trocar_codigo_por_token(GOOGLE_TOKEN_URL, &body)
}

pub(crate) const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Troca o código de autorização pelo refresh token. O endereço vem por parâmetro para o
/// teste poder apontá-lo a um servidor local — fixo em `oauth2.googleapis.com`, este
/// trecho (o que decide se a conta ficou ligada ou não) não tinha como ser testado.
fn trocar_codigo_por_token(token_url: &str, body: &str) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| format!("Erro ao criar client HTTP: {}", e))?;

    let res = client.post(token_url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body.to_string())
        .send()
        .map_err(|e| format!("Erro na requisição à API do Google: {}", e))?;

    if res.status().is_success() {
        let json: serde_json::Value = res.json().map_err(|e| format!("Erro ao parsear JSON: {}", e))?;
        if let Some(refresh_token) = json.get("refresh_token").and_then(|v| v.as_str()) {
            Ok(refresh_token.to_string())
        } else {
            Err("Resposta não continha um refresh_token. Tente revogar o acesso na sua conta Google e tente novamente.".to_string())
        }
    } else {
        let err_text = res.text().unwrap_or_default();
        Err(format!("Erro da API do Google: {}", err_text))
    }
}

/// Lê `code` e `state` da linha `GET /?code=...&state=...` que o navegador entrega no
/// redirect. Devolve vazio para o que não encontrar.
fn parametros_do_redirect(request: &str) -> (String, String) {
    let (mut code, mut state) = (String::new(), String::new());
    let Some(linha) = request.lines().next() else { return (code, state) };
    if !linha.starts_with("GET ") {
        return (code, state);
    }
    let Some(caminho) = linha.split_whitespace().nth(1) else { return (code, state) };
    let Some(query) = caminho.split('?').nth(1) else { return (code, state) };
    for param in query.split('&') {
        if let Some(v) = param.strip_prefix("code=") {
            code = v.to_string();
        } else if let Some(v) = param.strip_prefix("state=") {
            state = v.to_string();
        }
    }
    (code, state)
}

/// Aceita o código só se o `state` for exatamente o que mandamos.
///
/// H: sem essa conferência, qualquer outro programa ou página aberta na máquina podia
/// chegar primeiro em http://localhost:31415/?code=... e entregar o código dele, ligando
/// os backups do usuário ao Google Drive de outra pessoa.
fn validar_redirect(code: &str, state_recebido: &str, state_enviado: &str) -> Result<String, String> {
    if code.is_empty() {
        return Err("Não foi possível obter o Authorization Code.".to_string());
    }
    if state_recebido != state_enviado {
        return Err("Resposta de autorização não confere com o pedido (state inválido). Tente novamente.".to_string());
    }
    Ok(code.to_string())
}

pub(crate) fn url_encode(input: &str) -> String {
    input.bytes().map(|b| {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{:02X}", b)
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pedido(query: &str) -> String {
        format!("GET /{} HTTP/1.1\r\nHost: localhost:31415\r\nAccept: */*\r\n\r\n", query)
    }

    #[test]
    fn le_code_e_state_do_redirect() {
        let (code, state) = parametros_do_redirect(&pedido("?code=4/abc123&state=deadbeef"));
        assert_eq!(code, "4/abc123");
        assert_eq!(state, "deadbeef");
    }

    #[test]
    fn a_ordem_e_os_parametros_extras_do_google_nao_atrapalham() {
        let (code, state) = parametros_do_redirect(&pedido(
            "?state=abc&scope=https://www.googleapis.com/auth/drive&code=4/xyz&authuser=0&prompt=consent",
        ));
        assert_eq!(code, "4/xyz");
        assert_eq!(state, "abc");
    }

    #[test]
    fn o_erro_que_o_google_manda_quando_o_usuario_recusa_nao_vira_code() {
        let (code, state) = parametros_do_redirect(&pedido("?error=access_denied&state=abc"));
        assert!(code.is_empty());
        assert_eq!(state, "abc");
    }

    #[test]
    fn pedido_sem_query_ou_que_nao_e_get_nao_quebra() {
        for cru in [
            pedido(""),
            "POST /?code=4/abc&state=x HTTP/1.1\r\n\r\n".to_string(),
            String::new(),
            "lixo".to_string(),
        ] {
            let (code, state) = parametros_do_redirect(&cru);
            assert!(code.is_empty() && state.is_empty(), "não deveria extrair nada de {:?}", cru);
        }
    }

    #[test]
    fn redirect_valido_devolve_o_code() {
        assert_eq!(validar_redirect("4/abc", "estado-1", "estado-1").unwrap(), "4/abc");
    }

    /// O buraco que o `state` fechou: outro programa na máquina chega primeiro em
    /// localhost:31415 com um código dele, e a conta de Drive de outra pessoa seria
    /// ligada aos backups deste usuário.
    #[test]
    fn code_de_terceiro_com_state_errado_e_recusado() {
        let erro = validar_redirect("4/codigo-do-atacante", "estado-do-atacante", "estado-1").unwrap_err();
        assert!(erro.contains("state"), "o motivo tem de aparecer: {}", erro);
    }

    #[test]
    fn state_vazio_nao_passa_por_descuido() {
        assert!(validar_redirect("4/abc", "", "estado-1").is_err());
    }

    #[test]
    fn sem_code_nao_ha_o_que_trocar() {
        assert!(validar_redirect("", "estado-1", "estado-1").is_err());
    }

    #[test]
    fn url_encode_escapa_o_que_precisa_e_preserva_o_resto() {
        assert_eq!(url_encode("abc-_.~123"), "abc-_.~123");
        assert_eq!(url_encode("http://localhost:31415"), "http%3A%2F%2Flocalhost%3A31415");
        assert_eq!(url_encode("a b&c=d"), "a%20b%26c%3Dd");
    }

    #[test]
    fn credenciais_vazias_nao_abrem_navegador() {
        assert!(authorize_google_drive("", "secret").is_err());
        assert!(authorize_google_drive("id", "").is_err());
    }

    // === Troca do código pelo refresh token ===
    // `trocar_codigo_por_token` recebe o endereço, então aqui ele aponta para um servidor
    // local em vez de `oauth2.googleapis.com`.

    use crate::testing_http::{caminho, corpo_texto, porta_fechada, servidor_de_um_pedido};

    fn espera(rx: &std::sync::mpsc::Receiver<String>) -> String {
        rx.recv_timeout(std::time::Duration::from_secs(10)).expect("nada chegou no servidor")
    }

    #[test]
    fn troca_bem_sucedida_devolve_o_refresh_token() {
        let (porta, rx) = servidor_de_um_pedido(
            "200 OK",
            r#"{"access_token":"ya29.a0","expires_in":3599,"refresh_token":"1//04-refresh","token_type":"Bearer"}"#,
        );
        let url = format!("http://127.0.0.1:{}/token", porta);

        let token = trocar_codigo_por_token(&url, "code=4%2Fabc&grant_type=authorization_code").unwrap();

        assert_eq!(token, "1//04-refresh");
        let pedido = espera(&rx);
        assert_eq!(caminho(&pedido), "/token");
        assert_eq!(corpo_texto(&pedido), "code=4%2Fabc&grant_type=authorization_code");
        assert!(
            pedido.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"),
            "o Google recusa o corpo sem este cabeçalho"
        );
    }

    /// Acontece de verdade: reautorizar uma conta já autorizada devolve 200 só com o
    /// access_token. Guardar isso como "deu certo" deixaria o perfil sem refresh token e
    /// o backup quebraria uma hora depois, longe da tela que causou o problema.
    #[test]
    fn resposta_sem_refresh_token_e_erro_e_explica_o_que_fazer() {
        let (porta, _rx) = servidor_de_um_pedido("200 OK", r#"{"access_token":"ya29.a0","expires_in":3599}"#);
        let url = format!("http://127.0.0.1:{}/token", porta);

        let erro = trocar_codigo_por_token(&url, "code=x").unwrap_err();

        assert!(erro.contains("refresh_token"), "{}", erro);
        assert!(erro.to_lowercase().contains("revogar"), "a mensagem tem de dizer o que fazer: {}", erro);
    }

    #[test]
    fn erro_da_api_do_google_chega_ao_usuario() {
        let (porta, _rx) = servidor_de_um_pedido(
            "400 Bad Request",
            r#"{"error":"invalid_grant","error_description":"Bad Request"}"#,
        );
        let url = format!("http://127.0.0.1:{}/token", porta);

        let erro = trocar_codigo_por_token(&url, "code=expirado").unwrap_err();

        assert!(erro.contains("invalid_grant"), "o motivo real tem de aparecer: {}", erro);
    }

    #[test]
    fn resposta_que_nao_e_json_nao_derruba_o_fluxo() {
        let (porta, _rx) = servidor_de_um_pedido("200 OK", "<html>portal de wifi</html>");
        let url = format!("http://127.0.0.1:{}/token", porta);

        assert!(trocar_codigo_por_token(&url, "code=x").is_err());
    }

    #[test]
    fn servidor_fora_do_ar_vira_erro_e_nao_trava() {
        let url = format!("http://127.0.0.1:{}/token", porta_fechada());
        assert!(trocar_codigo_por_token(&url, "code=x").is_err());
    }
}
