//! Criptografia em repouso para os campos sensíveis de `AppConfig` (chave de criptografia
//! global/por-job, credenciais de perfil de nuvem, tokens de notificação). Antes desses
//! campos ficavam em texto puro dentro de `config.json` — qualquer um com acesso ao
//! arquivo (disco copiado, pen-drive, backup do sistema) lia tudo direto.
//!
//! Desenho: criptografia de envelope. Uma DEK (chave de dados, 32 bytes aleatórios) por
//! instalação criptografa o conteúdo real (`secrets.dat`). A DEK em si fica "envolvida"
//! (`secrets.key`) de até duas formas independentes:
//! - **DPAPI** (sempre): amarrada ao usuário/máquina Windows atual, silenciosa, sem prompt
//!   — é o que permite o daemon (sem console, disparado por tarefa agendada) subir sozinho.
//! - **Senha de recuperação** (opcional, configurada em Configurações): permite recuperar
//!   os segredos numa instalação nova/outra máquina digitando a mesma senha. Rotacionar
//!   essa senha gera uma DEK nova e re-criptografa `secrets.dat` — uma cópia antiga dos
//!   arquivos + a senha antiga realmente param de funcionar, não é só cosmético.
//!
//! `AppConfig::load()`/`save()`/`save_merged()` (em `models/config.rs`) chamam este módulo
//! internamente — o resto do código continua tratando os campos como strings normais.
//!
//! Invariante crítica: nada aqui pode fazer `AppConfig::load()` retornar `Err`. Se a DEK
//! não puder ser resolvida (senha errada/ausente, DPAPI indisponível), os campos de
//! segredo ficam em branco — mesmo comportamento que já existe hoje para um campo nunca
//! preenchido — e `secrets_needs_unlock` é marcado para a TUI oferecer o desbloqueio.

pub mod cache;
pub mod dpapi;
pub mod envelope;
pub mod legacy;

pub use cache::DekCache;

use std::path::Path;

use crate::models::AppConfig;
use envelope::{CloudSecrets, KeyFile, ProtectedSecrets};

const SECRETS_DAT_FILENAME: &str = "secrets.dat";
const SECRETS_KEY_FILENAME: &str = "secrets.key";
const LEGACY_BACKUP_FILENAME: &str = "secrets.dat.legacy.bak";

/// `secrets.dat` sem `secrets.key` ao lado e legível como formato antigo (DPAPI direto).
fn read_legacy(data_dir: &Path) -> Option<ProtectedSecrets> {
    if data_dir.join(SECRETS_KEY_FILENAME).exists() {
        return None;
    }
    let data = std::fs::read(data_dir.join(SECRETS_DAT_FILENAME)).ok()?;
    legacy::try_read(&data)
}

/// Guarda uma cópia do `secrets.dat` antigo antes de ele ser substituído pelo formato novo.
fn backup_legacy(data_dir: &Path) -> Result<(), String> {
    let backup = data_dir.join(LEGACY_BACKUP_FILENAME);
    if backup.exists() {
        return Ok(());
    }
    std::fs::copy(data_dir.join(SECRETS_DAT_FILENAME), &backup)
        .map(|_| ())
        .map_err(|e| format!("Falha ao guardar cópia do secrets.dat antigo: {}", e))
}

fn collect(config: &AppConfig) -> ProtectedSecrets {
    ProtectedSecrets {
        global_encryption_key: config.global_settings.encryption_key.clone(),
        job_encryption_keys: config
            .jobs
            .iter()
            .filter(|j| !j.encryption_key.is_empty())
            .map(|j| (j.job_id.clone(), j.encryption_key.clone()))
            .collect(),
        cloud_profiles: config
            .cloud_profiles
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    CloudSecrets {
                        access_key: p.settings.access_key.clone(),
                        secret_key: p.settings.secret_key.clone(),
                        refresh_token: p.settings.refresh_token.clone(),
                    },
                )
            })
            .collect(),
        webhook_url: config.global_settings.notifications.webhook_url.clone(),
        telegram_bot_token: config.global_settings.notifications.telegram_bot_token.clone(),
        telegram_chat_id: config.global_settings.notifications.telegram_chat_id.clone(),
    }
}

fn apply(config: &mut AppConfig, secrets: ProtectedSecrets) {
    config.global_settings.encryption_key = secrets.global_encryption_key;
    config.global_settings.notifications.webhook_url = secrets.webhook_url;
    config.global_settings.notifications.telegram_bot_token = secrets.telegram_bot_token;
    config.global_settings.notifications.telegram_chat_id = secrets.telegram_chat_id;
    for job in &mut config.jobs {
        if let Some(v) = secrets.job_encryption_keys.get(&job.job_id) {
            job.encryption_key = v.clone();
        }
    }
    for profile in &mut config.cloud_profiles {
        if let Some(v) = secrets.cloud_profiles.get(&profile.id) {
            profile.settings.access_key = v.access_key.clone();
            profile.settings.secret_key = v.secret_key.clone();
            profile.settings.refresh_token = v.refresh_token.clone();
        }
    }
}

fn strip_in_place(config: &mut AppConfig) {
    config.global_settings.encryption_key.clear();
    config.global_settings.notifications.webhook_url.clear();
    config.global_settings.notifications.telegram_bot_token.clear();
    config.global_settings.notifications.telegram_chat_id.clear();
    for job in &mut config.jobs {
        job.encryption_key.clear();
    }
    for profile in &mut config.cloud_profiles {
        profile.settings.access_key.clear();
        profile.settings.secret_key.clear();
        profile.settings.refresh_token.clear();
    }
}

/// Clone de `config` com todos os campos de segredo em branco — é o que efetivamente vai
/// pro `config.json` em disco a partir de agora.
pub fn strip_for_write(config: &AppConfig) -> AppConfig {
    let mut clone = config.clone();
    strip_in_place(&mut clone);
    clone
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or_else(|| "Diretório inválido para gravação de segredos".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)
        .map_err(|e| format!("Falha ao criar arquivo temporário de segredos: {}", e))?;
    use std::io::Write;
    temp.write_all(data).map_err(|e| e.to_string())?;
    temp.flush().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| format!("Falha ao persistir arquivo de segredos: {}", e.error))?;
    Ok(())
}

/// Resolve a DEK sem tentar decriptar nada — usada por `persist()` (gravação). Tenta o
/// cache primeiro, depois `secrets.key` via DPAPI. Não faz auto-recuperação (isso é coisa
/// de leitura, ver `decrypt_with_self_heal`).
/// Abre a DEK com o embrulho que servir para QUEM ESTA RODANDO: a conta do usuario, a
/// conta do daemon, ou a ponte de maquina. Cada DPAPI so abre o que ele mesmo fechou,
/// entao tentar na ordem e o que faz o mesmo arquivo servir para as duas identidades.
fn unwrap_dek(key_file: &KeyFile) -> Option<[u8; 32]> {
    for embrulho in [
        key_file.dpapi_wrapped.as_ref(),
        key_file.dpapi_service_wrapped.as_ref(),
        key_file.dpapi_machine_wrapped.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if let Ok(dek) = envelope::unwrap_with_dpapi(embrulho) {
            return Some(dek);
        }
    }
    None
}

fn ler_key_file(data_dir: &Path) -> Option<KeyFile> {
    let bytes = std::fs::read(data_dir.join(SECRETS_KEY_FILENAME)).ok()?;
    KeyFile::from_bytes(&bytes).ok()
}

fn resolve_dek(data_dir: &Path, cache: &DekCache) -> Option<[u8; 32]> {
    if let Some(dek) = cache.get() {
        return Some(dek);
    }
    let dek = unwrap_dek(&ler_key_file(data_dir)?)?;
    cache.set(dek);
    Some(dek)
}

/// Decripta `secrets.dat` com auto-recuperação: se a DEK em cache falhar (outro processo
/// rotacionou a senha de recuperação enquanto este processo já estava de pé), invalida e
/// tenta resolver de novo via DPAPI antes de desistir.
fn decrypt_with_self_heal(data_dir: &Path, cache: &DekCache, encrypted: &[u8]) -> Option<ProtectedSecrets> {
    if let Some(dek) = cache.get() {
        if let Ok(secrets) = envelope::decrypt_secrets(encrypted, &dek) {
            return Some(secrets);
        }
        cache.invalidate();
    }
    let dek = unwrap_dek(&ler_key_file(data_dir)?)?;
    let secrets = envelope::decrypt_secrets(encrypted, &dek).ok()?;
    cache.set(dek);
    Some(secrets)
}

/// Grava os segredos atuais de `config` em `secrets.dat` (criptografados com a DEK),
/// gerando a DEK e o wrap DPAPI na primeira vez que há algo pra proteger. Se já existe uma
/// `secrets.key` mas a DEK não pôde ser resolvida (DPAPI indisponível numa instalação que
/// já tinha segredos protegidos), falha em vez de sobrescrever com uma DEK nova — evitaria
/// perder acesso ao que já estava protegido sem querer.
pub fn persist(config: &AppConfig, data_dir: &Path, cache: &DekCache) -> Result<(), String> {
    let secrets = collect(config);
    if secrets.is_empty() {
        return Ok(());
    }

    let dek = match resolve_dek(data_dir, cache) {
        Some(dek) => dek,
        None => {
            let key_path = data_dir.join(SECRETS_KEY_FILENAME);
            if key_path.exists() {
                return Err("Não foi possível destravar a chave de segredos existente (DPAPI indisponível)".to_string());
            }
            // Primeira gravação no formato novo por cima de um secrets.dat antigo: guarda
            // uma cópia antes, para nunca perder as credenciais.
            if read_legacy(data_dir).is_some() {
                backup_legacy(data_dir)?;
            }
            let dek = envelope::generate_dek();
            let wrapped = envelope::wrap_with_dpapi(&dek)?;
            let key_file = KeyFile {
                dpapi_wrapped: Some(wrapped),
                passphrase_salt: None,
                passphrase_wrapped: None,
                // A ponte ja nasce junto: o daemon pode subir com outra identidade antes
                // de o usuario abrir a TUI de novo. Ele a troca pelo embrulho dele.
                dpapi_machine_wrapped: envelope::wrap_with_dpapi_machine(&dek).ok(),
                dpapi_service_wrapped: None,
            };
            write_atomic(&key_path, &key_file.to_bytes())?;
            cache.set(dek);
            dek
        }
    };

    let encrypted = envelope::encrypt_secrets(&secrets, &dek)?;
    write_atomic(&data_dir.join(SECRETS_DAT_FILENAME), &encrypted)?;
    Ok(())
}

/// Ponto de entrada usado por `AppConfig::save()`/`save_merged()`: tenta proteger os
/// segredos e devolve uma cópia sem eles pra gravar em `config.json`. Se a proteção falhar
/// por qualquer motivo, devolve uma cópia SEM tirar os segredos — perder a gravação de
/// `secrets.dat` não pode significar perder o dado (fica em texto puro, mesmo
/// comportamento de hoje, em vez de desaparecer).
pub fn protect_for_disk(config: &AppConfig, data_dir: &Path, cache: &DekCache) -> AppConfig {
    match persist(config, data_dir, cache) {
        Ok(()) => strip_for_write(config),
        Err(e) => {
            // Sem como proteger, gravar em texto puro é melhor que perder a credencial,
            // mas não pode passar calado.
            crate::system::log_startup_failure("segredos_em_texto_puro", &e);
            config.clone()
        }
    }
}

/// Ponto de entrada usado por `AppConfig::load()`: preenche os campos de segredo em
/// `config` a partir de `secrets.dat`, se existir e puder ser decriptado. Nunca falha —
/// na pior hipótese os campos ficam em branco e `secrets_needs_unlock` é marcado.
pub fn inject(config: &mut AppConfig, data_dir: &Path, cache: &DekCache) {
    config.secrets_needs_unlock = false;

    let Ok(encrypted) = std::fs::read(data_dir.join(SECRETS_DAT_FILENAME)) else {
        return;
    };

    if let Some(secrets) = decrypt_with_self_heal(data_dir, cache, &encrypted) {
        apply(config, secrets);
        return;
    }

    // Formato anterior ao envelope (sem secrets.key): a migração para o formato novo
    // acontece em `migrate_if_needed`.
    if !data_dir.join(SECRETS_KEY_FILENAME).exists() {
        if let Some(secrets) = legacy::try_read(&encrypted) {
            apply(config, secrets);
            return;
        }
    }

    // Não deu pra decriptar com o DPAPI local (provavelmente máquina/usuário diferente).
    // Só vale marcar "precisa desbloqueio" se existir uma senha de recuperação configurada
    // — senão não há nada que o usuário possa digitar pra recuperar.
    if let Ok(bytes) = std::fs::read(data_dir.join(SECRETS_KEY_FILENAME)) {
        if let Ok(key_file) = KeyFile::from_bytes(&bytes) {
            if key_file.passphrase_wrapped.is_some() {
                config.secrets_needs_unlock = true;
            }
        }
    }
}

/// Chamado uma vez, na inicialização (`main.rs`), depois do primeiro `AppConfig::load()`
/// bem-sucedido. Se `config.json` ainda tem segredos em texto puro (versão anterior a essa
/// funcionalidade) e `secrets.dat` ainda não existe, migra. Protegido pelo mesmo lock
/// exclusivo do `config.json` (`config.lock`) para que TUI e daemon subindo juntos na
/// primeira execução pós-upgrade não migrem em duplicidade.
pub fn migrate_if_needed(config: &AppConfig, data_dir: &Path) -> Result<(), String> {
    let secrets_dat = data_dir.join(SECRETS_DAT_FILENAME);
    let is_legacy = read_legacy(data_dir).is_some();
    if (secrets_dat.exists() && !is_legacy) || collect(config).is_empty() {
        return Ok(());
    }

    let lock_path = data_dir.join("config.lock");
    let lock_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("Falha ao abrir lock de migração: {}", e))?;
    fs2::FileExt::lock_exclusive(&lock_file).map_err(|e| format!("Falha ao travar lock de migração: {}", e))?;

    // Outra instância pode ter migrado enquanto esperava o lock. Grava diretamente em
    // `data_dir` (em vez de delegar para `AppConfig::save()`, que sempre resolve o
    // caminho real via `get_data_dir()`) para que esta função permaneça testável com um
    // diretório temporário e não dependa do caminho de instalação global.
    // `config` já chega com os segredos do formato antigo aplicados por `inject`; `persist`
    // guarda a cópia `.legacy.bak` e regrava no formato novo.
    let result = if secrets_dat.exists() && read_legacy(data_dir).is_none() {
        Ok(())
    } else {
        (|| -> Result<(), String> {
            let cache = DekCache::new();
            persist(config, data_dir, &cache)?;
            let stripped = strip_for_write(config);
            let json = serde_json::to_string_pretty(&stripped).map_err(|e| e.to_string())?;
            write_atomic(&data_dir.join("config.json"), json.as_bytes())
        })()
    };

    let _ = fs2::FileExt::unlock(&lock_file);
    result
}

/// O que `garantir_acesso_do_servico` encontrou (e fez).
#[derive(Debug, PartialEq, Eq)]
pub enum AcessoDoServico {
    /// Nao ha `secrets.key`: nada protegido ainda, nada a fazer.
    SemSegredos,
    /// Quem roda ja abre a DEK e o outro lado tambem tem como chegar nela.
    JaPronto,
    /// Somos a conta do usuario e deixamos a ponte de maquina pronta para o daemon.
    PonteCriada,
    /// Somos a conta do daemon: pegamos a DEK pela ponte, guardamos um embrulho nosso e
    /// apagamos a ponte, que qualquer conta da maquina conseguiria abrir.
    ConvertidoParaOServico,
    /// Nenhum embrulho serviu — nem o nosso, nem a ponte.
    NaoFoiPossivel,
}

/// Faz o `secrets.key` servir às DUAS identidades: a do usuário (que usa a TUI) e a do
/// daemon (que roda como conta de serviço, sem ninguém logado).
///
/// Nunca deixa a ponte de máquina no arquivo mais tempo do que o necessário: ela é a única
/// camada que qualquer conta local abriria, e a pasta de dados é legível por `Users`.
///
/// Idempotente: chamada em toda inicialização, dos dois lados.
pub fn garantir_acesso_do_servico(data_dir: &Path) -> AcessoDoServico {
    let key_path = data_dir.join(SECRETS_KEY_FILENAME);
    if !key_path.exists() {
        return AcessoDoServico::SemSegredos;
    }

    // Mesma trava do `config.json`: TUI e daemon sobem juntos e os dois chamam isto.
    let lock_path = data_dir.join("config.lock");
    let lock_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path);
    let _guard = lock_file.as_ref().inspect(|f| {
        let _ = fs2::FileExt::lock_exclusive(*f);
    });

    let Some(mut key_file) = ler_key_file(data_dir) else {
        return AcessoDoServico::NaoFoiPossivel;
    };

    // Somos a conta dona do embrulho de usuario?
    if let Some(dek) = key_file.dpapi_wrapped.as_ref().and_then(|w| envelope::unwrap_with_dpapi(w).ok()) {
        // Fora do Windows o daemon roda com a mesma conta: o embrulho do usuário já serve.
        if cfg!(not(windows)) || key_file.dpapi_service_wrapped.is_some() || key_file.dpapi_machine_wrapped.is_some() {
            return AcessoDoServico::JaPronto;
        }
        match envelope::wrap_with_dpapi_machine(&dek) {
            Ok(ponte) => {
                key_file.dpapi_machine_wrapped = Some(ponte);
                match write_atomic(&key_path, &key_file.to_bytes()) {
                    Ok(()) => AcessoDoServico::PonteCriada,
                    Err(_) => AcessoDoServico::NaoFoiPossivel,
                }
            }
            Err(_) => AcessoDoServico::NaoFoiPossivel,
        }
    } else if key_file
        .dpapi_service_wrapped
        .as_ref()
        .and_then(|w| envelope::unwrap_with_dpapi(w).ok())
        .is_some()
    {
        // Ja somos o servico e ja temos o nosso embrulho.
        AcessoDoServico::JaPronto
    } else if let Some(dek) = key_file
        .dpapi_machine_wrapped
        .as_ref()
        .and_then(|w| envelope::unwrap_with_dpapi(w).ok())
    {
        // Primeira subida com a identidade nova: troca a ponte pelo embrulho proprio.
        match envelope::wrap_with_dpapi(&dek) {
            Ok(meu) => {
                key_file.dpapi_service_wrapped = Some(meu);
                key_file.dpapi_machine_wrapped = None;
                match write_atomic(&key_path, &key_file.to_bytes()) {
                    Ok(()) => AcessoDoServico::ConvertidoParaOServico,
                    Err(_) => AcessoDoServico::NaoFoiPossivel,
                }
            }
            Err(_) => AcessoDoServico::NaoFoiPossivel,
        }
    } else {
        AcessoDoServico::NaoFoiPossivel
    }
}

/// Os segredos protegidos estao acessiveis para quem esta rodando agora?
///
/// `false` com `secrets.dat` no disco significa backup sem a chave de criptografia e sem
/// as credenciais de nuvem — o daemon prefere nao rodar a rodar assim.
pub fn segredos_acessiveis(data_dir: &Path, cache: &DekCache) -> bool {
    let encrypted = match std::fs::read(data_dir.join(SECRETS_DAT_FILENAME)) {
        Ok(data) => data,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    // Opening the key is not enough: it may not be the one that encrypted secrets.dat.
    if decrypt_with_self_heal(data_dir, cache, &encrypted).is_some() {
        return true;
    }
    // Formato anterior ao envelope: o proprio secrets.dat e um blob DPAPI.
    read_legacy(data_dir).is_some()
}

/// Digita a senha de recuperação pra destravar os segredos numa máquina/instalação nova
/// (onde o wrap DPAPI local não bate). Em caso de sucesso, re-envolve a DEK com o DPAPI da
/// máquina atual, pra que as próximas leituras voltem a ser silenciosas.
pub fn unlock_with_passphrase(
    config: &mut AppConfig,
    data_dir: &Path,
    cache: &DekCache,
    passphrase: &str,
) -> Result<(), String> {
    let key_path = data_dir.join(SECRETS_KEY_FILENAME);
    let bytes = std::fs::read(&key_path).map_err(|e| format!("Não foi possível ler o arquivo de chave: {}", e))?;
    let mut key_file = KeyFile::from_bytes(&bytes)?;
    let salt = key_file.passphrase_salt.ok_or_else(|| "Nenhuma senha de recuperação configurada".to_string())?;
    let wrapped = key_file
        .passphrase_wrapped
        .clone()
        .ok_or_else(|| "Nenhuma senha de recuperação configurada".to_string())?;
    let dek = envelope::unwrap_with_passphrase(&wrapped, passphrase, &salt)?;

    let secrets_bytes = std::fs::read(data_dir.join(SECRETS_DAT_FILENAME))
        .map_err(|e| format!("Não foi possível ler secrets.dat: {}", e))?;
    // Erro aqui (tag AEAD não bate) normalmente significa senha errada.
    let secrets = envelope::decrypt_secrets(&secrets_bytes, &dek)?;

    if let Ok(dpapi_wrapped) = envelope::wrap_with_dpapi(&dek) {
        key_file.dpapi_wrapped = Some(dpapi_wrapped);
        // The service wrap may come from another PC, where only that PC's SYSTEM opens it.
        // Leave the machine bridge again, and the daemon wraps the key for itself.
        key_file.dpapi_machine_wrapped = envelope::wrap_with_dpapi_machine(&dek).ok();
        key_file.dpapi_service_wrapped = None;
        let _ = write_atomic(&key_path, &key_file.to_bytes());
    }

    cache.set(dek);
    apply(config, secrets);
    config.secrets_needs_unlock = false;
    Ok(())
}

/// Define (ou troca) a senha de recuperação. Sempre gera uma DEK **nova** e re-criptografa
/// `secrets.dat` com ela — uma cópia antiga de `secrets.key`/`secrets.dat` junto com a
/// senha antiga param de funcionar de verdade depois disso, não é só "a senha nova passa a
/// valer".
pub fn set_recovery_passphrase(
    config: &AppConfig,
    data_dir: &Path,
    cache: &DekCache,
    new_passphrase: &str,
) -> Result<(), String> {
    let secrets = collect(config);
    let new_dek = envelope::generate_dek();

    let dpapi_wrapped = envelope::wrap_with_dpapi(&new_dek)?;
    let salt = envelope::generate_salt();
    let passphrase_wrapped = envelope::wrap_with_passphrase(&new_dek, new_passphrase, &salt)?;
    let key_file = KeyFile {
        dpapi_wrapped: Some(dpapi_wrapped),
        passphrase_salt: Some(salt),
        passphrase_wrapped: Some(passphrase_wrapped),
        // DEK nova: o embrulho que o daemon tinha nao abre mais nada. A ponte volta, e
        // ele se re-embrulha sozinho na proxima vez que subir.
        dpapi_machine_wrapped: envelope::wrap_with_dpapi_machine(&new_dek).ok(),
        dpapi_service_wrapped: None,
    };

    write_atomic(&data_dir.join(SECRETS_KEY_FILENAME), &key_file.to_bytes())?;
    let encrypted = envelope::encrypt_secrets(&secrets, &new_dek)?;
    write_atomic(&data_dir.join(SECRETS_DAT_FILENAME), &encrypted)?;

    cache.set(new_dek);
    Ok(())
}

/// Remove a camada de senha de recuperação — a DEK continua a mesma, só o wrap por senha
/// desaparece de `secrets.key` (o wrap DPAPI continua protegendo normalmente).
pub fn remove_recovery_passphrase(data_dir: &Path) -> Result<(), String> {
    let key_path = data_dir.join(SECRETS_KEY_FILENAME);
    let bytes = std::fs::read(&key_path).map_err(|e| e.to_string())?;
    let mut key_file = KeyFile::from_bytes(&bytes)?;
    key_file.passphrase_salt = None;
    key_file.passphrase_wrapped = None;
    write_atomic(&key_path, &key_file.to_bytes())
}

pub fn has_recovery_passphrase(data_dir: &Path) -> bool {
    std::fs::read(data_dir.join(SECRETS_KEY_FILENAME))
        .ok()
        .and_then(|b| KeyFile::from_bytes(&b).ok())
        .map(|k| k.passphrase_wrapped.is_some())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AppConfig, BackupFormat, BackupMode, CloudProfile, CloudProvider, CloudSettings,
        GFSConfig, JobCloudOption, JobConfig, JobVssOption, RetentionMode, ScheduleMode,
        UploadMode,
    };

    pub(super) fn make_global_settings() -> crate::models::GlobalSettings {
        let json = r#"{
            "destination": "C:\\dest",
            "interval_seconds": 3600,
            "retention_limit": 3,
            "run_delayed_backups": false
        }"#;
        serde_json::from_str(json).unwrap()
    }

    fn make_job(id: &str) -> JobConfig {
        JobConfig {
            job_id: id.to_string(),
            name: "Job".to_string(),
            source_path: String::new(),
            destination_path: String::new(),
            backup_format: BackupFormat::Folder,
            backup_mode: BackupMode::Full,
            retention_limit: 3,
            interval_seconds: 3600,
            is_enabled: true,
            enable_notifications: false,
            use_global_interval: false,
            use_global_destination: false,
            use_global_limit: true,
            use_global_cloud_folder: true,
            cloud_folder_name: String::new(),
            cloud_option: JobCloudOption::None,
            use_global_upload_mode: true,
            upload_mode: UploadMode::StagingLocal,
            vss_option: JobVssOption::Global,
            use_global_encryption: false,
            encryption_key: String::new(),
            retention_mode: RetentionMode::Simple,
            gfs_config: GFSConfig::default(),
            use_global_compression: true,
            enable_compression: false,
            last_backup_time: None,
            next_backup_time: None,
            schedule_mode: ScheduleMode::Interval,
            cron_expression: String::new(),
            exclude_rules: String::new(),
            last_verify_time: None,
        }
    }

    pub(super) fn make_config_with_secrets() -> AppConfig {
        let mut job = make_job("job1");
        job.encryption_key = "chave-do-job".to_string();

        let mut global_settings = make_global_settings();
        global_settings.encryption_key = "chave-global".to_string();
        global_settings.notifications.webhook_url = "https://example.invalid/hook".to_string();
        global_settings.notifications.telegram_bot_token = "telegram-token".to_string();

        AppConfig {
            global_settings,
            cloud_profiles: vec![CloudProfile {
                id: "cloud1".to_string(),
                name: "Perfil".to_string(),
                settings: CloudSettings {
                    enabled: true,
                    provider: CloudProvider::S3,
                    bucket: String::new(),
                    region: String::new(),
                    endpoint: String::new(),
                    host: String::new(),
                    port: 0,
                    access_key: "access".to_string(),
                    secret_key: "secret".to_string(),
                    refresh_token: "refresh".to_string(),
                },
            }],
            jobs: vec![job],
            secrets_needs_unlock: false,
        }
    }

    #[test]
    fn strip_for_write_clears_all_secret_fields_but_keeps_the_rest() {
        let config = make_config_with_secrets();
        let stripped = strip_for_write(&config);

        assert!(stripped.global_settings.encryption_key.is_empty());
        assert!(stripped.global_settings.notifications.webhook_url.is_empty());
        assert!(stripped.global_settings.notifications.telegram_bot_token.is_empty());
        assert!(stripped.jobs[0].encryption_key.is_empty());
        assert!(stripped.cloud_profiles[0].settings.access_key.is_empty());
        assert!(stripped.cloud_profiles[0].settings.secret_key.is_empty());
        assert!(stripped.cloud_profiles[0].settings.refresh_token.is_empty());

        // Campos não-secretos preservados.
        assert_eq!(stripped.jobs[0].job_id, "job1");
        assert_eq!(stripped.cloud_profiles[0].id, "cloud1");
    }

    #[test]
    fn persist_then_inject_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();
        let cache = DekCache::new();

        persist(&config, dir.path(), &cache).unwrap();
        assert!(dir.path().join(SECRETS_DAT_FILENAME).exists());
        assert!(dir.path().join(SECRETS_KEY_FILENAME).exists());

        let mut blank = strip_for_write(&config);
        let cache2 = DekCache::new(); // processo "novo" não reaproveita o cache
        inject(&mut blank, dir.path(), &cache2);

        assert_eq!(blank.global_settings.encryption_key, "chave-global");
        assert_eq!(blank.jobs[0].encryption_key, "chave-do-job");
        assert_eq!(blank.cloud_profiles[0].settings.access_key, "access");
        assert_eq!(blank.cloud_profiles[0].settings.secret_key, "secret");
        assert_eq!(blank.global_settings.notifications.telegram_bot_token, "telegram-token");
        assert!(!blank.secrets_needs_unlock);
    }

    #[test]
    fn persist_with_no_secrets_creates_no_files() {
        let dir = tempfile::tempdir().unwrap();
        let config = AppConfig { global_settings: super::tests::make_global_settings(), cloud_profiles: vec![], jobs: vec![], secrets_needs_unlock: false };
        let cache = DekCache::new();

        persist(&config, dir.path(), &cache).unwrap();
        assert!(!dir.path().join(SECRETS_DAT_FILENAME).exists());
        assert!(!dir.path().join(SECRETS_KEY_FILENAME).exists());
    }

    #[test]
    fn inject_with_no_secrets_dat_leaves_config_blank_and_does_not_need_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = AppConfig { global_settings: super::tests::make_global_settings(), cloud_profiles: vec![], jobs: vec![], secrets_needs_unlock: false };
        inject(&mut config, dir.path(), &DekCache::new());
        assert!(!config.secrets_needs_unlock);
        assert!(config.global_settings.encryption_key.is_empty());
    }

    #[test]
    fn corrupted_secrets_key_never_panics_and_leaves_config_blank() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SECRETS_DAT_FILENAME), b"nao e um blob BENC valido").unwrap();
        std::fs::write(dir.path().join(SECRETS_KEY_FILENAME), b"nao e um secrets.key valido").unwrap();

        let mut config = AppConfig { global_settings: super::tests::make_global_settings(), cloud_profiles: vec![], jobs: vec![], secrets_needs_unlock: false };
        inject(&mut config, dir.path(), &DekCache::new());

        assert!(config.global_settings.encryption_key.is_empty());
        assert!(!config.secrets_needs_unlock); // sem wrap de senha válido, não há o que desbloquear
    }

    #[test]
    fn rotation_regenerates_dek_and_invalidates_old_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();
        let cache = DekCache::new();

        set_recovery_passphrase(&config, dir.path(), &cache, "senha-A").unwrap();
        let key_bytes_a = std::fs::read(dir.path().join(SECRETS_KEY_FILENAME)).unwrap();
        let dek_a = cache.get().unwrap();

        set_recovery_passphrase(&config, dir.path(), &cache, "senha-B").unwrap();
        let key_bytes_b = std::fs::read(dir.path().join(SECRETS_KEY_FILENAME)).unwrap();
        let dek_b = cache.get().unwrap();

        assert_ne!(dek_a, dek_b, "rotação deveria gerar uma DEK nova, não só reenvolver a antiga");
        assert_ne!(key_bytes_a, key_bytes_b);

        // A senha antiga não destrava mais nada útil.
        let mut config_a = strip_for_write(&config);
        let fresh_cache = DekCache::new();
        let result = unlock_with_passphrase(&mut config_a, dir.path(), &fresh_cache, "senha-A");
        assert!(result.is_err() || config_a.global_settings.encryption_key != "chave-global");

        // A senha nova destrava e recupera os valores corretos.
        let mut config_b = strip_for_write(&config);
        let fresh_cache_2 = DekCache::new();
        unlock_with_passphrase(&mut config_b, dir.path(), &fresh_cache_2, "senha-B").unwrap();
        assert_eq!(config_b.global_settings.encryption_key, "chave-global");
    }

    #[test]
    fn unlock_with_passphrase_rewraps_dpapi_for_current_machine() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();
        let cache = DekCache::new();
        set_recovery_passphrase(&config, dir.path(), &cache, "senha-recuperacao").unwrap();

        // Simula "máquina nova": cache vazio, e o wrap DPAPI supostamente não bate mais
        // (aqui, mesma máquina, mas o fluxo de unlock deve funcionar via senha mesmo assim).
        let mut blank = strip_for_write(&config);
        let fresh_cache = DekCache::new();
        unlock_with_passphrase(&mut blank, dir.path(), &fresh_cache, "senha-recuperacao").unwrap();
        assert_eq!(blank.global_settings.encryption_key, "chave-global");

        // Depois do unlock, uma leitura normal (via DPAPI, sem senha) volta a funcionar.
        let mut blank2 = strip_for_write(&config);
        let dpapi_only_cache = DekCache::new();
        inject(&mut blank2, dir.path(), &dpapi_only_cache);
        assert_eq!(blank2.global_settings.encryption_key, "chave-global");
        assert!(!blank2.secrets_needs_unlock);
    }

    #[test]
    fn unlock_with_wrong_passphrase_fails_and_does_not_corrupt_store() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();
        let cache = DekCache::new();
        set_recovery_passphrase(&config, dir.path(), &cache, "senha-certa").unwrap();

        let mut blank = strip_for_write(&config);
        let fresh_cache = DekCache::new();
        assert!(unlock_with_passphrase(&mut blank, dir.path(), &fresh_cache, "senha-errada").is_err());
        assert!(blank.global_settings.encryption_key.is_empty());

        // A store continua íntegra e destravável com a senha certa depois de uma tentativa errada.
        let mut blank2 = strip_for_write(&config);
        let fresh_cache_2 = DekCache::new();
        unlock_with_passphrase(&mut blank2, dir.path(), &fresh_cache_2, "senha-certa").unwrap();
        assert_eq!(blank2.global_settings.encryption_key, "chave-global");
    }

    #[test]
    fn remove_recovery_passphrase_keeps_dpapi_wrap_working() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();
        let cache = DekCache::new();
        set_recovery_passphrase(&config, dir.path(), &cache, "senha").unwrap();
        assert!(has_recovery_passphrase(dir.path()));

        remove_recovery_passphrase(dir.path()).unwrap();
        assert!(!has_recovery_passphrase(dir.path()));

        // DPAPI continua funcionando normalmente (mesma máquina/processo com cache).
        let mut blank = strip_for_write(&config);
        inject(&mut blank, dir.path(), &cache);
        assert_eq!(blank.global_settings.encryption_key, "chave-global");
    }

    #[test]
    fn cache_self_heals_after_external_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();
        let cache = DekCache::new();
        persist(&config, dir.path(), &cache).unwrap();

        // Simula outro processo rotacionando a senha (gera DEK nova, reescreve os arquivos)
        // enquanto este processo ainda tem a DEK antiga em cache.
        let stale_cache = DekCache::new();
        stale_cache.set(cache.get().unwrap());
        set_recovery_passphrase(&config, dir.path(), &cache, "nova-senha").unwrap();

        let mut blank = strip_for_write(&config);
        inject(&mut blank, dir.path(), &stale_cache);
        assert_eq!(blank.global_settings.encryption_key, "chave-global", "deveria se auto-recuperar via DPAPI mesmo com DEK obsoleta em cache");
    }

    #[test]
    fn migrate_if_needed_moves_plaintext_secrets_out_of_config_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let config = make_config_with_secrets();

        migrate_if_needed(&config, dir.path()).unwrap();

        assert!(dir.path().join(SECRETS_DAT_FILENAME).exists());
        assert!(dir.path().join(SECRETS_KEY_FILENAME).exists());

        let written = std::fs::read_to_string(dir.path().join("config.json")).unwrap();
        let on_disk: AppConfig = serde_json::from_str(&written).unwrap();
        assert!(on_disk.global_settings.encryption_key.is_empty(), "config.json não deveria mais ter o segredo em texto puro");
        assert!(on_disk.jobs[0].encryption_key.is_empty());

        // A migração recuperou os valores originais.
        let mut recovered = strip_for_write(&config);
        inject(&mut recovered, dir.path(), &DekCache::new());
        assert_eq!(recovered.global_settings.encryption_key, "chave-global");

        // Rodar de novo não deve fazer nada (secrets.dat já existe) nem sobrescrever nada.
        let secrets_dat_before = std::fs::read(dir.path().join(SECRETS_DAT_FILENAME)).unwrap();
        migrate_if_needed(&config, dir.path()).unwrap();
        let secrets_dat_after = std::fs::read(dir.path().join(SECRETS_DAT_FILENAME)).unwrap();
        assert_eq!(secrets_dat_before, secrets_dat_after);
    }

    #[test]
    fn migrate_if_needed_is_noop_when_no_secrets_present() {
        let dir = tempfile::tempdir().unwrap();
        let config = AppConfig { global_settings: super::tests::make_global_settings(), cloud_profiles: vec![], jobs: vec![], secrets_needs_unlock: false };
        migrate_if_needed(&config, dir.path()).unwrap();
        assert!(!dir.path().join(SECRETS_DAT_FILENAME).exists());
        assert!(!dir.path().join("config.json").exists());
    }

    #[test]
    fn has_recovery_passphrase_false_when_no_key_file_exists() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_recovery_passphrase(dir.path()));
    }
}

/// A ponte entre a conta do usuário e a conta do daemon: é o que faz o backup acontecer
/// sem ninguém logado. Usa o DPAPI de verdade desta máquina.
#[cfg(all(test, windows))]
mod testes_do_acesso_do_servico {
    use super::*;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// `secrets.key` como as versões anteriores gravavam: só o embrulho do usuário.
    fn key_file_so_do_usuario(d: &Path) -> [u8; 32] {
        let dek = envelope::generate_dek();
        let kf = KeyFile {
            dpapi_wrapped: Some(envelope::wrap_with_dpapi(&dek).unwrap()),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: None,
        };
        write_atomic(&d.join(SECRETS_KEY_FILENAME), &kf.to_bytes()).unwrap();
        dek
    }

    fn ler(d: &Path) -> KeyFile {
        ler_key_file(d).unwrap()
    }

    #[test]
    fn sem_secrets_key_nao_ha_o_que_fazer() {
        let d = dir();
        assert_eq!(garantir_acesso_do_servico(d.path()), AcessoDoServico::SemSegredos);
    }

    /// Instalação que vem de uma versão anterior: o usuário deixa a ponte pronta para o
    /// daemon, sem precisar digitar nada.
    #[test]
    fn o_usuario_deixa_a_ponte_pronta_para_o_daemon() {
        let d = dir();
        let dek = key_file_so_do_usuario(d.path());
        assert!(ler(d.path()).dpapi_machine_wrapped.is_none());

        assert_eq!(garantir_acesso_do_servico(d.path()), AcessoDoServico::PonteCriada);

        let kf = ler(d.path());
        let ponte = kf.dpapi_machine_wrapped.expect("a ponte tinha de ter sido criada");
        assert_eq!(envelope::unwrap_with_dpapi(&ponte).unwrap(), dek, "a ponte abre a MESMA DEK");
        assert!(kf.dpapi_wrapped.is_some(), "o embrulho do usuário não pode ser perdido");

        // Idempotente: chamada de novo não mexe em nada.
        assert_eq!(garantir_acesso_do_servico(d.path()), AcessoDoServico::JaPronto);
    }

    /// O daemon subindo com a identidade nova (SYSTEM): pega a DEK pela ponte, guarda um
    /// embrulho só dele e **apaga a ponte** — que qualquer conta da máquina abriria.
    #[test]
    fn o_servico_troca_a_ponte_por_um_embrulho_proprio() {
        let d = dir();
        let dek = envelope::generate_dek();
        // O embrulho "do usuário" aqui é lixo: é assim que o arquivo se parece para quem
        // roda com OUTRA conta — o DPAPI dele não abre o que a outra conta fechou.
        let kf = KeyFile {
            dpapi_wrapped: Some(b"blob de outra conta, nao abre aqui".to_vec()),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: Some(envelope::wrap_with_dpapi_machine(&dek).unwrap()),
            dpapi_service_wrapped: None,
        };
        write_atomic(&d.path().join(SECRETS_KEY_FILENAME), &kf.to_bytes()).unwrap();

        assert_eq!(
            garantir_acesso_do_servico(d.path()),
            AcessoDoServico::ConvertidoParaOServico
        );

        let depois = ler(d.path());
        assert!(
            depois.dpapi_machine_wrapped.is_none(),
            "a ponte tem de sumir: é a única camada que qualquer conta local abriria"
        );
        let meu = depois.dpapi_service_wrapped.expect("o serviço tinha de guardar o embrulho dele");
        assert_eq!(envelope::unwrap_with_dpapi(&meu).unwrap(), dek);
        assert!(depois.dpapi_wrapped.is_some(), "o embrulho da outra conta continua lá");

        // Na próxima subida não há mais nada a fazer.
        assert_eq!(garantir_acesso_do_servico(d.path()), AcessoDoServico::JaPronto);
    }

    /// Nenhum embrulho serve: nem o nosso, nem ponte. É o caso de disco copiado para
    /// outra máquina — e é quando a senha de recuperação entra.
    #[test]
    fn sem_nenhum_embrulho_que_sirva_nao_ha_o_que_fazer() {
        let d = dir();
        let kf = KeyFile {
            dpapi_wrapped: Some(b"lixo".to_vec()),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: None,
        };
        write_atomic(&d.path().join(SECRETS_KEY_FILENAME), &kf.to_bytes()).unwrap();
        assert_eq!(garantir_acesso_do_servico(d.path()), AcessoDoServico::NaoFoiPossivel);
    }

    /// Trocar a senha de recuperação gera uma DEK nova: o embrulho que o daemon tinha
    /// deixa de valer, então a ponte precisa voltar — senão o serviço ficaria de fora e
    /// os backups parariam na próxima vez que ele subisse.
    #[test]
    fn trocar_a_senha_devolve_a_ponte_e_descarta_o_embrulho_antigo_do_servico() {
        let d = dir();
        let dek_velha = envelope::generate_dek();
        let kf = KeyFile {
            dpapi_wrapped: Some(envelope::wrap_with_dpapi(&dek_velha).unwrap()),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: Some(envelope::wrap_with_dpapi(&dek_velha).unwrap()),
        };
        write_atomic(&d.path().join(SECRETS_KEY_FILENAME), &kf.to_bytes()).unwrap();

        let mut config = crate::models::AppConfig {
            global_settings: super::tests::make_global_settings(),
            cloud_profiles: vec![],
            jobs: vec![],
            secrets_needs_unlock: false,
        };
        config.global_settings.encryption_key = "chave-do-usuario".to_string();
        set_recovery_passphrase(&config, d.path(), &DekCache::new(), "senha-nova").unwrap();

        let depois = ler(d.path());
        assert!(depois.dpapi_machine_wrapped.is_some(), "a ponte tem de voltar");
        assert!(
            depois.dpapi_service_wrapped.is_none(),
            "o embrulho antigo do serviço abre uma DEK que não existe mais; deixá-lo só confundiria"
        );
    }

    /// secrets.key copied from another PC: its service wrap opens nothing here.
    #[test]
    fn unlocking_replaces_the_service_wrap_of_the_other_pc() {
        let d = dir();
        let mut config = super::tests::make_config_with_secrets();
        set_recovery_passphrase(&config, d.path(), &DekCache::new(), "senha").unwrap();
        let mut kf = ler(d.path());
        kf.dpapi_wrapped = Some(b"other pc".to_vec());
        kf.dpapi_service_wrapped = Some(b"other pc".to_vec());
        kf.dpapi_machine_wrapped = None;
        write_atomic(&d.path().join(SECRETS_KEY_FILENAME), &kf.to_bytes()).unwrap();

        unlock_with_passphrase(&mut config, d.path(), &DekCache::new(), "senha").unwrap();

        let kf = ler(d.path());
        assert!(kf.dpapi_service_wrapped.is_none());
        assert!(kf.dpapi_machine_wrapped.is_some(), "without the bridge, SYSTEM can never open the secrets");
    }

    /// The key opens but is not the one that encrypted secrets.dat: running now would write
    /// unencrypted backups.
    #[test]
    fn secrets_encrypted_with_another_key_are_not_accessible() {
        let d = dir();
        key_file_so_do_usuario(d.path());
        let secrets = collect(&super::tests::make_config_with_secrets());
        let encrypted = envelope::encrypt_secrets(&secrets, &envelope::generate_dek()).unwrap();
        write_atomic(&d.path().join(SECRETS_DAT_FILENAME), &encrypted).unwrap();
        assert!(!segredos_acessiveis(d.path(), &DekCache::new()));
    }

    #[test]
    fn segredos_acessiveis_diz_a_verdade_nos_dois_casos() {
        let d = dir();
        assert!(
            segredos_acessiveis(d.path(), &DekCache::new()),
            "sem secrets.dat não há segredo nenhum para abrir"
        );

        let kf = KeyFile {
            dpapi_wrapped: Some(b"lixo".to_vec()),
            passphrase_salt: None,
            passphrase_wrapped: None,
            dpapi_machine_wrapped: None,
            dpapi_service_wrapped: None,
        };
        write_atomic(&d.path().join(SECRETS_KEY_FILENAME), &kf.to_bytes()).unwrap();
        write_atomic(&d.path().join(SECRETS_DAT_FILENAME), b"dados criptografados").unwrap();
        assert!(
            !segredos_acessiveis(d.path(), &DekCache::new()),
            "com segredos no disco e nenhuma chave que os abra, o daemon não pode rodar"
        );
    }
}
