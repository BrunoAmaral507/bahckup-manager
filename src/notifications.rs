use crate::models::{NotificationSettings, NotificationProvider};

/// Envia notificação de sucesso (backup concluído sem falhas parciais).
///
/// H: antes só existia comentada — o toggle "Notificar em Sucesso" nas Configurações
/// era exibido e funcional, mas nunca disparava para um backup normal, só para a
/// verificação periódica de integridade (via `notify_verify`).
/// Devolve `Err` se a notificação não pôde ser entregue, para o chamador registrar
/// isso no histórico — antes qualquer falha de entrega sumia junto com o `()` devolvido.
pub async fn notify_success(
    settings: &NotificationSettings,
    job_name: &str,
    size_bytes: u64,
    duration_ms: u64,
) -> Result<(), String> {
    if !settings.on_success {
        return Ok(());
    }

    let size_str = crate::backup::utils::format_size(size_bytes);
    let duration_str = format_duration(duration_ms);

    match settings.provider {
        NotificationProvider::None => Ok(()),
        NotificationProvider::Webhook => {
            send_webhook(&settings.webhook_url, &serde_json::json!({
                "event": "backup_success",
                "job": job_name,
                "size": size_str,
                "size_bytes": size_bytes,
                "duration": duration_str,
                "duration_ms": duration_ms,
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "content": format!("✅ Backup concluído: {} ({}, {})", job_name, size_str, duration_str),
            })).await
        },
        NotificationProvider::Telegram => {
            let msg = format!(
                "✅ *Backup Concluído*\n📁 Job: {}\n💾 Tamanho: {}\n⏱ Duração: {}\n🕐 {}",
                escape_markdown(job_name),
                size_str,
                duration_str,
                chrono::Utc::now().format("%d/%m/%Y %H:%M:%S UTC"),
            );
            send_telegram(&settings.telegram_bot_token, &settings.telegram_chat_id, &msg).await
        },
    }
}

/// Envia notificação de erro
pub async fn notify_error(
    settings: &NotificationSettings,
    job_name: &str,
    error: &str,
) -> Result<(), String> {
    if !settings.on_error {
        return Ok(());
    }

    match settings.provider {
        NotificationProvider::None => Ok(()),
        NotificationProvider::Webhook => {
            send_webhook(&settings.webhook_url, &serde_json::json!({
                "event": "backup_error",
                "job": job_name,
                "error": error,
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "content": format!("❌ Backup falhou: {} — {}", job_name, error),
            })).await
        },
        NotificationProvider::Telegram => {
            let msg = format!(
                "❌ *Backup Falhou*\n📁 Job: {}\n⚠️ Erro: {}\n🕐 {}",
                escape_markdown(job_name),
                escape_markdown(error),
                chrono::Utc::now().format("%d/%m/%Y %H:%M:%S UTC"),
            );
            send_telegram(&settings.telegram_bot_token, &settings.telegram_chat_id, &msg).await
        },
    }
}

/// Envia notificação de resultado de verificação de integridade
pub async fn notify_verify(
    settings: &NotificationSettings,
    report: &crate::backup::verify::VerifyReport,
) -> Result<(), String> {
    let is_error = !report.is_healthy();
    
    // Verifica se devemos enviar
    if is_error && !settings.on_error {
        return Ok(());
    }
    if !is_error && !settings.on_success {
        return Ok(());
    }

    let status = if report.is_healthy() { "ÍNTEGRO ✅" } else { "PROBLEMAS ENCONTRADOS ⚠️" };

    match settings.provider {
        NotificationProvider::None => Ok(()),
        NotificationProvider::Webhook => {
            send_webhook(&settings.webhook_url, &serde_json::json!({
                "event": "verify_complete",
                "job": report.job_name,
                "status": if report.is_healthy() { "healthy" } else { "corrupted" },
                "total_blocks": report.total_blocks,
                "ok_blocks": report.ok_blocks,
                "corrupt_blocks": report.corrupt_blocks.len(),
                "missing_blocks": report.missing_blocks.len(),
                "duration_ms": report.duration_ms,
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "content": format!("🔍 Verificação: {} — {}", report.job_name, status),
            })).await
        },
        NotificationProvider::Telegram => {
            let emoji = if report.is_healthy() { "✅" } else { "⚠️" };
            let msg = format!(
                "🔍 *Verificação de Integridade*\n📁 Job: {}\n{} Status: {}\n🧱 Blocos: {}/{} OK\n⏱ Duração: {}ms",
                escape_markdown(&report.job_name),
                emoji,
                status,
                report.ok_blocks,
                report.total_blocks,
                report.duration_ms,
            );
            send_telegram(&settings.telegram_bot_token, &settings.telegram_chat_id, &msg).await
        },
    }
}

// === Provedores ===

use std::sync::OnceLock;

static HTTP_CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();

/// H: era `.build().unwrap()`. `build()` falha se a camada TLS não inicializar, e o
/// pânico acontecia dentro de `OnceLock::get_or_init`, numa worker do tokio, no fim de um
/// backup — derrubando a task por causa de uma notificação. Agora a falha só cancela o
/// envio.
fn get_http_client() -> Option<reqwest::Client> {
    HTTP_CLIENT.get_or_init(|| {
        match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
        {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("[WARN] Não foi possível criar o cliente HTTP de notificações: {}", e);
                None
            }
        }
    }).clone()
}

async fn send_webhook(url: &str, payload: &serde_json::Value) -> Result<(), String> {
    if url.is_empty() {
        return Err("URL do webhook não configurada".to_string());
    }
    let Some(client) = get_http_client() else {
        return Err("cliente HTTP indisponível".to_string());
    };
    // H: `e.without_url()` antes de imprimir. O Display de reqwest acrescenta
    // " for url (...)", e a URL do webhook (Discord/Slack) *é* a credencial.
    // H: `error_for_status()` — sem isso um 401/404 (webhook revogado, URL errada)
    // contava como sucesso e falhava em silêncio absoluto.
    match client.post(url).json(payload).send().await.and_then(|r| r.error_for_status()) {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.without_url().to_string();
            eprintln!("[WARN] Falha ao enviar webhook: {}", msg);
            Err(msg)
        }
    }
}

const TELEGRAM_API: &str = "https://api.telegram.org";

async fn send_telegram(bot_token: &str, chat_id: &str, message: &str) -> Result<(), String> {
    send_telegram_para(TELEGRAM_API, bot_token, chat_id, message).await
}

/// A entrega em si, com a base da API como parâmetro para o teste poder apontá-la a um
/// servidor local — `api.telegram.org` fixo deixava este caminho inteiro sem teste.
async fn send_telegram_para(base: &str, bot_token: &str, chat_id: &str, message: &str) -> Result<(), String> {
    if bot_token.is_empty() || chat_id.is_empty() {
        return Err("token ou chat_id do Telegram não configurados".to_string());
    }
    let url = format!("{}/bot{}/sendMessage", base, bot_token);
    let Some(client) = get_http_client() else {
        return Err("cliente HTTP indisponível".to_string());
    };
    // H: mesmo tratamento do webhook — a URL carrega o token do bot, e um chat_id
    // errado devolve 400 em vez de erro de rede.
    match client.post(&url)
        .json(&serde_json::json!({
            "chat_id": chat_id,
            "text": message,
            "parse_mode": "Markdown",
        }))
        .send()
        .await
        .and_then(|r| r.error_for_status()) {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.without_url().to_string();
            eprintln!("[WARN] Falha ao enviar Telegram: {}", msg);
            Err(msg)
        }
    }
}

// === Helpers ===

fn escape_markdown(text: &str) -> String {
    text.replace('_', "\\_")
        .replace('*', "\\*")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace('`', "\\`")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_markdown_escapes_all_special_chars() {
        let input = "erro em [job]_com *asterisco* e `crase`";
        let escaped = escape_markdown(input);
        assert_eq!(escaped, "erro em \\[job\\]\\_com \\*asterisco\\* e \\`crase\\`");
    }

    #[test]
    fn escape_markdown_plain_text_is_unchanged() {
        assert_eq!(escape_markdown("texto normal sem simbolos"), "texto normal sem simbolos");
    }

    // send_webhook/send_telegram fazem uma chamada de rede real quando a URL/token
    // não está vazio, então aqui só cobrimos o "curto-circuito" que evita I/O
    // quando as credenciais não foram configuradas (sem isso poderiam travar
    // a suíte de testes tentando alcançar a internet).
    #[tokio::test]
    async fn send_webhook_with_empty_url_does_not_attempt_network_call() {
        assert!(send_webhook("", &serde_json::json!({"x": 1})).await.is_err(), "sem URL configurada nao ha o que entregar");
    }

    #[tokio::test]
    async fn send_telegram_with_empty_credentials_does_not_attempt_network_call() {
        assert!(send_telegram("", "", "mensagem").await.is_err(), "sem token/chat_id nao ha o que entregar");
    }

    #[tokio::test]
    async fn notify_error_respects_on_error_flag() {
        let settings = NotificationSettings {
            provider: NotificationProvider::Webhook,
            on_success: false,
            on_error: false,
            webhook_url: "http://127.0.0.1:1/inexistente".to_string(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
        };
        // on_error=false deve retornar cedo, sem tentar rede — e isso nao e falha.
        assert!(notify_error(&settings, "JobX", "falha simulada").await.is_ok());
    }

    #[tokio::test]
    async fn notify_success_respects_on_success_flag() {
        let settings = NotificationSettings {
            provider: NotificationProvider::Webhook,
            on_success: false,
            on_error: false,
            webhook_url: "http://127.0.0.1:1/inexistente".to_string(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
        };
        // on_success=false deve retornar cedo, sem tentar rede.
        assert!(notify_success(&settings, "JobX", 1024, 500).await.is_ok());
    }

    #[tokio::test]
    async fn notify_success_with_none_provider_does_not_attempt_network_call() {
        let settings = NotificationSettings {
            provider: NotificationProvider::None,
            on_success: true,
            on_error: false,
            webhook_url: "http://127.0.0.1:1/inexistente".to_string(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
        };
        assert!(notify_success(&settings, "JobX", 1024, 500).await.is_ok());
    }

    #[test]
    fn format_duration_picks_the_right_unit() {
        assert_eq!(format_duration(500), "500ms");
        assert_eq!(format_duration(1_500), "1.5s");
        assert_eq!(format_duration(90_000), "1.5min");
    }
}



fn format_duration(ms: u64) -> String {
    if ms >= 60_000 {
        format!("{:.1}min", ms as f64 / 60_000.0)
    } else if ms >= 1_000 {
        format!("{:.1}s", ms as f64 / 1_000.0)
    } else {
        format!("{}ms", ms)
    }
}


#[cfg(test)]
mod testes_de_entrega {
    use super::*;
    use crate::testing_http::{caminho, corpo_json, porta_fechada, servidor_de_um_pedido};

    fn settings(url: String) -> NotificationSettings {
        NotificationSettings {
            provider: NotificationProvider::Webhook,
            on_success: true,
            on_error: true,
            webhook_url: url,
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
        }
    }

    fn espera(rx: &std::sync::mpsc::Receiver<String>) -> String {
        rx.recv_timeout(std::time::Duration::from_secs(10)).expect("nada chegou no servidor")
    }

    #[tokio::test]
    async fn webhook_de_sucesso_chega_com_o_conteudo_certo() {
        let (porta, rx) = servidor_de_um_pedido("200 OK", "");
        let s = settings(format!("http://127.0.0.1:{}/hook", porta));

        notify_success(&s, "Documentos", 1_572_864, 90_000)
            .await
            .expect("entrega deveria ter dado certo");

        let pedido = espera(&rx);
        assert_eq!(caminho(&pedido), "/hook");
        let json = corpo_json(&pedido);
        assert_eq!(json["event"], "backup_success");
        assert_eq!(json["job"], "Documentos");
        assert_eq!(json["size_bytes"], 1_572_864);
        assert_eq!(json["duration_ms"], 90_000);
        assert!(json["content"].as_str().unwrap().contains("Documentos"));
    }

    #[tokio::test]
    async fn webhook_de_erro_leva_a_mensagem_de_erro() {
        let (porta, rx) = servidor_de_um_pedido("200 OK", "");
        let s = settings(format!("http://127.0.0.1:{}/hook", porta));

        notify_error(&s, "Fotos", "disco cheio").await.expect("entrega deveria ter dado certo");

        let json = corpo_json(&espera(&rx));
        assert_eq!(json["event"], "backup_error");
        assert_eq!(json["job"], "Fotos");
        assert_eq!(json["error"], "disco cheio");
    }

    /// Webhook revogado ou URL errada: antes, um 404 contava como entrega bem-sucedida e
    /// o usuário nunca descobria que as notificações tinham parado.
    #[tokio::test]
    async fn resposta_de_erro_do_servidor_nao_conta_como_entregue() {
        let (porta, rx) = servidor_de_um_pedido("404 Not Found", "");
        let s = settings(format!("http://127.0.0.1:{}/hook", porta));

        let r = notify_success(&s, "Job", 1, 1).await;

        assert!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(),
            "o pedido tem de ter chegado — senão o erro é de conexão, não o 404"
        );
        assert!(r.is_err(), "404 tem de virar erro");
    }

    /// A URL do webhook do Discord/Slack *é* a credencial: não pode vazar na mensagem de
    /// erro, que vai para o log e para o histórico.
    #[tokio::test]
    async fn a_mensagem_de_erro_nao_expoe_a_url_do_webhook() {
        let url = format!("http://127.0.0.1:{}/segredo-do-webhook", porta_fechada());
        let s = settings(url.clone());

        let erro = notify_error(&s, "Job", "x").await.unwrap_err();

        assert!(!erro.contains("segredo-do-webhook"), "a URL vazou na mensagem: {}", erro);
        assert!(!erro.contains(&url), "a URL vazou na mensagem: {}", erro);
    }

    // === Telegram ===
    // A API fica em `api.telegram.org`, fixo. `send_telegram_para` existe para que o
    // teste possa apontar a mesma entrega para um servidor local.

    #[tokio::test]
    async fn telegram_posta_no_endereco_do_bot_com_a_mensagem() {
        let (porta, rx) = servidor_de_um_pedido("200 OK", r#"{"ok":true}"#);
        let base = format!("http://127.0.0.1:{}", porta);

        send_telegram_para(&base, "123:ABC", "-100777", "✅ Backup Concluído")
            .await
            .expect("entrega deveria ter dado certo");

        let pedido = espera(&rx);
        assert_eq!(caminho(&pedido), "/bot123:ABC/sendMessage");
        let json = corpo_json(&pedido);
        assert_eq!(json["chat_id"], "-100777");
        assert_eq!(json["text"], "✅ Backup Concluído");
        assert_eq!(json["parse_mode"], "Markdown", "sem isto o *negrito* chega como asterisco");
    }

    /// chat_id errado devolve 400 com corpo JSON, não erro de rede: sem
    /// `error_for_status` isso contava como notificação entregue.
    #[tokio::test]
    async fn telegram_com_chat_id_invalido_nao_conta_como_entregue() {
        let (porta, rx) = servidor_de_um_pedido("400 Bad Request", r#"{"ok":false,"description":"chat not found"}"#);
        let base = format!("http://127.0.0.1:{}", porta);

        let r = send_telegram_para(&base, "123:ABC", "nao-existe", "oi").await;

        assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(), "o pedido tem de ter chegado");
        assert!(r.is_err(), "400 tem de virar erro");
    }

    /// A URL do Telegram carrega o token do bot — quem tem o token controla o bot.
    #[tokio::test]
    async fn a_mensagem_de_erro_nao_expoe_o_token_do_bot() {
        let base = format!("http://127.0.0.1:{}", porta_fechada());

        let erro = send_telegram_para(&base, "123:TOKEN-SECRETO-DO-BOT", "-1", "oi").await.unwrap_err();

        assert!(!erro.contains("TOKEN-SECRETO-DO-BOT"), "o token vazou na mensagem: {}", erro);
    }

    /// O caminho que o daemon realmente usa: provider=Telegram em `notify_error`.
    /// Sem token/chat_id configurados a entrega falha antes de qualquer I/O.
    #[tokio::test]
    async fn notify_error_com_telegram_sem_credenciais_devolve_erro() {
        let s = NotificationSettings {
            provider: NotificationProvider::Telegram,
            on_success: true,
            on_error: true,
            webhook_url: String::new(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
        };
        assert!(notify_error(&s, "Job", "falhou").await.is_err());
    }
}
