use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};

use super::cloud::CloudProfile;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    pub global_settings: GlobalSettings,
    #[serde(default)]
    pub cloud_profiles: Vec<CloudProfile>,
    pub jobs: Vec<JobConfig>,
    /// Não persistido — calculado a cada `load()`. `true` quando existe uma senha de
    /// recuperação de segredos configurada mas a DEK local (via DPAPI) não pôde ser
    /// resolvida (ex: instalação nova/outra máquina). A TUI usa isso pra decidir se
    /// mostra o popup de desbloqueio.
    #[serde(skip, default)]
    pub secrets_needs_unlock: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum NotificationProvider {
    #[default]
    None,
    Webhook,
    Telegram,
}

impl NotificationProvider {
    pub fn display(&self) -> &'static str {
        match self {
            NotificationProvider::None => "Nenhum",
            NotificationProvider::Webhook => "Webhook (Discord/Slack/n8n)",
            NotificationProvider::Telegram => "Telegram",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            NotificationProvider::None => NotificationProvider::Webhook,
            NotificationProvider::Webhook => NotificationProvider::Telegram,
            NotificationProvider::Telegram => NotificationProvider::None,
        }
    }
    pub fn prev(&self) -> Self {
        match self {
            NotificationProvider::None => NotificationProvider::Telegram,
            NotificationProvider::Webhook => NotificationProvider::None,
            NotificationProvider::Telegram => NotificationProvider::Webhook,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct NotificationSettings {
    pub provider: NotificationProvider,
    pub on_success: bool,
    pub on_error: bool,
    pub webhook_url: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GlobalSettings {
    pub destination: String,
    pub interval_seconds: u64,
    pub retention_limit: u32,
    pub run_delayed_backups: bool,
    #[serde(default)]
    pub language: crate::i18n::Language,
    #[serde(default = "default_timezone")]
    pub timezone: String,
    #[serde(default)]
    pub global_cloud_profile: Option<String>,
    #[serde(default = "default_ipc_port")]
    pub ipc_port: u16,
    #[serde(default)]
    pub use_vss: bool,
    #[serde(default)]
    pub encryption_key: String,
    #[serde(default)]
    pub enable_compression: bool,
    #[serde(default)]
    pub notifications: NotificationSettings,
    #[serde(default)]
    pub verify_interval_hours: u32,
    #[serde(default)]
    pub retention_mode: RetentionMode,
    #[serde(default)]
    pub gfs_config: GFSConfig,
    #[serde(default)]
    pub last_seen_version: String,
    #[serde(default)]
    pub debug_log: bool,
    /// Ao abrir a TUI, consultar o GitHub por versão nova (só avisa, não instala).
    #[serde(default = "default_true")]
    pub check_updates: bool,
    #[serde(default = "default_cloud_folder_name")]
    pub cloud_folder_name: String,
    #[serde(default)]
    pub upload_mode: UploadMode,
    #[serde(default = "default_max_concurrent_backups")]
    pub max_concurrent_backups: usize,
    /// Backups rodam no modo "segundo plano" do Windows (CPU, disco e memória com
    /// prioridade mínima), para não atrapalhar jogos e outros programas.
    #[serde(default = "default_low_priority_backups")]
    pub low_priority_backups: bool,
}

fn default_low_priority_backups() -> bool { true }

fn default_max_concurrent_backups() -> usize {
    3
}

fn default_ipc_port() -> u16 {
    51423
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
pub enum UploadMode {
    #[default]
    StagingLocal,
    DirectToCloud,
}

impl UploadMode {
    pub fn display(&self, lang: &crate::i18n::Language) -> &'static str {
        match (self, lang) {
            (UploadMode::StagingLocal, crate::i18n::Language::PtBr) => "Staging Local (Seguro)",
            (UploadMode::StagingLocal, crate::i18n::Language::En) => "Local Staging (Safe)",
            (UploadMode::DirectToCloud, crate::i18n::Language::PtBr) => "Direto para Nuvem (Rápido)",
            (UploadMode::DirectToCloud, crate::i18n::Language::En) => "Direct to Cloud (Fast)",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            UploadMode::StagingLocal => UploadMode::DirectToCloud,
            UploadMode::DirectToCloud => UploadMode::StagingLocal,
        }
    }
    pub fn prev(&self) -> Self {
        self.next()
    }
}

fn default_true() -> bool { true }

fn default_cloud_folder_name() -> String {
    "BahckupManager".to_string()
}


fn default_timezone() -> String {
    "Local".to_string()
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
pub enum RetentionMode {
    #[default]
    Simple,
    #[allow(clippy::upper_case_acronyms)]
    GFS,
}

impl RetentionMode {
    // M: antes exibido via format!("{:?}", ...) — nunca traduzia para EN, ao contrário
    // de todos os outros enums do projeto, que já têm .display(&Language).
    pub fn display(&self, lang: &crate::i18n::Language) -> &'static str {
        match (self, lang) {
            (RetentionMode::Simple, crate::i18n::Language::PtBr) => "Simples",
            (RetentionMode::Simple, crate::i18n::Language::En) => "Simple",
            (RetentionMode::GFS, _) => "GFS",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            RetentionMode::Simple => RetentionMode::GFS,
            RetentionMode::GFS => RetentionMode::Simple,
        }
    }
    pub fn prev(&self) -> Self {
        self.next()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GFSConfig {
    pub keep_daily: u32,
    pub keep_weekly: u32,
    pub keep_monthly: u32,
}

impl Default for GFSConfig {
    fn default() -> Self {
        Self {
            keep_daily: 7,
            keep_weekly: 4,
            keep_monthly: 12,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum JobCloudOption {
    #[default]
    Global,
    None,
    Profile(String),
}

impl JobCloudOption {
    pub fn next(&self, profiles: &[CloudProfile]) -> Self {
        match self {
            JobCloudOption::Global => JobCloudOption::None,
            JobCloudOption::None => {
                if let Some(first) = profiles.first() {
                    JobCloudOption::Profile(first.id.clone())
                } else {
                    JobCloudOption::Global
                }
            }
            JobCloudOption::Profile(current_id) => {
                let pos = profiles.iter().position(|p| p.id == *current_id);
                if let Some(idx) = pos {
                    if idx + 1 < profiles.len() {
                        JobCloudOption::Profile(profiles[idx + 1].id.clone())
                    } else {
                        JobCloudOption::Global
                    }
                } else {
                    JobCloudOption::Global
                }
            }
        }
    }
    pub fn prev(&self, profiles: &[CloudProfile]) -> Self {
        match self {
            JobCloudOption::Global => {
                if let Some(last) = profiles.last() {
                    JobCloudOption::Profile(last.id.clone())
                } else {
                    JobCloudOption::None
                }
            }
            JobCloudOption::None => JobCloudOption::Global,
            JobCloudOption::Profile(current_id) => {
                let pos = profiles.iter().position(|p| p.id == *current_id);
                if let Some(idx) = pos {
                    if idx > 0 {
                        JobCloudOption::Profile(profiles[idx - 1].id.clone())
                    } else {
                        JobCloudOption::None
                    }
                } else {
                    JobCloudOption::None
                }
            }
        }
    }

    pub fn display(&self, global_cloud_profile: &Option<String>, profiles: &[CloudProfile]) -> String {
        match self {
            JobCloudOption::Global => {
                if let Some(id) = global_cloud_profile {
                    if let Some(profile) = profiles.iter().find(|p| p.id == *id) {
                        return format!("Global (Perfil: {})", profile.name);
                    }
                }
                "Global (Nenhum)".to_string()
            }
            JobCloudOption::None => "Nenhum".to_string(),
            JobCloudOption::Profile(id) => {
                if let Some(profile) = profiles.iter().find(|p| p.id == *id) {
                    format!("Perfil: {}", profile.name)
                } else {
                    "Perfil (Não encontrado)".to_string()
                }
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum JobVssOption {
    #[default]
    Global,
    Enabled,
    Disabled,
}

impl JobVssOption {
    pub fn next(&self) -> Self {
        match self {
            JobVssOption::Global => JobVssOption::Enabled,
            JobVssOption::Enabled => JobVssOption::Disabled,
            JobVssOption::Disabled => JobVssOption::Global,
        }
    }
    pub fn prev(&self) -> Self {
        match self {
            JobVssOption::Global => JobVssOption::Disabled,
            JobVssOption::Enabled => JobVssOption::Global,
            JobVssOption::Disabled => JobVssOption::Enabled,
        }
    }

    pub fn display(&self, global_vss: bool, locale: &crate::i18n::Locale) -> String {
        match self {
            JobVssOption::Global => {
                let status = if global_vss { locale.yes } else { locale.no };
                format!("Global ({})", status)
            }
            JobVssOption::Enabled => locale.yes.to_string(),
            JobVssOption::Disabled => locale.no.to_string(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum BackupFormat {
    Folder,
    Zip,
}

impl BackupFormat {
    pub fn next(&self) -> Self {
        match self {
            BackupFormat::Folder => BackupFormat::Zip,
            BackupFormat::Zip => BackupFormat::Folder,
        }
    }
    pub fn prev(&self) -> Self {
        self.next()
    }
    pub fn display(&self, lang: &crate::i18n::Language) -> &'static str {
        match (self, lang) {
            (BackupFormat::Folder, crate::i18n::Language::PtBr) => "Pasta",
            (BackupFormat::Folder, crate::i18n::Language::En) => "Folder",
            (BackupFormat::Zip, _) => "Zip",
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub enum BackupMode {
    Full,
    #[default]
    IncrementalFile,
    DeduplicatedBlock,
    SmartFull,
}

impl BackupMode {
    pub fn display(&self, lang: &crate::i18n::Language) -> &'static str {
        match (self, lang) {
            (BackupMode::Full, crate::i18n::Language::PtBr) => "Completo",
            (BackupMode::Full, crate::i18n::Language::En) => "Full",
            (BackupMode::IncrementalFile, crate::i18n::Language::PtBr) => "Incremental",
            (BackupMode::IncrementalFile, crate::i18n::Language::En) => "Incremental",
            (BackupMode::DeduplicatedBlock, crate::i18n::Language::PtBr) => "Blocos",
            (BackupMode::DeduplicatedBlock, crate::i18n::Language::En) => "Blocks",
            (BackupMode::SmartFull, crate::i18n::Language::PtBr) => "Completo Inteligente",
            (BackupMode::SmartFull, crate::i18n::Language::En) => "Smart Full",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            BackupMode::Full => BackupMode::IncrementalFile,
            BackupMode::IncrementalFile => BackupMode::DeduplicatedBlock,
            BackupMode::DeduplicatedBlock => BackupMode::SmartFull,
            BackupMode::SmartFull => BackupMode::Full,
        }
    }
    pub fn prev(&self) -> Self {
        match self {
            BackupMode::Full => BackupMode::SmartFull,
            BackupMode::IncrementalFile => BackupMode::Full,
            BackupMode::DeduplicatedBlock => BackupMode::IncrementalFile,
            BackupMode::SmartFull => BackupMode::DeduplicatedBlock,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum ScheduleMode {
    #[default]
    Interval,
    Cron,
}

impl ScheduleMode {
    pub fn display(&self, lang: &crate::i18n::Language) -> &'static str {
        match (self, lang) {
            (ScheduleMode::Interval, crate::i18n::Language::PtBr) => "Intervalo (ex: 10s, 30m, 2h)",
            (ScheduleMode::Interval, crate::i18n::Language::En) => "Interval (e.g. 10s, 30m, 2h)",
            (ScheduleMode::Cron, crate::i18n::Language::PtBr) => "Expressão Cron",
            (ScheduleMode::Cron, crate::i18n::Language::En) => "Cron Expression",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            ScheduleMode::Interval => ScheduleMode::Cron,
            ScheduleMode::Cron => ScheduleMode::Interval,
        }
    }
    pub fn prev(&self) -> Self {
        self.next()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct JobConfig {
    pub job_id: String,
    pub name: String,
    pub source_path: String,
    pub destination_path: String,
    pub backup_format: BackupFormat,
    #[serde(default)]
    pub backup_mode: BackupMode,
    pub retention_limit: u32,
    pub interval_seconds: u64,
    pub is_enabled: bool,
    
    #[serde(default = "default_enable_notifications")]
    pub enable_notifications: bool,
    
    pub use_global_interval: bool,
    pub use_global_destination: bool,
    pub use_global_limit: bool,
    
    #[serde(default = "default_use_global_cloud_folder")]
    pub use_global_cloud_folder: bool,
    #[serde(default = "default_cloud_folder_name")]
    pub cloud_folder_name: String,
    #[serde(default)]
    pub cloud_option: JobCloudOption,
    #[serde(default = "default_use_global_upload_mode")]
    pub use_global_upload_mode: bool,
    #[serde(default)]
    pub upload_mode: UploadMode,
    #[serde(default)]
    pub vss_option: JobVssOption,
    
    #[serde(default = "default_use_global_encryption")]
    pub use_global_encryption: bool,
    #[serde(default)]
    pub encryption_key: String,

    #[serde(default)]
    pub retention_mode: RetentionMode,
    #[serde(default)]
    pub gfs_config: GFSConfig,

    #[serde(default = "default_use_global_compression")]
    pub use_global_compression: bool,
    #[serde(default)]
    pub enable_compression: bool,

    pub last_backup_time: Option<DateTime<Utc>>,
    pub next_backup_time: Option<DateTime<Utc>>,

    #[serde(default)]
    pub schedule_mode: ScheduleMode,
    #[serde(default)]
    pub cron_expression: String,
    #[serde(default)]
    pub exclude_rules: String,

    #[serde(default)]
    pub last_verify_time: Option<DateTime<Utc>>,
}

fn default_use_global_encryption() -> bool {
    true
}

fn default_use_global_compression() -> bool {
    true
}

fn default_enable_notifications() -> bool { true }
fn default_use_global_cloud_folder() -> bool { true }
fn default_use_global_upload_mode() -> bool { true }

/// Accepts the usual 5-field cron (`0 3 * * 1` = Mondays at 03:00) and the `cron` crate format
/// with seconds first. The crate counts weekdays from Sunday = 1 while the usual cron has
/// Sunday = 0 or 7, so in the 5-field form the weekday numbers become names.
pub fn parse_cron(expression: &str) -> Option<cron::Schedule> {
    use std::str::FromStr;
    let fields: Vec<&str> = expression.split_whitespace().collect();
    if fields.len() != 5 {
        return cron::Schedule::from_str(expression).ok();
    }
    const DAYS: [&str; 8] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    let day = |d: &str| d.parse::<usize>().ok().and_then(|n| DAYS.get(n).copied()).unwrap_or(d).to_string();
    let weekdays: Vec<String> = fields[4]
        .split(',')
        .map(|part| {
            let (range, step) = part.split_once('/').map_or((part, None), |(r, s)| (r, Some(s)));
            let range = range.split('-').map(day).collect::<Vec<_>>().join("-");
            step.map_or(range.clone(), |s| format!("{}/{}", range, s))
        })
        .collect();
    cron::Schedule::from_str(&format!("0 {} {}", fields[..4].join(" "), weekdays.join(","))).ok()
}

/// Accepted intervals between backups, in seconds: 10 s to 10 years.
pub const INTERVAL_RANGE: std::ops::RangeInclusive<u64> = 10..=3650 * 86400;

impl JobConfig {
    pub fn update_next_time(&mut self, base_time: chrono::DateTime<chrono::Utc>, global_interval: u64, global_tz: &str) {
        self.next_backup_time = match self.schedule_mode {
            ScheduleMode::Interval => {
                let interval = if self.use_global_interval { global_interval } else { self.interval_seconds };
                // Older versions accepted 0, which ran every second, and values that overflow.
                let interval = interval.clamp(*INTERVAL_RANGE.start(), *INTERVAL_RANGE.end());
                Some(base_time + chrono::Duration::seconds(interval as i64))
            }
            ScheduleMode::Cron => {
                // `after(base_time)`, nao `upcoming()`: o segundo parte sempre do relogio
                // do sistema e fazia o `base_time` recebido ser ignorado em silencio.
                parse_cron(&self.cron_expression)
                    .and_then(|schedule| {
                        if global_tz.eq_ignore_ascii_case("UTC") {
                            schedule.after(&base_time).next()
                        } else if let Ok(tz) = global_tz.parse::<chrono_tz::Tz>() {
                            schedule.after(&base_time.with_timezone(&tz)).next().map(|dt| dt.with_timezone(&chrono::Utc))
                        } else {
                            // "Local" e qualquer fuso que nao exista caem no fuso do sistema.
                            schedule.after(&base_time.with_timezone(&chrono::Local)).next().map(|dt| dt.with_timezone(&chrono::Utc))
                        }
                    })
            }
        };
    }
}

static SECRETS_CACHE: std::sync::OnceLock<crate::secrets::DekCache> = std::sync::OnceLock::new();

/// The process-wide key cache. Anything that changes the key must go through it: a throwaway
/// cache leaves the old key here, and the next save encrypts `secrets.dat` with it.
pub fn secrets_cache() -> &'static crate::secrets::DekCache {
    SECRETS_CACHE.get_or_init(crate::secrets::DekCache::new)
}

/// Trava cooperativa do `config.json`, liberada sozinha ao sair de escopo.
///
/// M: antes cada função de escrita abria o arquivo de trava, travava e lembrava de
/// destravar no fim — em quatro lugares, dois deles com caminhos de erro que saíam sem
/// destravar. Também permite segurar a trava por mais de uma operação, que é o que a
/// rotação da senha de recuperação precisa (ver `save_merged_locked`).
pub struct ConfigLock(std::fs::File);

impl Drop for ConfigLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

fn open_lock_file() -> std::io::Result<std::fs::File> {
    let config_path = AppConfig::get_config_path();
    let config_dir = config_path.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
    let _ = std::fs::create_dir_all(&config_dir);
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(config_dir.join("config.lock"))
}

/// Trava exclusiva (escrita). Espera se outro processo estiver escrevendo.
///
/// A espera é deliberadamente bloqueante, inclusive na thread de desenho da TUI: quem
/// segura esta trava faz só uma leitura e uma gravação pequenas (milissegundos), e
/// desistir por tempo significaria descartar em silêncio uma alteração do usuário — pior
/// do que um quadro perdido.
pub fn lock_config_exclusive() -> std::io::Result<ConfigLock> {
    let file = open_lock_file()?;
    fs2::FileExt::lock_exclusive(&file)?;
    Ok(ConfigLock(file))
}

/// Trava compartilhada (leitura). Vários leitores ao mesmo tempo, nenhum escritor.
fn lock_config_shared() -> std::io::Result<ConfigLock> {
    let file = open_lock_file()?;
    fs2::FileExt::lock_shared(&file)?;
    Ok(ConfigLock(file))
}

impl AppConfig {
    pub fn get_config_path() -> std::path::PathBuf {
        crate::system::get_data_dir().join("config.json")
    }

    /// Loads the config, writing `default` only on the first run. Any other failure (file in
    /// use, damaged, written by a newer version) is an error: saving the default over it would
    /// erase every job.
    pub fn load_or_create(default: impl FnOnce() -> Self) -> Result<Self, Box<dyn std::error::Error>> {
        if !matches!(Self::get_config_path().try_exists(), Ok(false)) {
            return Self::load();
        }
        let config = default();
        if let Err(e) = config.save() {
            eprintln!("Erro ao salvar configuração inicial: {}", e);
        }
        Ok(config)
    }

    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let path = Self::get_config_path();
        let config_dir = path.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();

        // H2: Lock cooperativo para leitura
        let _guard = lock_config_shared()?;

        if !path.exists() {
            return Err("Arquivo de configuração não existe".into());
        }
        let file_content = std::fs::read_to_string(&path)?;
        let mut config: AppConfig = serde_json::from_str(&file_content)?;
        // Preenche os campos de segredo a partir de secrets.dat/secrets.key — nunca
        // falha por causa disso (ver invariante documentada em secrets/mod.rs).
        crate::secrets::inject(&mut config, &config_dir, secrets_cache());
        Ok(config)
    }

    /// Grava o config mesclando com o disco. Pressupõe a trava já segurada.
    ///
    /// **O que é mesclado:** só os horários de agendamento dos jobs que existem nos dois
    /// lados (e o `last_seen_version`). Todo o resto — ajustes globais, perfis de nuvem e
    /// a própria lista de jobs — vem desta instância da TUI e substitui o que está em
    /// disco. Numa máquina com uma TUI e um daemon isso é suficiente, porque o daemon só
    /// escreve horários (ver `save_schedule_times`). **Com duas TUIs abertas ao mesmo
    /// tempo, a última a salvar vence** e um job criado na outra janela é perdido;
    /// resolver isso exige mesclar também os segredos (`secrets.dat` é regravado inteiro
    /// a partir desta cópia), então não é uma mudança local a este arquivo.
    /// `reschedule_job_ids`: os jobs cujo `next_backup_time` deve ir da memoria para o
    /// disco. Fora dessa lista o horario do disco vence, porque quem manda nele e o
    /// daemon — mas quando a TUI reagenda de proposito (retomar um job atrasado, trocar
    /// o intervalo no formulario) o horario novo era descartado aqui, em silencio, e o
    /// job continuava com o antigo.
    fn write_merged(&self, trigger_job_ids: &[String], reschedule_job_ids: &[String]) -> Result<(), Box<dyn std::error::Error>> {
        let config_path = Self::get_config_path();
        let config_dir = config_path.parent().unwrap_or(std::path::Path::new("."));

        let mut merged = self.clone();
        if let Ok(file_content) = std::fs::read_to_string(&config_path) {
            if let Ok(disk_config) = serde_json::from_str::<AppConfig>(&file_content) {
                if merged.global_settings.last_seen_version.is_empty() {
                    merged.global_settings.last_seen_version = disk_config.global_settings.last_seen_version.clone();
                }
                for mem_job in &mut merged.jobs {
                    if trigger_job_ids.contains(&mem_job.job_id) {
                        mem_job.next_backup_time = Some(chrono::Utc::now());
                    }
                    if let Some(disk_job) = disk_config.jobs.iter().find(|j| j.job_id == mem_job.job_id) {
                        mem_job.last_backup_time = disk_job.last_backup_time;
                        if !trigger_job_ids.contains(&mem_job.job_id)
                            && !reschedule_job_ids.contains(&mem_job.job_id)
                        {
                            mem_job.next_backup_time = disk_job.next_backup_time;
                        }
                        mem_job.last_verify_time = disk_job.last_verify_time;
                    }
                }
            }
        }

        let protected = crate::secrets::protect_for_disk(&merged, config_dir, secrets_cache());
        let json = serde_json::to_string_pretty(&protected)?;
        write_json_atomic(&config_path, config_dir, &json)?;
        Ok(())
    }

    pub fn save_and_trigger_jobs(&self, trigger_job_ids: &[String]) -> Result<(), Box<dyn std::error::Error>> {
        let _guard = lock_config_exclusive()?;
        self.write_merged(trigger_job_ids, &[])
    }

    /// Grava **apenas** os horários de agendamento dos `jobs` recebidos (o último de cada id
    /// vence), preservando todo o resto do
    /// que está em disco.
    ///
    /// É o que o daemon usa depois de disparar um backup. Antes ele chamava `save()`, que
    /// escreve o `AppConfig` inteiro a partir da memória: uma alteração que o usuário
    /// tivesse acabado de salvar na TUI, e que o daemon ainda não tivesse recarregado,
    /// era simplesmente sobrescrita — e, como o daemon depois registrava o horário do
    /// próprio arquivo, ele nunca mais percebia que havia perdido aquela alteração.
    pub fn save_schedule_times(jobs: &[JobConfig]) -> Result<(), Box<dyn std::error::Error>> {
        let config_path = Self::get_config_path();
        let config_dir = config_path.parent().unwrap_or(std::path::Path::new("."));

        let _guard = lock_config_exclusive()?;

        let file_content = std::fs::read_to_string(&config_path)?;
        let mut disk_config: AppConfig = serde_json::from_str(&file_content)?;

        for disk_job in &mut disk_config.jobs {
            if let Some(mem_job) = jobs.iter().rev().find(|j| j.job_id == disk_job.job_id) {
                disk_job.last_backup_time = mem_job.last_backup_time;
                disk_job.next_backup_time = mem_job.next_backup_time;
                disk_job.last_verify_time = mem_job.last_verify_time;
            }
        }

        // O que está em disco já está sem segredos; gravar direto evitaria passar por
        // `protect_for_disk` com campos vazios e apagar `secrets.dat` sem querer.
        let json = serde_json::to_string_pretty(&crate::secrets::strip_for_write(&disk_config))?;
        write_json_atomic(&config_path, config_dir, &json)?;
        Ok(())
    }

    pub fn save_merged(&self) -> Result<(), Box<dyn std::error::Error>> {
        let _guard = lock_config_exclusive()?;
        self.write_merged(&[], &[])
    }

    /// Como `save_merged`, mas leva para o disco o `next_backup_time` que esta na memoria
    /// para os jobs listados. E o que a TUI usa quando reagenda de proposito.
    pub fn save_and_reschedule_jobs(&self, job_ids: &[String]) -> Result<(), Box<dyn std::error::Error>> {
        let _guard = lock_config_exclusive()?;
        self.write_merged(&[], job_ids)
    }

    /// Igual a `save_merged`, mas para quem já está segurando a trava.
    ///
    /// H: a rotação da senha de recuperação grava `secrets.dat`/`secrets.key` e **depois**
    /// precisa tocar o `config.json` (é pelo mtime dele que o daemon e a TUI percebem que
    /// algo mudou). Fazendo as duas coisas sob a mesma trava, nenhum outro processo vê o
    /// par desencontrado — antes a troca de chave e o aviso de que ela mudou eram duas
    /// operações independentes.
    pub fn save_merged_locked(&self, _guard: &ConfigLock) -> Result<(), Box<dyn std::error::Error>> {
        self.write_merged(&[], &[])
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let config_path = Self::get_config_path();
        let config_dir = config_path.parent().unwrap_or(std::path::Path::new("."));

        // H2: Lock cooperativo exclusivo para escrita
        let _guard = lock_config_exclusive()?;

        let protected = crate::secrets::protect_for_disk(self, config_dir, secrets_cache());
        let json = serde_json::to_string_pretty(&protected)?;
        write_json_atomic(&config_path, config_dir, &json)?;
        Ok(())
    }
}

/// Grava via arquivo temporário + rename, para nunca deixar um `config.json` pela metade.
fn write_json_atomic(path: &std::path::Path, dir: &std::path::Path, json: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut temp_file = tempfile::NamedTempFile::new_in(dir)?;
    temp_file.write_all(json.as_bytes())?;
    temp_file.flush()?;
    temp_file.as_file_mut().sync_all()?;
    temp_file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

use zeroize::Zeroize;

impl Drop for GlobalSettings {
    fn drop(&mut self) {
        self.encryption_key.zeroize();
    }
}

impl Drop for JobConfig {
    fn drop(&mut self) {
        self.encryption_key.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_job() -> JobConfig {
        JobConfig {
            job_id: "job1".to_string(),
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
            use_global_encryption: true,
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

    /// Values saved by older versions: 0 ran every second and a huge one crashed the program.
    #[test]
    fn an_impossible_interval_is_brought_into_range() {
        let now = chrono::Utc::now();
        for (interval, expected) in [(0, *INTERVAL_RANGE.start()), (u64::MAX, *INTERVAL_RANGE.end()), (3600, 3600)] {
            let mut job = make_job();
            job.interval_seconds = interval;
            job.update_next_time(now, 60, "UTC");
            assert_eq!((job.next_backup_time.unwrap() - now).num_seconds() as u64, expected);
        }
    }

    #[test]
    fn low_priority_backups_defaults_to_true_for_old_configs() {
        // config.json de versões anteriores não tem a chave: a opção nasce ligada.
        let json = r#"{"destination":"D:\\b","interval_seconds":3600,"retention_limit":3,"run_delayed_backups":false}"#;
        let gs: GlobalSettings = serde_json::from_str(json).unwrap();
        assert!(gs.low_priority_backups);
    }

    #[test]
    fn retention_mode_display_translates_simple_but_not_gfs() {
        assert_eq!(RetentionMode::Simple.display(&crate::i18n::Language::PtBr), "Simples");
        assert_eq!(RetentionMode::Simple.display(&crate::i18n::Language::En), "Simple");
        assert_eq!(RetentionMode::GFS.display(&crate::i18n::Language::PtBr), "GFS");
    }

    // --- serde defaults: configs antigas em disco não têm os campos novos ---

    #[test]
    fn global_settings_missing_max_concurrent_backups_defaults_to_three() {
        let json = r#"{
            "destination": "C:\\dest",
            "interval_seconds": 3600,
            "retention_limit": 3,
            "run_delayed_backups": false
        }"#;
        let gs: GlobalSettings = serde_json::from_str(json).unwrap();
        assert_eq!(gs.max_concurrent_backups, 3);
    }

    #[test]
    fn global_settings_missing_ipc_port_defaults_correctly() {
        let json = r#"{
            "destination": "C:\\dest",
            "interval_seconds": 3600,
            "retention_limit": 3,
            "run_delayed_backups": false
        }"#;
        let gs: GlobalSettings = serde_json::from_str(json).unwrap();
        assert_eq!(gs.ipc_port, 51423);
        assert_eq!(gs.cloud_folder_name, "BahckupManager");
        assert_eq!(gs.timezone, "Local");
    }

    #[test]
    fn global_settings_explicit_max_concurrent_backups_is_respected() {
        let json = r#"{
            "destination": "C:\\dest",
            "interval_seconds": 3600,
            "retention_limit": 3,
            "run_delayed_backups": false,
            "max_concurrent_backups": 7
        }"#;
        let gs: GlobalSettings = serde_json::from_str(json).unwrap();
        assert_eq!(gs.max_concurrent_backups, 7);
    }

    // --- JobConfig::update_next_time ---

    #[test]
    fn update_next_time_interval_uses_job_seconds_when_not_global() {
        let mut job = make_job();
        job.use_global_interval = false;
        job.interval_seconds = 100;
        let base = chrono::Utc::now();

        job.update_next_time(base, 9999, "UTC");

        let next = job.next_backup_time.unwrap();
        assert_eq!((next - base).num_seconds(), 100);
    }

    #[test]
    fn update_next_time_interval_uses_global_seconds_when_global() {
        let mut job = make_job();
        job.use_global_interval = true;
        job.interval_seconds = 100;
        let base = chrono::Utc::now();

        job.update_next_time(base, 500, "UTC");

        let next = job.next_backup_time.unwrap();
        assert_eq!((next - base).num_seconds(), 500);
    }

    #[test]
    fn update_next_time_cron_computes_a_future_time() {
        let mut job = make_job();
        job.schedule_mode = ScheduleMode::Cron;
        job.cron_expression = "0 0 * * * *".to_string(); // a cada hora cheia
        let base = chrono::Utc::now();

        job.update_next_time(base, 9999, "UTC");

        assert!(job.next_backup_time.is_some());
        assert!(job.next_backup_time.unwrap() > base);
    }

    #[test]
    fn update_next_time_cron_parte_do_base_time_e_nao_do_relogio() {
        let mut job = make_job();
        job.schedule_mode = ScheduleMode::Cron;
        job.cron_expression = "0 0 * * * *".to_string(); // toda hora cheia
        // Data distante: se a conta usasse o relogio do sistema, o resultado seria hoje.
        let base = chrono::DateTime::parse_from_rfc3339("2030-01-01T10:30:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);

        job.update_next_time(base, 9999, "UTC");

        assert_eq!(
            job.next_backup_time.unwrap().to_rfc3339(),
            "2030-01-01T11:00:00+00:00"
        );
    }

    #[test]
    fn five_field_cron_follows_the_usual_format() {
        use chrono::{Datelike, TimeZone, Timelike, Weekday::*};
        let from = chrono::Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap(); // a Sunday
        let days = |expr: &str| -> Vec<chrono::Weekday> {
            parse_cron(expr).unwrap().after(&from).take(7).map(|t| {
                assert_eq!((t.hour(), t.minute(), t.second()), (3, 0, 0), "{}", expr);
                t.weekday()
            }).collect()
        };
        assert_eq!(days("0 3 * * *"), [Mon, Tue, Wed, Thu, Fri, Sat, Sun]);
        assert_eq!(days("0 3 * * 1-5"), [Mon, Tue, Wed, Thu, Fri, Mon, Tue]);
        assert_eq!(days("0 3 * * 0")[0], Sun);
        assert_eq!(days("0 3 * * 7")[0], Sun);
        assert_eq!(days("0 3 * * 1,3")[..3], [Mon, Wed, Mon]);
        assert_eq!(days("0 3 * * sat")[0], Sat);
        // With seconds, the numbers keep the crate's meaning: existing jobs do not change.
        assert_eq!(days("0 0 3 * * 2")[0], Mon);
        assert!(parse_cron("0 3 * *").is_none());
        assert!(parse_cron("0 3 * * 9").is_none());
    }

    #[test]
    fn update_next_time_invalid_cron_expression_yields_none() {
        let mut job = make_job();
        job.schedule_mode = ScheduleMode::Cron;
        job.cron_expression = "isso nao e um cron valido".to_string();
        let base = chrono::Utc::now();

        job.update_next_time(base, 9999, "UTC");

        assert!(job.next_backup_time.is_none());
    }
}
