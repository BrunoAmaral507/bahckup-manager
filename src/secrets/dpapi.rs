//! Wrapper fino sobre a API DPAPI do Windows (`CryptProtectData`/`CryptUnprotectData`),
//! usada para envolver a DEK (chave de dados) de forma amarrada ao usuário/máquina Windows
//! atual, sem exigir nenhuma senha do usuário no caminho normal (silencioso). Não protege
//! contra alguém com acesso à mesma conta de usuário Windows — só contra alguém que só tem
//! os arquivos (disco copiado, pen-drive, backup do sistema).

#[cfg(windows)]
mod imp {
    #[repr(C)]
    struct DataBlob {
        size: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *mut DataBlob,
            description: *const u16,
            entropy: *mut DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *mut DataBlob,
            description: *mut *mut u16,
            entropy: *mut DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GetLastError() -> u32;
    }

    // CRYPTPROTECT_UI_FORBIDDEN: nunca deixa o Windows abrir um prompt gráfico —
    // essencial porque o daemon roda sem sessão interativa (janela oculta).
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    // CRYPTPROTECT_LOCAL_MACHINE: amarra o blob à máquina, não à conta. Qualquer processo
    // local consegue abrir — é por isso que só serve de ponte temporária entre a conta do
    // usuário e a conta de serviço do daemon (ver `envelope.rs`), nunca de proteção final.
    const CRYPTPROTECT_LOCAL_MACHINE: u32 = 0x4;

    fn crypt(data: &[u8], protect: bool) -> Result<Vec<u8>, String> {
        crypt_com(data, protect, 0)
    }

    fn crypt_com(data: &[u8], protect: bool, flags_extras: u32) -> Result<Vec<u8>, String> {
        let mut input = DataBlob {
            size: data.len() as u32,
            data: data.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            size: 0,
            data: std::ptr::null_mut(),
        };
        let result = unsafe {
            if protect {
                CryptProtectData(
                    &mut input,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN | flags_extras,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &mut input,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            }
        };
        if result == 0 {
            let code = unsafe { GetLastError() };
            return Err(format!("Windows DPAPI falhou (código {})", code));
        }

        let bytes = unsafe { std::slice::from_raw_parts(output.data, output.size as usize).to_vec() };
        unsafe {
            LocalFree(output.data as *mut std::ffi::c_void);
        }
        Ok(bytes)
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        crypt(data, true)
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        crypt(data, false)
    }

    /// Protege amarrado à máquina em vez da conta. `unprotect` abre os dois: o flag é só
    /// de quem protege.
    pub fn protect_machine(data: &[u8]) -> Result<Vec<u8>, String> {
        crypt_com(data, true, CRYPTPROTECT_LOCAL_MACHINE)
    }
}

/// Fora do Windows não há DPAPI. O equivalente: uma chave aleatória por usuário em
/// `~/.config/bahckup-manager/local.key`, legível só pelo dono (0600), separada da pasta de
/// dados. Protege o mesmo que o DPAPI — quem só tem os arquivos de dados (config copiada,
/// backup da pasta) não lê os segredos — e, como ele, não protege de quem já roda código
/// com a mesma conta. O daemon roda com a conta do usuário (unidade systemd `--user`), por
/// isso não existe o escopo de máquina.
#[cfg(not(windows))]
mod imp {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    use std::path::PathBuf;

    fn pasta_da_chave() -> Result<PathBuf, String> {
        if let Some(dir) = std::env::var_os("BAHMAN_LOCAL_KEY_DIR") {
            return Ok(PathBuf::from(dir));
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or("Sem HOME: não há onde guardar a chave local de segredos")?;
        Ok(base.join("bahckup-manager"))
    }

    /// Lê a chave local; cria na primeira vez. `create_new` evita que dois processos
    /// (TUI e daemon subindo juntos) gravem chaves diferentes: o segundo lê a do primeiro.
    fn chave_local() -> Result<[u8; 32], String> {
        let dir = pasta_da_chave()?;
        let path = dir.join("local.key");
        if let Ok(bytes) = std::fs::read(&path) {
            return bytes.try_into().map_err(|_| format!("{} corrompida (tamanho inválido)", path.display()));
        }
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| format!("Falha ao criar {}: {}", dir.display(), e))?;
        let chave: [u8; 32] = rand::random();
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
            Ok(mut f) => {
                f.write_all(&chave).and_then(|_| f.sync_all()).map_err(|e| format!("Falha ao gravar {}: {}", path.display(), e))?;
                Ok(chave)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                bytes.try_into().map_err(|_| format!("{} corrompida (tamanho inválido)", path.display()))
            }
            Err(e) => Err(format!("Falha ao criar {}: {}", path.display(), e)),
        }
        .inspect(|_| {
            // Reforço: um umask frouxo não pode deixar a chave legível por outros.
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        })
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        crate::backup::encryption::encrypt_block(data, &chave_local()?)
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        crate::backup::encryption::decrypt_block(data, &chave_local()?)
    }

    pub fn protect_machine(_data: &[u8]) -> Result<Vec<u8>, String> {
        Err("Sem escopo de máquina fora do Windows: o daemon usa a conta do usuário".to_string())
    }
}

pub use imp::{protect, protect_machine, unprotect};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_empty_payload() {
        let protected = protect(b"").unwrap();
        assert_eq!(unprotect(&protected).unwrap(), b"");
    }

    #[test]
    fn dpapi_roundtrip_small_payload() {
        let original = b"segredo-de-teste-32-bytes-DEK!!";
        let protected = protect(original).unwrap();
        assert_ne!(protected, original);
        assert_eq!(unprotect(&protected).unwrap(), original);
    }

    #[test]
    fn dpapi_roundtrip_1kb_payload() {
        let original = vec![0x42u8; 1024];
        let protected = protect(&original).unwrap();
        assert_eq!(unprotect(&protected).unwrap(), original);
    }

    #[test]
    fn dpapi_unprotect_rejects_tampered_blob() {
        let original = b"dados-originais";
        let mut protected = protect(original).unwrap();
        let last = protected.len() - 1;
        protected[last] ^= 0xFF;
        assert!(unprotect(&protected).is_err());
    }

    #[test]
    fn dpapi_unprotect_rejects_garbage() {
        assert!(unprotect(b"isso nao e um blob DPAPI valido").is_err());
    }

    /// O blob de máquina abre com o mesmo `unprotect` — o flag é só de quem protege.
    #[cfg(windows)]
    #[test]
    fn dpapi_de_maquina_roundtrip() {
        let original = b"DEK-de-32-bytes-para-a-ponte!!!!";
        let protegido = protect_machine(original).unwrap();
        assert_ne!(protegido, original);
        assert_eq!(unprotect(&protegido).unwrap(), original);
    }

    /// Os dois escopos produzem blobs diferentes para o mesmo dado: o de usuário não
    /// serve de ponte, e é essa diferença que o daemon como SYSTEM depende.
    #[cfg(windows)]
    #[test]
    fn os_dois_escopos_produzem_blobs_diferentes() {
        let original = b"mesma entrada";
        assert_ne!(protect(original).unwrap(), protect_machine(original).unwrap());
    }
}
