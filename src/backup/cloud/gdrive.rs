//! Envio de arquivos grandes ao Google Drive em pedaços ("resumable upload").
//!
//! O OpenDAL só sabe enviar ao Drive numa requisição única, então o arquivo inteiro ia
//! para a memória: um zip de 10 GB ocupava 10 GB de RAM. Aqui o arquivo é lido e enviado
//! de 8 MB em 8 MB, retomando do ponto confirmado pelo Google quando algo falha.
//! Arquivos pequenos (e os blocos do deduplicado) continuam indo pelo `op.write`.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::Path;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::backup::oauth::url_encode;
use crate::models::{CloudSettings, JobStatus};

/// Acima disso o arquivo vai em pedaços; abaixo, `op.write` (já cabe na memória sem pesar).
pub const RESUMABLE_THRESHOLD: u64 = 8 * 1024 * 1024;
/// Tamanho de cada pedaço — precisa ser múltiplo de 256 KiB (exigência da API).
const CHUNK_SIZE: usize = 8 * 1024 * 1024;
const MAX_RETRIES: u32 = 6;
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

pub struct ResumableUploader<'a> {
    cloud: &'a CloudSettings,
    op: &'a opendal::Operator,
    client: reqwest::Client,
    /// Access token and when it was obtained.
    token: Option<(String, Instant)>,
    /// Caminho da pasta ("a/b") → id no Drive; evita refazer a busca a cada arquivo.
    folder_ids: HashMap<String, String>,
}

impl<'a> ResumableUploader<'a> {
    pub fn new(cloud: &'a CloudSettings, op: &'a opendal::Operator) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| format!("Erro ao criar client HTTP: {}", e))?;
        Ok(Self { cloud, op, client, token: None, folder_ids: HashMap::new() })
    }

    /// Envia `local_path` para `remote_path` ("pasta/sub/arquivo"), lendo no máximo um
    /// pedaço por vez. `job_id` recebe o progresso.
    pub async fn upload(&mut self, local_path: &Path, remote_path: &str, job_id: Option<&str>) -> Result<(), String> {
        let remote_path = remote_path.trim_start_matches('/');
        let (parent, name) = match remote_path.rsplit_once('/') {
            Some((p, n)) => (p, n),
            None => ("", remote_path),
        };
        let parent_id = self.folder_id(parent).await?;

        let mut file = tokio::fs::File::open(local_path).await.map_err(|e| e.to_string())?;
        let total = file.metadata().await.map_err(|e| e.to_string())?.len();

        let mut session = self.start_session(name, &parent_id, total).await?;
        let mut buffer = vec![0u8; CHUNK_SIZE];
        let mut offset: u64 = 0;
        let mut failures = 0u32;

        while offset < total {
            let len = ((total - offset) as usize).min(CHUNK_SIZE);
            file.seek(SeekFrom::Start(offset)).await.map_err(|e| e.to_string())?;
            file.read_exact(&mut buffer[..len]).await.map_err(|e| format!("Erro ao ler '{}': {}", local_path.display(), e))?;

            let token = match self.access_token().await {
                Ok(token) => token,
                Err(e) => {
                    failures += 1;
                    if failures > MAX_RETRIES {
                        return Err(e);
                    }
                    backoff(failures).await;
                    continue;
                }
            };
            let end = offset + len as u64 - 1;
            let result = self.client
                .put(&session)
                .bearer_auth(&token)
                .header("Content-Length", len.to_string())
                .header("Content-Range", format!("bytes {}-{}/{}", offset, end, total))
                .body(buffer[..len].to_vec())
                .send()
                .await;

            match result {
                Ok(res) if res.status().is_success() => {
                    offset = total; // 200/201: o Google recebeu o arquivo inteiro
                }
                Ok(res) if res.status().as_u16() == 308 => {
                    offset = confirmed_offset(&res).unwrap_or(end + 1);
                    failures = 0;
                }
                Ok(res) => {
                    let status = res.status().as_u16();
                    let body = res.text().await.unwrap_or_default();
                    failures += 1;
                    if failures > MAX_RETRIES || !(status == 401 || status == 404 || status == 408 || status == 429 || status >= 500) {
                        return Err(format!("Google Drive recusou o envio ({}): {}", status, body));
                    }
                    backoff(failures).await;
                    if status == 401 {
                        self.token = None;
                    }
                    if status == 404 {
                        // Sessão expirada (dura ~1 semana, mas pode cair): recomeça do zero.
                        session = self.start_session(name, &parent_id, total).await?;
                        offset = 0;
                    } else {
                        offset = self.query_offset(&session, total).await.unwrap_or(offset);
                    }
                }
                Err(e) => {
                    failures += 1;
                    if failures > MAX_RETRIES {
                        return Err(format!("Falha de rede no envio ao Google Drive: {}", e));
                    }
                    backoff(failures).await;
                    offset = self.query_offset(&session, total).await.unwrap_or(offset);
                }
            }

            if let Some(id) = job_id {
                let pct = if total > 0 { offset as f32 / total as f32 * 100.0 } else { 100.0 };
                JobStatus::write(id, "Enviando Nuvem...", pct);
            }
        }
        Ok(())
    }

    async fn access_token(&mut self) -> Result<String, String> {
        if let Some((token, obtained)) = &self.token {
            if token_is_fresh(*obtained, Instant::now()) {
                return Ok(token.clone());
            }
        }
        let body = format!(
            "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
            url_encode(&self.cloud.access_key),
            url_encode(&self.cloud.secret_key),
            url_encode(&self.cloud.refresh_token),
        );
        let res = self.client
            .post("https://oauth2.googleapis.com/token")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|e| format!("Erro ao renovar o acesso ao Google Drive: {}", e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(format!("Google recusou a renovação do acesso: {}", text));
        }
        let json: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
        let token = json
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or("Resposta do Google sem access_token")?
            .to_string();
        self.token = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    /// Id da pasta `path` no Drive, criando-a (com a árvore toda) pelo OpenDAL se faltar.
    async fn folder_id(&mut self, path: &str) -> Result<String, String> {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return Ok("root".to_string());
        }
        if let Some(id) = self.folder_ids.get(path) {
            return Ok(id.clone());
        }
        self.op
            .create_dir(&format!("{}/", path))
            .await
            .map_err(|e| format!("Erro ao criar pasta '{}' no Google Drive: {}", path, e))?;

        let mut parent = "root".to_string();
        let mut walked = String::new();
        for part in path.split('/') {
            if !walked.is_empty() {
                walked.push('/');
            }
            walked.push_str(part);
            if let Some(id) = self.folder_ids.get(&walked) {
                parent = id.clone();
                continue;
            }
            let id = self.find_child_folder(&parent, part).await?;
            self.folder_ids.insert(walked.clone(), id.clone());
            parent = id;
        }
        Ok(parent)
    }

    async fn find_child_folder(&mut self, parent: &str, name: &str) -> Result<String, String> {
        let token = self.access_token().await?;
        let escaped = name.replace('\\', "\\\\").replace('\'', "\\'");
        let q = format!(
            "name = '{}' and '{}' in parents and mimeType = '{}' and trashed = false",
            escaped, parent, FOLDER_MIME
        );
        let url = format!(
            "https://www.googleapis.com/drive/v3/files?q={}&fields=files(id)&pageSize=1",
            url_encode(&q)
        );
        let res = self.client.get(&url).bearer_auth(&token).send().await
            .map_err(|e| format!("Erro ao localizar pasta '{}' no Google Drive: {}", name, e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(format!("Erro ao localizar pasta '{}' no Google Drive: {}", name, text));
        }
        let json: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
        json["files"][0]["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("Pasta '{}' não encontrada no Google Drive", name))
    }

    async fn start_session(&mut self, name: &str, parent_id: &str, total: u64) -> Result<String, String> {
        let token = self.access_token().await?;
        let meta = serde_json::json!({ "name": name, "parents": [parent_id] });
        let res = self.client
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&fields=id")
            .bearer_auth(&token)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Length", total.to_string())
            .body(meta.to_string())
            .send()
            .await
            .map_err(|e| format!("Erro ao iniciar envio ao Google Drive: {}", e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(format!("Google Drive recusou o início do envio: {}", text));
        }
        res.headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .ok_or_else(|| "Google Drive não devolveu a sessão de envio".to_string())
    }

    /// Pergunta ao Google até onde ele já recebeu — usado para retomar depois de uma falha.
    async fn query_offset(&mut self, session: &str, total: u64) -> Option<u64> {
        let token = self.access_token().await.ok()?;
        let res = self.client
            .put(session)
            .bearer_auth(&token)
            .header("Content-Length", "0")
            .header("Content-Range", format!("bytes */{}", total))
            .send()
            .await
            .ok()?;
        if res.status().is_success() {
            return Some(total);
        }
        if res.status().as_u16() == 308 {
            return Some(confirmed_offset(&res).unwrap_or(0));
        }
        None
    }
}

/// Próximo byte a enviar, pelo header `Range: bytes=0-N` de uma resposta 308.
fn confirmed_offset(res: &reqwest::Response) -> Option<u64> {
    let range = res.headers().get("range")?.to_str().ok()?;
    let last = range.rsplit('-').next()?.trim().parse::<u64>().ok()?;
    Some(last + 1)
}

/// Google's tokens last about 1 h; renew before that, or the file after it is refused.
fn token_is_fresh(obtained: Instant, now: Instant) -> bool {
    now.duration_since(obtained) < Duration::from_secs(50 * 60)
}

async fn backoff(attempt: u32) {
    let secs = 1u64 << attempt.min(5); // 2, 4, 8, 16, 32 s
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_renewed_before_it_expires() {
        let start = Instant::now();
        assert!(token_is_fresh(start, start + Duration::from_secs(49 * 60)));
        assert!(!token_is_fresh(start, start + Duration::from_secs(51 * 60)));
    }
}
