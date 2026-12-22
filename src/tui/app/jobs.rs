use super::App;
use super::state::JobField;
use crate::models::{JobConfig, BackupFormat};

fn parse_u32_or_warn(raw: &str, default: u32, field: &'static str, invalid: &mut Vec<&'static str>) -> u32 {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return default;
    }
    match trimmed.parse::<u32>() {
        Ok(v) => v,
        Err(_) => {
            invalid.push(field);
            default
        }
    }
}

impl App {
    pub fn visible_job_fields(&self) -> Vec<JobField> {
        let mut fields = vec![
            JobField::Name,
            JobField::SourcePath,
        ];

        let is_cloud = self.job.data.cloud_option != crate::models::JobCloudOption::None
            && !(self.job.data.cloud_option == crate::models::JobCloudOption::Global && self.config.global_settings.global_cloud_profile.is_none());

        if !is_cloud {
            fields.push(JobField::DestinationPath);
        }
        fields.push(JobField::CloudFolderName);

        fields.push(JobField::Mode);
        // VSS só existe no Windows; no Linux a opção não faria nada.
        if cfg!(windows) {
            fields.push(JobField::UseVss);
        }
        fields.push(JobField::Format);
        fields.push(JobField::ExcludeRules);

        fields.push(JobField::Retention);
        // H: estes quatro campos existem no formulário (desenho e toggle já escritos em
        // screens/job_form.rs) mas nunca entravam na lista, então eram inalcançáveis:
        // desligar "usar limite global" deixava o job com o modo de retenção e as cotas
        // GFS que por acaso estivessem gravados, sem jeito de mudar pela TUI.
        if !self.job.data.use_global_limit {
            fields.push(JobField::RetentionMode);
            if self.job.data.retention_mode == crate::models::RetentionMode::GFS {
                fields.push(JobField::GFSDaily);
                fields.push(JobField::GFSWeekly);
                fields.push(JobField::GFSMonthly);
            }
        }
        fields.push(JobField::ScheduleMode);
        if self.job.data.schedule_mode == crate::models::ScheduleMode::Interval {
            fields.push(JobField::Interval);
        } else {
            fields.push(JobField::CronExpression);
        }

        // Só o modo deduplicado cifra: nos outros a senha não faria nada.
        let is_dedup = self.job.data.backup_mode == crate::models::BackupMode::DeduplicatedBlock;
        if is_dedup {
            fields.push(JobField::EncryptionKey);
        }
        if !is_dedup || is_cloud {
            fields.push(JobField::SendToCloud);
        }
        
        if is_cloud {
            fields.push(JobField::UploadMode);
        }
        
        fields.push(JobField::EnableNotifications);
        fields
    }

    pub fn job_field_count(&self) -> usize {
        self.visible_job_fields().len()
    }

    pub fn current_job_field(&self) -> JobField {
        let fields = self.visible_job_fields();
        fields[self.job.field.min(fields.len().saturating_sub(1))].clone()
    }

    pub fn get_job_field_value(&self) -> String {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        match self.current_job_field() {
            JobField::Name => self.job.data.name.clone(),
            JobField::SourcePath => self.job.data.source_path.clone(),
            JobField::DestinationPath => self.job.data.destination_path.clone(),
            JobField::Format => self.job.data.backup_format.display(&self.config.global_settings.language).to_string(),
            JobField::Mode => self.job.data.backup_mode.display(&self.config.global_settings.language).to_string(),
            JobField::Retention => self.job.data.retention_limit.clone(),
            JobField::ScheduleMode => self.job.data.schedule_mode.display(&self.config.global_settings.language).to_string(),
            JobField::Interval => super::input_helper::format_duration_friendly(self.job.data.interval_seconds),
            JobField::CronExpression => self.job.data.cron_expression.clone(),
            JobField::ExcludeRules => self.job.data.exclude_rules.clone(),
            JobField::EnableNotifications => if self.job.data.enable_notifications { locale.yes.to_string() } else { locale.no.to_string() },
            JobField::SendToCloud => self.job.data.cloud_option.display(&self.config.global_settings.global_cloud_profile, &self.config.cloud_profiles),
            JobField::CloudFolderName => {
                if self.job.data.use_global_cloud_folder {
                    self.config.global_settings.cloud_folder_name.clone()
                } else {
                    self.job.data.cloud_folder_name.clone()
                }
            }
            JobField::UploadMode => {
                if self.job.data.use_global_upload_mode {
                    format!("Global ({})", self.config.global_settings.upload_mode.display(&self.config.global_settings.language))
                } else {
                    self.job.data.upload_mode.display(&self.config.global_settings.language).to_string()
                }
            }
            JobField::EncryptionKey => self.job.data.encryption_key.clone(),
            JobField::UseVss => self.job.data.vss_option.display(self.config.global_settings.use_vss, locale),
            JobField::RetentionMode => self.job.data.retention_mode.display(&self.config.global_settings.language).to_string(),
            JobField::GFSDaily => self.job.data.gfs_keep_daily.clone(),
            JobField::GFSWeekly => self.job.data.gfs_keep_weekly.clone(),
            JobField::GFSMonthly => self.job.data.gfs_keep_monthly.clone(),
            // Sem `_ =>`: agora todos os campos têm valor, e o compilador passa a cobrar
            // um arm sempre que um campo novo for criado.
        }
    }

    pub fn enforce_zip_cloud_staging(&mut self) {
        let is_zip = self.job.data.backup_format == BackupFormat::Zip;
        let is_cloud = self.job.data.cloud_option != crate::models::JobCloudOption::None
            && !(self.job.data.cloud_option == crate::models::JobCloudOption::Global && self.config.global_settings.global_cloud_profile.is_none());
        if is_zip && is_cloud
            && (self.job.data.use_global_upload_mode || self.job.data.upload_mode != crate::models::UploadMode::StagingLocal) {
                self.job.data.use_global_upload_mode = false;
                self.job.data.upload_mode = crate::models::UploadMode::StagingLocal;
                self.show_toast("Modo forçado em Staging para ZIP na nuvem");
            }
    }

    /// Returns `false`, with the reason in a toast, when the value was refused.
    pub fn apply_job_input(&mut self) -> bool {
        let val = self.job.input.trim().to_string();
        match self.current_job_field() {
            JobField::Name => self.job.data.name = val,
            JobField::SourcePath => {
                self.job.data.source_path = val;
                if self.job.data.name.is_empty() {
                    if let Some(name) = std::path::Path::new(&self.job.data.source_path).file_name() {
                        self.job.data.name = name.to_string_lossy().to_string();
                    }
                }
            }
            JobField::DestinationPath => {
                self.job.data.destination_path = val;
                self.job.data.use_global_dest = false;
                if self.job.data.name.is_empty() {
                    if let Some(name) = std::path::Path::new(&self.job.data.destination_path).file_name() {
                        self.job.data.name = name.to_string_lossy().to_string();
                    }
                }
            }
            JobField::Format => {
                if self.job.data.backup_mode != crate::models::BackupMode::DeduplicatedBlock {
                    self.job.data.backup_format = match self.job.data.backup_format {
                        BackupFormat::Folder => BackupFormat::Zip,
                        BackupFormat::Zip => BackupFormat::Folder,
                    };
                    // Sincronizar enable_compression com backup_format
                    self.job.data.enable_compression = self.job.data.backup_format == BackupFormat::Zip;
                    self.job.data.use_global_compression = false;
                } else {
                    self.job.data.enable_compression = !self.job.data.enable_compression;
                    self.job.data.use_global_compression = false;
                }
            }
            JobField::Mode => {
                self.job.data.backup_mode = self.job.data.backup_mode.next();
            }
            JobField::Retention => {
                self.job.data.retention_limit = val;
                self.job.data.use_global_limit = false;
            }
            JobField::ScheduleMode => {
                self.job.data.schedule_mode = self.job.data.schedule_mode.next();
            }
            JobField::Interval => {
                if let Some(v) = super::input_helper::parse_duration(&val) {
                    self.job.data.interval_seconds = v;
                    self.job.data.use_global_interval = false;
                } else {
                    self.show_toast(crate::i18n::get_locale(&self.config.global_settings.language).msg_invalid_interval);
                    return false;
                }
            }
            JobField::CronExpression => {
                self.job.data.cron_expression = val;
            }
            JobField::ExcludeRules => {
                self.job.data.exclude_rules = val;
            }
            JobField::EnableNotifications => {
                self.job.data.enable_notifications = !self.job.data.enable_notifications;
            }
            JobField::SendToCloud => self.job.data.cloud_option = self.job.data.cloud_option.next(&self.config.cloud_profiles),
            JobField::CloudFolderName => {
                let sanitized = val.replace(['\0'], "").replace("..", "").trim().trim_matches(|c| c == '/' || c == '\\').to_string();
                self.job.data.cloud_folder_name = sanitized;
                self.job.data.use_global_cloud_folder = false;
            }
            JobField::UploadMode => {
                if self.job.data.use_global_upload_mode {
                    self.job.data.use_global_upload_mode = false;
                    self.job.data.upload_mode = self.config.global_settings.upload_mode.next();
                } else {
                    self.job.data.upload_mode = self.job.data.upload_mode.next();
                }
            }
            JobField::EncryptionKey => {
                self.job.data.encryption_key = val;
                self.job.data.use_global_encryption = false;
            }
            JobField::UseVss => self.job.data.vss_option = self.job.data.vss_option.next(),
            JobField::GFSDaily => self.job.data.gfs_keep_daily = val,
            JobField::GFSWeekly => self.job.data.gfs_keep_weekly = val,
            JobField::GFSMonthly => self.job.data.gfs_keep_monthly = val,
            _ => {}
        }
        self.enforce_zip_cloud_staging();
        true
    }

    /// Asks the daemon to run the jobs at `indices` now. Returns whether they will all run; if
    /// not, the reason is in a toast.
    pub fn run_now(&mut self, indices: &[usize]) -> bool {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        let jobs = || indices.iter().filter_map(|&i| self.config.jobs.get(i));
        // The daemon ignores a paused job, and the request would run it when it is resumed.
        let ids: Vec<String> = jobs().filter(|j| j.is_enabled).map(|j| j.job_id.clone()).collect();
        let any_paused = ids.len() < jobs().count();
        if !ids.is_empty() {
            if !crate::system::daemon_esta_rodando() {
                self.show_toast(locale.msg_daemon_offline);
                return false;
            }
            let result = self.config.save_and_trigger_jobs(&ids);
            if !self.saved(result) {
                return false;
            }
        }
        if any_paused {
            self.show_toast(locale.msg_job_paused);
        }
        !any_paused && !ids.is_empty()
    }

    /// What stops the form from being saved, if anything.
    fn job_form_problem(&self, edit_index: Option<usize>) -> Option<&'static str> {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        let data = &self.job.data;
        let current = edit_index.and_then(|i| self.config.jobs.get(i));
        // Two jobs with one name treat each other's backups as their own, and retention deletes
        // them. A job that already had a repeated name can still be edited.
        let renamed = current.is_none_or(|j| j.name != data.name);
        let taken = self.config.jobs.iter().enumerate()
            .any(|(i, j)| Some(i) != edit_index && j.name.to_lowercase() == data.name.to_lowercase());
        if renamed && taken {
            return Some(locale.msg_duplicate_job_name);
        }
        if data.schedule_mode == crate::models::ScheduleMode::Cron && crate::models::parse_cron(&data.cron_expression).is_none() {
            return Some(locale.msg_invalid_cron);
        }
        if !data.use_global_limit
            && data.retention_mode == crate::models::RetentionMode::Simple
            && data.retention_limit.trim().parse::<u32>() == Ok(0)
        {
            return Some(locale.msg_retention_zero);
        }
        None
    }

    /// Saves the form. Returns `false`, with the reason in a toast, when it cannot be saved.
    pub fn save_job_form(&mut self, edit_index: Option<usize>) -> bool {
        if let Some(problem) = self.job_form_problem(edit_index) {
            self.show_toast(problem);
            return false;
        }
        self.enforce_zip_cloud_staging();

        // H27: parse::<u32>().unwrap_or(default) escondia erro de digitação do usuário —
        // um valor não-numérico virava silenciosamente o default. Agora não salva.
        // Campo vazio continua caindo no default sem aviso (não é erro, é "não preenchido").
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        let mut invalid_fields: Vec<&'static str> = Vec::new();
        let retention_limit = parse_u32_or_warn(&self.job.data.retention_limit, 3, locale.form_retention, &mut invalid_fields);
        let gfs_keep_daily = parse_u32_or_warn(&self.job.data.gfs_keep_daily, 7, locale.form_gfs_daily, &mut invalid_fields);
        let gfs_keep_weekly = parse_u32_or_warn(&self.job.data.gfs_keep_weekly, 4, locale.form_gfs_weekly, &mut invalid_fields);
        let gfs_keep_monthly = parse_u32_or_warn(&self.job.data.gfs_keep_monthly, 12, locale.form_gfs_monthly, &mut invalid_fields);

        if !invalid_fields.is_empty() {
            self.show_toast(&locale.msg_invalid_number.replace("{}", &invalid_fields.join(", ")));
            return false;
        }

        let mut job = JobConfig {
            job_id: edit_index
                .and_then(|i| self.config.jobs.get(i).map(|j| j.job_id.clone()))
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            name: self.job.data.name.clone(),
            source_path: self.job.data.source_path.clone(),
            destination_path: self.job.data.destination_path.clone(),
            backup_format: self.job.data.backup_format.clone(),
            backup_mode: self.job.data.backup_mode.clone(),
            retention_limit,
            schedule_mode: self.job.data.schedule_mode.clone(),
            interval_seconds: self.job.data.interval_seconds,
            cron_expression: self.job.data.cron_expression.clone(),
            exclude_rules: self.job.data.exclude_rules.clone(),
            is_enabled: edit_index.and_then(|i| self.config.jobs.get(i)).is_none_or(|j| j.is_enabled),
            use_global_interval: self.job.data.use_global_interval,
            use_global_destination: self.job.data.use_global_dest,
            use_global_limit: self.job.data.use_global_limit,
            use_global_cloud_folder: self.job.data.use_global_cloud_folder,
            cloud_folder_name: self.job.data.cloud_folder_name.clone(),
            use_global_upload_mode: self.job.data.use_global_upload_mode,
            upload_mode: self.job.data.upload_mode,
            cloud_option: self.job.data.cloud_option.clone(),
            vss_option: self.job.data.vss_option.clone(),
            use_global_encryption: self.job.data.use_global_encryption,
            encryption_key: self.job.data.encryption_key.clone(),
            use_global_compression: self.job.data.use_global_compression,
            enable_compression: self.job.data.enable_compression,
            enable_notifications: self.job.data.enable_notifications,
            retention_mode: self.job.data.retention_mode,
            gfs_config: crate::models::GFSConfig {
                keep_daily: gfs_keep_daily,
                keep_weekly: gfs_keep_weekly,
                keep_monthly: gfs_keep_monthly,
            },
            last_backup_time: edit_index.and_then(|i| self.config.jobs.get(i).and_then(|j| j.last_backup_time)),
            next_backup_time: None,
            last_verify_time: edit_index.and_then(|i| self.config.jobs.get(i).and_then(|j| j.last_verify_time)),
        };

        let now = chrono::Utc::now();
        let base = job.last_backup_time.unwrap_or(now);
        job.update_next_time(base, self.config.global_settings.interval_seconds, &self.config.global_settings.timezone);
        if job.next_backup_time.is_some_and(|next| next <= now) {
            // Saving the form is not asking for a backup right now.
            job.update_next_time(now, self.config.global_settings.interval_seconds, &self.config.global_settings.timezone);
        }

        // H: o índice vem da tela de edição e a lista pode ter encolhido desde então
        // (a TUI recarrega o config do disco a cada 30s). Indexar direto derrubava a TUI
        // ao salvar o formulário.
        let id_salvo = job.job_id.clone();
        let before = self.config.jobs.clone();
        match edit_index.and_then(|i| self.config.jobs.get_mut(i)) {
            Some(slot) => *slot = job,
            None => self.config.jobs.push(job),
        }

        // O horario acabou de ser recalculado a partir do que o usuario escolheu (modo,
        // intervalo, cron): tem de chegar ao disco, senao o job so passa a obedecer o
        // agendamento novo depois da execucao seguinte.
        let result = self.config.save_and_reschedule_jobs(&[id_salvo]);
        if !self.saved(result) {
            self.config.jobs = before;
            return false;
        }

        if self.table_state.selected().is_none() && !self.config.jobs.is_empty() {
            self.table_state.select(Some(0));
        }

        true
    }

    pub fn apply_job_toggle(&mut self, reverse: bool) {
        match self.current_job_field() {
            JobField::Format => {
                if self.job.data.backup_mode != crate::models::BackupMode::DeduplicatedBlock {
                    self.job.data.backup_format = if reverse { self.job.data.backup_format.prev() } else { self.job.data.backup_format.next() };
                    self.job.data.enable_compression = self.job.data.backup_format == BackupFormat::Zip;
                    self.job.data.use_global_compression = false;
                } else {
                    self.job.data.enable_compression = !self.job.data.enable_compression;
                    self.job.data.use_global_compression = false;
                }
            }
            JobField::Mode => self.job.data.backup_mode = if reverse { self.job.data.backup_mode.prev() } else { self.job.data.backup_mode.next() },
            JobField::ScheduleMode => self.job.data.schedule_mode = if reverse { self.job.data.schedule_mode.prev() } else { self.job.data.schedule_mode.next() },
            JobField::EnableNotifications => self.job.data.enable_notifications = !self.job.data.enable_notifications,
            JobField::SendToCloud => self.job.data.cloud_option = if reverse { self.job.data.cloud_option.prev(&self.config.cloud_profiles) } else { self.job.data.cloud_option.next(&self.config.cloud_profiles) },
            JobField::UploadMode => {
                if self.job.data.use_global_upload_mode {
                    self.job.data.use_global_upload_mode = false;
                    self.job.data.upload_mode = if reverse { self.config.global_settings.upload_mode.prev() } else { self.config.global_settings.upload_mode.next() };
                } else {
                    self.job.data.upload_mode = if reverse { self.job.data.upload_mode.prev() } else { self.job.data.upload_mode.next() };
                }
            }
            JobField::UseVss => self.job.data.vss_option = if reverse { self.job.data.vss_option.prev() } else { self.job.data.vss_option.next() },
            JobField::RetentionMode => self.job.data.retention_mode = if reverse { self.job.data.retention_mode.prev() } else { self.job.data.retention_mode.next() },
            _ => {}
        }
        self.enforce_zip_cloud_staging();
    }
}

#[cfg(test)]
mod tests {
    use super::parse_u32_or_warn;

    #[test]
    fn parse_u32_or_warn_accepts_valid_number() {
        let mut invalid = Vec::new();
        assert_eq!(parse_u32_or_warn("7", 3, "campo", &mut invalid), 7);
        assert!(invalid.is_empty());
    }

    #[test]
    fn parse_u32_or_warn_empty_field_falls_back_silently() {
        let mut invalid = Vec::new();
        assert_eq!(parse_u32_or_warn("", 3, "campo", &mut invalid), 3);
        assert!(invalid.is_empty());
    }

    #[test]
    fn parse_u32_or_warn_garbage_falls_back_and_flags_field() {
        let mut invalid = Vec::new();
        assert_eq!(parse_u32_or_warn("abc", 3, "campo", &mut invalid), 3);
        assert_eq!(invalid, vec!["campo"]);
    }

    #[test]
    fn parse_u32_or_warn_negative_number_falls_back_and_flags_field() {
        let mut invalid = Vec::new();
        assert_eq!(parse_u32_or_warn("-5", 3, "campo", &mut invalid), 3);
        assert_eq!(invalid, vec!["campo"]);
    }
}
