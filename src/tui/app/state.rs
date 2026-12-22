use crate::models::{BackupFormat, CloudProvider, JobCloudOption, JobVssOption, UploadMode, RetentionMode};
use crate::backup::restore::{RestoreSnapshot};
use ratatui::widgets::TableState;

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    Dashboard,
    Logs,
    Settings,
    AddJob,
    EditJob(usize),
    ConfirmDelete(DeleteMode, u8),
    ConfirmDeleteLogs(LogDeleteMode),
    ConfirmDeleteCloudProfile(usize),
    Restore(usize),
    RestoreBrowser(usize),
    CloudProfiles,
    CloudProfileForm(Option<usize>),
    Warning,
    /// Popup de primeira tela: existe uma senha de recuperação configurada, mas a DEK
    /// local (DPAPI) não bateu — provavelmente instalação nova/outra máquina.
    UnlockSecrets,
    /// Fluxo de 2 passos (digitar + confirmar) para definir/trocar a senha de recuperação.
    SetRecoveryPassphrase,
    ConfirmRemoveRecoveryPassphrase,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DeleteMode {
    Single(usize),
    Multiple(Vec<usize>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogDeleteMode {
    Single(i64),
    Filtered(Vec<i64>),
    All,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SettingsField {
    Destination,
    Interval,
    Retention,
    MaxConcurrentBackups,
    DelayedBackups,
    StartWithWindows,
    Language,
    Timezone,
    GlobalCloudProfile,
    UseVss,
    LowPriority,
    EncryptionKey,
    EnableCompression,
    NotifProvider,
    NotifOnSuccess,
    NotifOnError,
    NotifWebhookUrl,
    NotifTelegramToken,
    NotifTelegramChatId,
    VerifyIntervalHours,
    SystemDataDir,
    IpcPort,
    RetentionMode,
    GFSDaily,
    GFSWeekly,
    GFSMonthly,
    DebugLog,
    CheckUpdates,
    CloudFolderName,
    UploadMode,
    RecoveryPassphrase,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobField {
    Name,
    SourcePath,
    DestinationPath,
    Format,
    Mode,
    Retention,
    ScheduleMode,
    Interval,
    CronExpression,
    ExcludeRules,
    EnableNotifications,
    SendToCloud,
    EncryptionKey,
    UseVss,
    RetentionMode,
    GFSDaily,
    GFSWeekly,
    GFSMonthly,
    CloudFolderName,
    UploadMode,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloudProfileField {
    Name,
    Provider,
    Bucket,
    Region,
    Endpoint,
    Host,
    Port,
    AccessKey,
    SecretKey,
    RefreshToken,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RestoreField {
    SnapshotSelection,
    RestorePath,
    Password,
    Confirm,
}

#[derive(Debug, Clone)]
pub struct BrowserEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub relative_path: String,
}

#[derive(Default)]
pub struct BrowserState {
    pub snapshot: Option<String>,
    pub entries: Vec<BrowserEntry>,
    pub path: String,
    pub selected: std::collections::HashSet<String>,
    pub table_state: TableState,
    pub job_idx: usize,
}

#[derive(Default)]
pub struct JobFormState {
    pub field: usize,
    pub input: String,
    pub editing: bool,
    pub data: JobFormData,
}

#[derive(Default)]
pub struct SettingsState {
    pub field: usize,
    pub input: String,
    pub editing: bool,
}

#[derive(Default)]
pub struct UnlockSecretsState {
    pub input: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct SetPassphraseState {
    /// 0 = primeira digitação, 1 = confirmação (precisa bater com `first_entry`).
    pub step: u8,
    pub first_entry: String,
    pub input: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct RestoreState {
    pub snapshots: Vec<RestoreSnapshot>,
    pub selected_snapshot: usize,
    /// Complete copies of the job, when it is Incremental (`FileCatalog::fulls`).
    pub fulls: Option<Vec<String>>,
    pub field: usize,
    pub dest: String,
    pub password: String,
    pub editing: bool,
    pub running: bool,
    /// Where in `App::logs` the messages of the running restore start.
    pub first_log: usize,
    pub input: String,
    /// Compressão de blocos do job (resolve "usar global" × valor próprio) — a restauração
    /// usava sempre a compressão global e falhava em jobs com valor próprio.
    pub is_compressed: bool,
}

#[derive(Debug, Clone)]
pub struct JobFormData {
    pub name: String,
    pub source_path: String,
    pub destination_path: String,
    pub backup_format: BackupFormat,
    pub backup_mode: crate::models::BackupMode,
    pub retention_limit: String,
    pub schedule_mode: crate::models::ScheduleMode,
    pub interval_seconds: u64,
    pub cron_expression: String,
    pub exclude_rules: String,
    pub use_global_dest: bool,
    pub use_global_interval: bool,
    pub use_global_limit: bool,
    pub cloud_option: JobCloudOption,
    pub vss_option: JobVssOption,
    pub use_global_encryption: bool,
    pub encryption_key: String,
    pub use_global_compression: bool,
    pub enable_compression: bool,
    pub enable_notifications: bool,
    pub retention_mode: RetentionMode,
    pub gfs_keep_daily: String,
    pub gfs_keep_weekly: String,
    pub gfs_keep_monthly: String,
    pub use_global_cloud_folder: bool,
    pub cloud_folder_name: String,
    pub use_global_upload_mode: bool,
    pub upload_mode: UploadMode,
}

#[derive(Debug, Clone)]
pub struct CloudProfileFormData {
    pub name: String,
    pub provider: CloudProvider,
    pub bucket: String,
    pub region: String,
    pub endpoint: String,
    pub host: String,
    pub port: String,
    pub access_key: String,
    pub secret_key: String,
    pub refresh_token: String,
}

impl Default for CloudProfileFormData {
    fn default() -> Self {
        Self {
            name: String::new(),
            provider: CloudProvider::S3,
            bucket: String::new(),
            region: String::new(),
            endpoint: String::new(),
            host: String::new(),
            port: "21".to_string(),
            access_key: String::new(),
            secret_key: String::new(),
            refresh_token: String::new(),
        }
    }
}

impl Default for JobFormData {
    fn default() -> Self {
        JobFormData {
            name: String::new(),
            source_path: String::new(),
            destination_path: String::new(),
            backup_format: BackupFormat::Folder,
            backup_mode: crate::models::BackupMode::IncrementalFile,
            retention_limit: "5".to_string(),
            schedule_mode: crate::models::ScheduleMode::default(),
            interval_seconds: 3600,
            cron_expression: "0 0 * * * *".to_string(),
            exclude_rules: String::new(),
            use_global_dest: true,
            use_global_interval: true,
            use_global_limit: true,
            cloud_option: JobCloudOption::default(),
            vss_option: JobVssOption::default(),
            use_global_encryption: true,
            encryption_key: String::new(),
            use_global_compression: true,
            enable_compression: true,
            enable_notifications: true,
            retention_mode: RetentionMode::Simple,
            gfs_keep_daily: "7".to_string(),
            gfs_keep_weekly: "4".to_string(),
            gfs_keep_monthly: "12".to_string(),
            use_global_cloud_folder: true,
            cloud_folder_name: "BahckupManager".to_string(),
            use_global_upload_mode: true,
            upload_mode: UploadMode::StagingLocal,
        }
    }
}

impl JobFormData {
    pub fn from_job(job: &crate::models::JobConfig) -> Self {
        JobFormData {
            name: job.name.clone(),
            source_path: job.source_path.clone(),
            destination_path: job.destination_path.clone(),
            backup_format: job.backup_format.clone(),
            backup_mode: job.backup_mode.clone(),
            retention_limit: job.retention_limit.to_string(),
            schedule_mode: job.schedule_mode.clone(),
            interval_seconds: job.interval_seconds,
            cron_expression: job.cron_expression.clone(),
            exclude_rules: job.exclude_rules.clone(),
            use_global_dest: job.use_global_destination,
            use_global_interval: job.use_global_interval,
            use_global_limit: job.use_global_limit,
            cloud_option: job.cloud_option.clone(),
            vss_option: job.vss_option.clone(),
            use_global_encryption: job.use_global_encryption,
            encryption_key: job.encryption_key.clone(),
            use_global_compression: job.use_global_compression,
            enable_compression: job.enable_compression,
            enable_notifications: job.enable_notifications,
            retention_mode: job.retention_mode,
            gfs_keep_daily: job.gfs_config.keep_daily.to_string(),
            gfs_keep_weekly: job.gfs_config.keep_weekly.to_string(),
            gfs_keep_monthly: job.gfs_config.keep_monthly.to_string(),
            use_global_cloud_folder: job.use_global_cloud_folder,
            cloud_folder_name: job.cloud_folder_name.clone(),
            use_global_upload_mode: job.use_global_upload_mode,
            upload_mode: job.upload_mode,
        }
    }
}
