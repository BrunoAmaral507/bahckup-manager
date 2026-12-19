//! Leitura do `secrets.dat` gravado pelas versões anteriores ao envelope (DEK +
//! `secrets.key`). Naquele formato o arquivo inteiro era o JSON dos segredos protegido
//! direto com DPAPI (`CryptProtectData`, sem entropia) e não existia `secrets.key`. Os
//! nomes dos campos são os mesmos de `ProtectedSecrets`, então o JSON desserializa direto.
//!
//! Sem isso, a atualização apagava em silêncio as credenciais de nuvem e as chaves: o
//! código novo não conseguia decriptar o arquivo e deixava os campos em branco.

use super::dpapi;
use super::envelope::ProtectedSecrets;

/// Tenta interpretar `data` como um `secrets.dat` do formato antigo. `None` se não for
/// (DPAPI falha, ou o conteúdo não é o JSON esperado).
pub fn try_read(data: &[u8]) -> Option<ProtectedSecrets> {
    let json = dpapi::unprotect(data).ok()?;
    serde_json::from_slice(&json).ok()
}
