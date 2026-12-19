//! Formato binário de `secrets.key`/`secrets.dat` e a criptografia de envelope:
//! uma DEK (chave de dados, 32 bytes aleatórios) protege `secrets.dat`; a DEK em si é
//! "envolvida" (wrapped) por até duas camadas independentes — DPAPI e/ou uma senha de
//! recuperação — guardadas em `secrets.key`. Trocar a senha de recuperação só troca o
//! wrap, nunca precisa re-criptografar o conteúdo protegido com uma DEK antiga.

use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::backup::encryption::{decrypt_block, encrypt_block};
use super::dpapi;

const KEY_MAGIC: &[u8; 4] = b"BSKY";
const KEY_FORMAT_VERSION: u8 = 1;
const FLAG_DPAPI: u8 = 0b01;
const FLAG_PASSPHRASE: u8 = 0b10;
/// Embrulho amarrado à MÁQUINA (não à conta). Qualquer processo local abre, então existe
/// só como ponte: é assim que o daemon, rodando com outra identidade (SYSTEM), alcança a
/// DEK uma primeira vez. Ele troca essa ponte pelo embrulho dele e a remove.
const FLAG_DPAPI_MACHINE: u8 = 0b100;
/// Embrulho de conta, igual ao `FLAG_DPAPI`, mas da identidade sob a qual o daemon roda.
/// Dois compartimentos porque usuário e serviço são contas diferentes e cada DPAPI só
/// abre o seu.
const FLAG_DPAPI_SERVICE: u8 = 0b1000;

#[derive(Default, Serialize, Deserialize)]
pub struct CloudSecrets {
    #[serde(default)]
    pub access_key: String,
    #[serde(default)]
    pub secret_key: String,
    #[serde(default)]
    pub refresh_token: String,
}

/// Espelha os campos sensíveis de `AppConfig` — é o conteúdo (em claro) de `secrets.dat`
/// antes de ser criptografado com a DEK. `#[serde(default)]` em tudo para que um
/// `secrets.dat` de uma versão anterior (com menos campos) continue carregando.
#[derive(Default, Serialize, Deserialize)]
pub struct ProtectedSecrets {
    #[serde(default)]
    pub global_encryption_key: String,
    #[serde(default)]
    pub job_encryption_keys: BTreeMap<String, String>,
    #[serde(default)]
    pub cloud_profiles: BTreeMap<String, CloudSecrets>,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default)]
    pub telegram_bot_token: String,
    #[serde(default)]
    pub telegram_chat_id: String,
}

impl ProtectedSecrets {
    pub fn is_empty(&self) -> bool {
        self.global_encryption_key.is_empty()
            && self.job_encryption_keys.is_empty()
            && self.cloud_profiles.values().all(|c| {
                c.access_key.is_empty() && c.secret_key.is_empty() && c.refresh_token.is_empty()
            })
            && self.webhook_url.is_empty()
            && self.telegram_bot_token.is_empty()
            && self.telegram_chat_id.is_empty()
    }
}

/// Conteúdo (já parseado) de `secrets.key`: a mesma DEK envolvida de várias formas
/// independentes — pela conta do usuário, pela conta do daemon, pela máquina (ponte) e
/// pela senha de recuperação.
#[derive(Default, Clone)]
pub struct KeyFile {
    pub dpapi_wrapped: Option<Vec<u8>>,
    pub passphrase_salt: Option<[u8; 32]>,
    pub passphrase_wrapped: Option<Vec<u8>>,
    /// Ponte temporária entre contas. Ver `FLAG_DPAPI_MACHINE`.
    pub dpapi_machine_wrapped: Option<Vec<u8>>,
    /// Embrulho da conta sob a qual o daemon roda. Ver `FLAG_DPAPI_SERVICE`.
    pub dpapi_service_wrapped: Option<Vec<u8>>,
}

impl KeyFile {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut flags = 0u8;
        if self.dpapi_wrapped.is_some() {
            flags |= FLAG_DPAPI;
        }
        if self.passphrase_wrapped.is_some() && self.passphrase_salt.is_some() {
            flags |= FLAG_PASSPHRASE;
        }
        if self.dpapi_machine_wrapped.is_some() {
            flags |= FLAG_DPAPI_MACHINE;
        }
        if self.dpapi_service_wrapped.is_some() {
            flags |= FLAG_DPAPI_SERVICE;
        }

        let mut out = Vec::new();
        out.extend_from_slice(KEY_MAGIC);
        out.push(KEY_FORMAT_VERSION);
        out.push(flags);

        if let Some(w) = &self.dpapi_wrapped {
            out.extend_from_slice(&(w.len() as u32).to_le_bytes());
            out.extend_from_slice(w);
        }
        if flags & FLAG_PASSPHRASE != 0 {
            let salt = self.passphrase_salt.as_ref().unwrap();
            let w = self.passphrase_wrapped.as_ref().unwrap();
            out.push(0u8); // kdf_id: 0 = Argon2id (reservado para futuras trocas de algoritmo)
            out.extend_from_slice(salt);
            out.extend_from_slice(&(w.len() as u32).to_le_bytes());
            out.extend_from_slice(w);
        }
        // Os dois blocos novos vão DEPOIS do de senha, de propósito: uma versão anterior
        // do app lê os dois primeiros blocos e simplesmente ignora o que sobra no fim.
        // Pô-los no meio faria essa versão ler o bloco errado e recusar o arquivo.
        for w in [&self.dpapi_machine_wrapped, &self.dpapi_service_wrapped].into_iter().flatten() {
            out.extend_from_slice(&(w.len() as u32).to_le_bytes());
            out.extend_from_slice(w);
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < 6 || &data[0..4] != KEY_MAGIC {
            return Err("secrets.key com assinatura inválida".to_string());
        }
        let version = data[4];
        if version != KEY_FORMAT_VERSION {
            return Err(format!("secrets.key com versão de formato desconhecida ({})", version));
        }
        let flags = data[5];
        let mut pos = 6usize;
        let mut result = KeyFile::default();

        if flags & FLAG_DPAPI != 0 {
            if data.len() < pos + 4 {
                return Err("secrets.key truncado (bloco DPAPI)".to_string());
            }
            let len = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if data.len() < pos + len {
                return Err("secrets.key truncado (bloco DPAPI)".to_string());
            }
            result.dpapi_wrapped = Some(data[pos..pos + len].to_vec());
            pos += len;
        }
        if flags & FLAG_PASSPHRASE != 0 {
            if data.len() < pos + 1 + 32 + 4 {
                return Err("secrets.key truncado (bloco de senha)".to_string());
            }
            pos += 1; // kdf_id — só Argon2id suportado por enquanto, ignorado
            let mut salt = [0u8; 32];
            salt.copy_from_slice(&data[pos..pos + 32]);
            pos += 32;
            let len = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if data.len() < pos + len {
                return Err("secrets.key truncado (bloco de senha)".to_string());
            }
            result.passphrase_salt = Some(salt);
            result.passphrase_wrapped = Some(data[pos..pos + len].to_vec());
            pos += len;
        }
        if flags & FLAG_DPAPI_MACHINE != 0 {
            result.dpapi_machine_wrapped = Some(ler_bloco(data, &mut pos, "ponte de máquina")?);
        }
        if flags & FLAG_DPAPI_SERVICE != 0 {
            result.dpapi_service_wrapped = Some(ler_bloco(data, &mut pos, "conta do serviço")?);
        }
        Ok(result)
    }
}

/// Lê um bloco `[tamanho u32][bytes]` a partir de `pos`, avançando-o.
fn ler_bloco(data: &[u8], pos: &mut usize, qual: &str) -> Result<Vec<u8>, String> {
    if data.len() < *pos + 4 {
        return Err(format!("secrets.key truncado (bloco {})", qual));
    }
    let len = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap()) as usize;
    *pos += 4;
    if data.len() < *pos + len {
        return Err(format!("secrets.key truncado (bloco {})", qual));
    }
    let bloco = data[*pos..*pos + len].to_vec();
    *pos += len;
    Ok(bloco)
}

/// Deriva uma chave de 32 bytes a partir de uma senha + salt aleatório (Argon2id) — usada
/// só para envolver a DEK via a senha de recuperação. Deliberadamente NÃO reaproveita
/// `encryption::derive_key` (que usa um salt fixo global para outro propósito: convergência
/// de deduplicação entre máquinas) — misturar os dois domínios de uso na mesma chave seria
/// reuso de chave entre contextos diferentes.
pub fn derive_wrap_key(passphrase: &str, salt: &[u8; 32]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    crate::backup::encryption::argon2_fixo()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| format!("Falha ao derivar chave com Argon2: {}", e))?;
    Ok(key)
}

pub fn generate_dek() -> [u8; 32] {
    let mut dek = [0u8; 32];
    OsRng.fill_bytes(&mut dek);
    dek
}

pub fn generate_salt() -> [u8; 32] {
    let mut salt = [0u8; 32];
    OsRng.fill_bytes(&mut salt);
    salt
}

pub fn wrap_with_dpapi(dek: &[u8; 32]) -> Result<Vec<u8>, String> {
    dpapi::protect(dek)
}

pub fn unwrap_with_dpapi(wrapped: &[u8]) -> Result<[u8; 32], String> {
    to_dek(dpapi::unprotect(wrapped)?)
}

/// Ponte entre contas: ver `FLAG_DPAPI_MACHINE`.
pub fn wrap_with_dpapi_machine(dek: &[u8; 32]) -> Result<Vec<u8>, String> {
    dpapi::protect_machine(dek)
}

pub fn wrap_with_passphrase(dek: &[u8; 32], passphrase: &str, salt: &[u8; 32]) -> Result<Vec<u8>, String> {
    let kek = derive_wrap_key(passphrase, salt)?;
    encrypt_block(dek, &kek)
}

pub fn unwrap_with_passphrase(wrapped: &[u8], passphrase: &str, salt: &[u8; 32]) -> Result<[u8; 32], String> {
    let kek = derive_wrap_key(passphrase, salt)?;
    to_dek(decrypt_block(wrapped, &kek)?)
}

fn to_dek(bytes: Vec<u8>) -> Result<[u8; 32], String> {
    if bytes.len() != 32 {
        return Err("DEK com tamanho inválido após destravar".to_string());
    }
    let mut dek = [0u8; 32];
    dek.copy_from_slice(&bytes);
    Ok(dek)
}

pub fn encrypt_secrets(secrets: &ProtectedSecrets, dek: &[u8; 32]) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(secrets).map_err(|e| format!("Falha ao serializar segredos: {}", e))?;
    encrypt_block(&json, dek)
}

pub fn decrypt_secrets(data: &[u8], dek: &[u8; 32]) -> Result<ProtectedSecrets, String> {
    let json = decrypt_block(data, dek)?;
    serde_json::from_slice(&json).map_err(|e| format!("secrets.dat corrompido: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_file_roundtrip_dpapi_only() {
        let kf = KeyFile {
            dpapi_wrapped: Some(vec![1, 2, 3, 4, 5]),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: None,
        };
        let bytes = kf.to_bytes();
        let parsed = KeyFile::from_bytes(&bytes).unwrap();
        assert_eq!(parsed.dpapi_wrapped, Some(vec![1, 2, 3, 4, 5]));
        assert!(parsed.passphrase_wrapped.is_none());
    }

    #[test]
    fn key_file_roundtrip_both_wraps() {
        let kf = KeyFile {
            dpapi_wrapped: Some(vec![9, 8, 7]),
            passphrase_salt: Some([7u8; 32]),
            passphrase_wrapped: Some(vec![1, 1, 2, 3, 5, 8]),
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: None,
        };
        let bytes = kf.to_bytes();
        let parsed = KeyFile::from_bytes(&bytes).unwrap();
        assert_eq!(parsed.dpapi_wrapped, Some(vec![9, 8, 7]));
        assert_eq!(parsed.passphrase_salt, Some([7u8; 32]));
        assert_eq!(parsed.passphrase_wrapped, Some(vec![1, 1, 2, 3, 5, 8]));
    }

    #[test]
    fn key_file_roundtrip_com_os_quatro_embrulhos() {
        let kf = KeyFile {
            dpapi_wrapped: Some(vec![1, 2, 3]),
            passphrase_salt: Some([5u8; 32]),
            passphrase_wrapped: Some(vec![4, 5, 6, 7]),
            dpapi_machine_wrapped: Some(vec![8, 9]),
            dpapi_service_wrapped: Some(vec![10, 11, 12]),
        };
        let parsed = KeyFile::from_bytes(&kf.to_bytes()).unwrap();
        assert_eq!(parsed.dpapi_wrapped, Some(vec![1, 2, 3]));
        assert_eq!(parsed.passphrase_salt, Some([5u8; 32]));
        assert_eq!(parsed.passphrase_wrapped, Some(vec![4, 5, 6, 7]));
        assert_eq!(parsed.dpapi_machine_wrapped, Some(vec![8, 9]));
        assert_eq!(parsed.dpapi_service_wrapped, Some(vec![10, 11, 12]));
    }

    #[test]
    fn key_file_com_ponte_mas_sem_embrulho_do_servico() {
        let kf = KeyFile {
            dpapi_wrapped: Some(vec![1]),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: Some(vec![2, 2, 2]),
            dpapi_service_wrapped: None,
        };
        let parsed = KeyFile::from_bytes(&kf.to_bytes()).unwrap();
        assert_eq!(parsed.dpapi_machine_wrapped, Some(vec![2, 2, 2]));
        assert!(parsed.dpapi_service_wrapped.is_none());
    }

    /// Um `secrets.key` escrito por esta versão tem de continuar legível por uma versão
    /// anterior do app: ela lê os dois primeiros blocos e ignora o resto. Por isso os
    /// blocos novos vão no FIM — no meio, a versão antiga leria o bloco errado e recusaria
    /// o arquivo, e quem voltasse uma versão perderia o acesso aos segredos.
    #[test]
    fn os_blocos_novos_ficam_no_fim_para_a_versao_anterior_continuar_lendo() {
        let como_antes = KeyFile {
            dpapi_wrapped: Some(vec![1, 2, 3]),
            passphrase_salt: Some([5u8; 32]),
            passphrase_wrapped: Some(vec![4, 5, 6, 7]),
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: None,
        };
        let mut agora = como_antes.clone();
        agora.dpapi_machine_wrapped = Some(vec![8, 9]);
        agora.dpapi_service_wrapped = Some(vec![10, 11, 12]);

        let antes = como_antes.to_bytes();
        let depois = agora.to_bytes();

        assert!(depois.len() > antes.len());
        // Byte 5 são os flags, e eles mudam de propósito. Todo o resto do começo tem de
        // ser idêntico: é o que a versão anterior lê.
        assert_eq!(antes[..5], depois[..5], "cabeçalho mudou");
        assert_eq!(
            antes[6..],
            depois[6..antes.len()],
            "os blocos antigos saíram do lugar: uma versão anterior leria lixo"
        );
    }

    #[test]
    fn key_file_rejects_bad_magic() {
        assert!(KeyFile::from_bytes(b"XXXX\x01\x00").is_err());
    }

    #[test]
    fn key_file_rejects_unknown_version() {
        let mut bytes = KEY_MAGIC.to_vec();
        bytes.push(99);
        bytes.push(0);
        assert!(KeyFile::from_bytes(&bytes).is_err());
    }

    #[test]
    fn key_file_rejects_truncated_data() {
        assert!(KeyFile::from_bytes(b"BSKY\x01\x01\x00\x00\x00").is_err());
    }

    #[test]
    fn wrap_unwrap_with_passphrase_roundtrip() {
        let dek = generate_dek();
        let salt = generate_salt();
        let wrapped = wrap_with_passphrase(&dek, "senha-correta", &salt).unwrap();
        let unwrapped = unwrap_with_passphrase(&wrapped, "senha-correta", &salt).unwrap();
        assert_eq!(dek, unwrapped);
    }

    #[test]
    fn unwrap_with_wrong_passphrase_fails() {
        let dek = generate_dek();
        let salt = generate_salt();
        let wrapped = wrap_with_passphrase(&dek, "senha-correta", &salt).unwrap();
        assert!(unwrap_with_passphrase(&wrapped, "senha-errada", &salt).is_err());
    }

    #[test]
    fn encrypt_decrypt_secrets_roundtrip() {
        let dek = generate_dek();
        let mut job_encryption_keys = BTreeMap::new();
        job_encryption_keys.insert("job1".to_string(), "chave-job".to_string());
        let mut cloud_profiles = BTreeMap::new();
        cloud_profiles.insert(
            "cloud1".to_string(),
            CloudSecrets {
                access_key: "access".to_string(),
                secret_key: "secret".to_string(),
                refresh_token: "refresh".to_string(),
            },
        );
        let secrets = ProtectedSecrets {
            global_encryption_key: "chave-global".to_string(),
            job_encryption_keys,
            cloud_profiles,
            webhook_url: "https://example.invalid/hook".to_string(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
        };

        let encrypted = encrypt_secrets(&secrets, &dek).unwrap();
        assert!(!String::from_utf8_lossy(&encrypted).contains("chave-global"));

        let decrypted = decrypt_secrets(&encrypted, &dek).unwrap();
        assert_eq!(decrypted.global_encryption_key, "chave-global");
        assert_eq!(decrypted.job_encryption_keys.get("job1").unwrap(), "chave-job");
        assert_eq!(decrypted.cloud_profiles.get("cloud1").unwrap().access_key, "access");
        assert_eq!(decrypted.webhook_url, "https://example.invalid/hook");
    }

    #[test]
    fn protected_secrets_is_empty_detects_any_populated_field() {
        assert!(ProtectedSecrets::default().is_empty());

        let s = ProtectedSecrets { global_encryption_key: "x".to_string(), ..Default::default() };
        assert!(!s.is_empty());

        let mut cloud_profiles = BTreeMap::new();
        cloud_profiles.insert("c".to_string(), CloudSecrets { access_key: "a".to_string(), ..Default::default() });
        let s2 = ProtectedSecrets { cloud_profiles, ..Default::default() };
        assert!(!s2.is_empty());
    }

    #[test]
    fn derive_wrap_key_is_deterministic_for_same_salt() {
        let salt = [3u8; 32];
        let k1 = derive_wrap_key("minha-senha", &salt).unwrap();
        let k2 = derive_wrap_key("minha-senha", &salt).unwrap();
        assert_eq!(k1, k2);
    }

    #[test]
    fn derive_wrap_key_differs_for_different_salts() {
        // A separação de domínio (senha de recuperação vs. chave de backup, que usa um
        // salt fixo global diferente) depende do salt do wrap ser sempre aleatório e
        // nunca reaproveitado — nunca o mesmo salt fixo usado por `encryption::derive_key`.
        let k1 = derive_wrap_key("mesma-senha", &generate_salt()).unwrap();
        let k2 = derive_wrap_key("mesma-senha", &generate_salt()).unwrap();
        assert_ne!(k1, k2);
    }
}
