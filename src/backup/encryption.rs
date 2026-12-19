use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use argon2::Argon2;
use rand::RngCore;

/// Prefixo mágico para identificar blocos criptografados.
///
/// É também a versão do formato: `BENC` = AES-256-GCM com chave de `derive_key`. Mudar
/// cifra, KDF ou salt exige uma assinatura nova, lida ao lado desta; nunca reaproveitar
/// `BENC`, ou os backups já gravados deixam de abrir.
pub(crate) const ENCRYPTED_MAGIC: &[u8; 4] = b"BENC";

/// Argon2id v0x13, m=19 MiB, t=2, p=1: os padrões do crate argon2 0.5, escritos por
/// extenso porque uma versão nova do crate pode mudar os padrões, e com eles a chave de
/// todo backup e de todo `secrets.key` já gravado. `kdf_nao_mudou` trava os valores.
pub(crate) fn argon2_fixo() -> Argon2<'static> {
    let params = argon2::Params::new(19 * 1024, 2, 1, Some(32)).expect("parâmetros Argon2 válidos");
    Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
}

/// Deriva uma chave AES-256 (32 bytes) a partir de uma senha usando Argon2.
///
/// Usa um salt estático global para que a mesma senha sempre gere a mesma chave
/// independentemente da máquina (necessário para deduplicação na nuvem cruzada).
///
/// **Custo dessa escolha, de propósito e documentado:** o salt é o mesmo para todas as
/// instalações do produto, então quem conseguir blocos criptografados pode montar *um*
/// dicionário de senhas que serve contra qualquer usuário, em vez de ter que atacar cada
/// instalação separadamente. O que protege aqui é só o comprimento da senha — a
/// recomendação de senha longa na tela de configurações não é enfeite. Um salt por
/// instalação eliminaria o ataque em lote, mas quebraria a deduplicação entre máquinas,
/// que é o motivo de existir deste formato.
///
/// Note que isto vale só para a chave dos *backups*. A senha de recuperação dos segredos
/// locais usa salt aleatório por instalação (ver `secrets::envelope::derive_wrap_key`).
pub fn derive_key(password: &str) -> Result<[u8; 32], String> {
    let salt = b"BahckupManagerGlobalSalt_v2_2026"; // Exatamente 32 bytes
    let mut key = [0u8; 32];
    argon2_fixo()
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| format!("Falha ao derivar chave com Argon2: {}", e))?;
    Ok(key)
}

/// Criptografa dados com AES-256-GCM.
/// Retorna: [MAGIC(4)] [NONCE(12)] [CIPHERTEXT+TAG(...)]
pub fn encrypt_block(data: &[u8], key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| format!("Erro ao criar cipher AES: {}", e))?;

    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, data)
        .map_err(|e| format!("Erro ao criptografar bloco: {}", e))?;

    // Formato: MAGIC + NONCE + CIPHERTEXT
    let mut output = Vec::with_capacity(4 + 12 + ciphertext.len());
    output.extend_from_slice(ENCRYPTED_MAGIC);
    output.extend_from_slice(&nonce_bytes);
    output.extend_from_slice(&ciphertext);

    Ok(output)
}

/// Descriptografa dados que foram criptografados com `encrypt_block`.
pub fn decrypt_block(encrypted_data: &[u8], key: &[u8; 32]) -> Result<Vec<u8>, String> {
    if encrypted_data.len() < 4 + 12 {
        return Err("Dados criptografados muito curtos".to_string());
    }

    // Verificar magic
    if &encrypted_data[..4] != ENCRYPTED_MAGIC {
        return Err("Bloco não possui assinatura de criptografia válida".to_string());
    }

    let nonce_bytes = &encrypted_data[4..16];
    let ciphertext = &encrypted_data[16..];

    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| format!("Erro ao criar cipher AES: {}", e))?;

    let nonce = Nonce::from_slice(nonce_bytes);

    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| format!("Erro ao descriptografar (senha incorreta?): {}", e))
}

/// Comprime dados usando Zstandard (nível 3 = bom equilíbrio velocidade/taxa).
pub fn compress_block(data: &[u8]) -> Result<Vec<u8>, String> {
    zstd::encode_all(data, 3).map_err(|e| format!("Erro ao comprimir bloco: {}", e))
}

/// Descomprime dados Zstandard.
pub fn decompress_block(data: &[u8]) -> Result<Vec<u8>, String> {
    zstd::decode_all(data).map_err(|e| format!("Erro ao descomprimir bloco: {}", e))
}

/// Pipeline completo: comprime (opcional) e depois criptografa (opcional).
pub fn process_block(data: &[u8], key: Option<&[u8; 32]>, compress: bool) -> Result<Vec<u8>, String> {
    let mut processed = data.to_vec();

    if compress {
        processed = compress_block(&processed)?;
    }

    if let Some(k) = key {
        processed = encrypt_block(&processed, k)?;
    }

    Ok(processed)
}

/// Pipeline reverso: descriptografa (opcional) e depois descomprime (opcional).
pub fn restore_block(data: &[u8], key: Option<&[u8; 32]>, compressed: bool) -> Result<Vec<u8>, String> {
    let mut processed = data.to_vec();

    if let Some(k) = key {
        processed = decrypt_block(&processed, k)?;
    }

    if compressed {
        processed = decompress_block(&processed)?;
    }

    Ok(processed)
}

/// Identifica com que senha e compressão um bloco foi gravado. Vai no nome do bloco
/// (`<sha256 do original>-<variante>`): sem isso, depois de trocar a senha o backup novo
/// reaproveitava blocos cifrados com a antiga e nenhuma das duas abria tudo.
///
/// Não enfraquece a senha: testar um palpite contra ela custa o mesmo Argon2 que contra o
/// próprio bloco.
pub fn variante(key: Option<&[u8; 32]>, compress: bool) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"bahman-bloco-v2");
    h.update([compress as u8, key.is_some() as u8]);
    if let Some(k) = key {
        h.update(k);
    }
    h.finalize()[..8].iter().map(|b| format!("{:02x}", b)).collect()
}

/// `true` se o nome do bloco diz que ele foi gravado com uma senha que não é `key`. Blocos
/// do formato antigo (só o hash) não dizem nada, então devolvem `false`.
pub fn bloco_de_outra_senha(id: &str, key: Option<&[u8; 32]>) -> bool {
    let Some((_, v)) = id.split_once('-') else { return false; };
    ![(key, true), (key, false), (None, true), (None, false)]
        .iter()
        .any(|(k, c)| variante(*k, *c) == v)
}

/// Abre um bloco e confere o SHA-256 com o do nome, que é sempre o do conteúdo original.
///
/// `compressed` é só o primeiro palpite: a configuração do job pode ter mudado depois do
/// backup. Um bloco sem cifra abre mesmo com senha configurada, senão ligar a criptografia
/// tornaria inacessíveis os backups anteriores. Quem decide se o resultado presta é o hash.
pub fn abrir_bloco(raw: &[u8], id: &str, key: Option<&[u8; 32]>, compressed: bool) -> Result<Vec<u8>, String> {
    use sha2::{Digest, Sha256};
    let hash = id.split('-').next().unwrap_or(id);
    let cifrado = raw.starts_with(ENCRYPTED_MAGIC);

    let mut chaves = vec![None];
    if cifrado && key.is_some() {
        chaves.insert(0, key);
    }
    for k in chaves {
        for c in [compressed, !compressed] {
            let Ok(data) = restore_block(raw, k, c) else { continue; };
            let real: String = Sha256::digest(&data).iter().map(|b| format!("{:02x}", b)).collect();
            if real.eq_ignore_ascii_case(hash) {
                return Ok(data);
            }
        }
    }
    Err(match (cifrado, key) {
        (true, None) => format!("Bloco {} está cifrado: informe a senha usada neste backup", hash),
        (true, Some(_)) => format!("Bloco {} não abriu: senha incorreta (se a senha foi trocada, use a da época do backup) ou bloco corrompido", hash),
        (false, _) => format!("Bloco {} não confere com o original: está corrompido", hash),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Backups feitos antes da variante têm blocos só com o hash no nome.
    #[test]
    fn bloco_do_formato_antigo_continua_abrindo() {
        use sha2::{Digest, Sha256};
        let hash: String = Sha256::digest(b"dados").iter().map(|b| format!("{:02x}", b)).collect();
        let (a, b) = ([1u8; 32], [2u8; 32]);
        for comp in [true, false] {
            let cifrado = process_block(b"dados", Some(&a), comp).unwrap();
            assert_eq!(abrir_bloco(&cifrado, &hash, Some(&a), comp).unwrap(), b"dados");
            assert_eq!(abrir_bloco(&cifrado, &hash, Some(&a), !comp).unwrap(), b"dados");
            assert!(abrir_bloco(&cifrado, &hash, Some(&b), comp).is_err());
            assert!(abrir_bloco(&cifrado, &hash, None, comp).is_err());
            let aberto = process_block(b"dados", None, comp).unwrap();
            assert_eq!(abrir_bloco(&aberto, &hash, Some(&a), comp).unwrap(), b"dados");
        }
        assert!(abrir_bloco(b"lixo", &hash, None, false).is_err());
        // Um arquivo comum que por acaso começa com a assinatura não está cifrado.
        let hash: String = Sha256::digest(b"BENC texto comum").iter().map(|b| format!("{:02x}", b)).collect();
        assert_eq!(abrir_bloco(b"BENC texto comum", &hash, Some(&a), false).unwrap(), b"BENC texto comum");
        assert!(!bloco_de_outra_senha(&hash, Some(&a)));
    }

    /// Se este teste quebrar, nenhum backup criptografado nem `secrets.key` já gravado
    /// abre mais. Não atualize os valores: desfaça a mudança na derivação.
    #[test]
    fn kdf_nao_mudou() {
        let h = |k: [u8; 32]| k.iter().map(|b| format!("{:02x}", b)).collect::<String>();
        assert_eq!(h(derive_key("formato-v1").unwrap()),
            "2bec170c0021c69f3d76bd532ceb45408a72e17216e7ff48c2e575a1e98dc2a4");
        assert_eq!(h(crate::secrets::envelope::derive_wrap_key("formato-v1", &[7u8; 32]).unwrap()),
            "4bf11dc1da25f7ede2eb41dfd363a5605ad2959b7ef22f1a69662035d88d5476");
    }

    #[test]
    fn derive_key_is_deterministic_for_same_password() {
        let k1 = derive_key("senha123").unwrap();
        let k2 = derive_key("senha123").unwrap();
        assert_eq!(k1, k2);
    }

    #[test]
    fn derive_key_differs_for_different_passwords() {
        let k1 = derive_key("senha123").unwrap();
        let k2 = derive_key("outra_senha").unwrap();
        assert_ne!(k1, k2);
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key = derive_key("chave-teste").unwrap();
        let data = b"dados confidenciais de teste";
        let encrypted = encrypt_block(data, &key).unwrap();
        let decrypted = decrypt_block(&encrypted, &key).unwrap();
        assert_eq!(decrypted, data);
    }

    #[test]
    fn encrypt_output_does_not_contain_plaintext() {
        let key = derive_key("chave-teste").unwrap();
        let data = b"informacao sensivel que nao pode vazar em claro";
        let encrypted = encrypt_block(data, &key).unwrap();
        assert!(!encrypted.windows(data.len()).any(|w| w == data));
    }

    #[test]
    fn decrypt_with_wrong_key_fails() {
        let key_a = derive_key("senha_a").unwrap();
        let key_b = derive_key("senha_b").unwrap();
        let encrypted = encrypt_block(b"dados", &key_a).unwrap();
        assert!(decrypt_block(&encrypted, &key_b).is_err());
    }

    #[test]
    fn decrypt_rejects_tampered_ciphertext() {
        let key = derive_key("chave-teste").unwrap();
        let mut encrypted = encrypt_block(b"dados originais", &key).unwrap();
        let last = encrypted.len() - 1;
        encrypted[last] ^= 0xFF; // corrompe o último byte da tag GCM
        assert!(decrypt_block(&encrypted, &key).is_err());
    }

    #[test]
    fn decrypt_rejects_wrong_magic_bytes() {
        let key = derive_key("chave-teste").unwrap();
        let mut encrypted = encrypt_block(b"dados", &key).unwrap();
        encrypted[0] = b'X'; // corrompe o magic "BENC"
        assert!(decrypt_block(&encrypted, &key).is_err());
    }

    #[test]
    fn decrypt_rejects_too_short_input() {
        let key = derive_key("chave-teste").unwrap();
        assert!(decrypt_block(&[1, 2, 3], &key).is_err());
    }

    #[test]
    fn compress_decompress_roundtrip() {
        let data = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let compressed = compress_block(data).unwrap();
        let decompressed = decompress_block(&compressed).unwrap();
        assert_eq!(decompressed, data);
        assert!(compressed.len() < data.len(), "dados repetitivos deveriam comprimir para um tamanho menor");
    }

    #[test]
    fn process_and_restore_block_full_pipeline() {
        let key = derive_key("chave-pipeline").unwrap();
        let data = b"dados que passam por compressao e criptografia juntas";

        let processed = process_block(data, Some(&key), true).unwrap();
        let restored = restore_block(&processed, Some(&key), true).unwrap();
        assert_eq!(restored, data);
    }

    #[test]
    fn process_block_without_key_or_compression_is_passthrough() {
        let data = b"dados sem nenhum processamento";
        let processed = process_block(data, None, false).unwrap();
        assert_eq!(processed, data);
    }
}
