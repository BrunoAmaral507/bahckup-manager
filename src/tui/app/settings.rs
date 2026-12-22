use super::App;
use super::state::SettingsField;
use crate::models::NotificationProvider;

impl App {
    pub fn visible_settings_fields(&self) -> Vec<SettingsField> {
        let mut fields = vec![
            // Geral
            SettingsField::Language,
            SettingsField::Timezone,
            SettingsField::StartWithWindows,
            SettingsField::SystemDataDir,
            SettingsField::IpcPort,
            SettingsField::CheckUpdates,
            SettingsField::Destination,
            SettingsField::CloudFolderName,
            
            // Estratégia & Formato
            SettingsField::EnableCompression,
            SettingsField::UseVss,
            SettingsField::LowPriority,
            SettingsField::VerifyIntervalHours,
            SettingsField::DebugLog,

            // Agendamento & Retenção
            SettingsField::Interval,
            SettingsField::Retention,
            SettingsField::RetentionMode,
        ];

        if !cfg!(windows) {
            fields.retain(|f| *f != SettingsField::UseVss);
        }

        // Quotas GFS só fazem sentido (e só aparecem) com o modo GFS selecionado.
        if self.config.global_settings.retention_mode == crate::models::RetentionMode::GFS {
            fields.extend([SettingsField::GFSDaily, SettingsField::GFSWeekly, SettingsField::GFSMonthly]);
        }

        fields.extend([
            SettingsField::MaxConcurrentBackups,
            SettingsField::DelayedBackups,
            
            // Segurança & Nuvem
            SettingsField::GlobalCloudProfile,
            SettingsField::UploadMode,
            SettingsField::EncryptionKey,
            SettingsField::RecoveryPassphrase,

            // Notificações
            SettingsField::NotifProvider,
        ]);

        if self.config.global_settings.notifications.provider != NotificationProvider::None {
            fields.push(SettingsField::NotifOnSuccess);
            fields.push(SettingsField::NotifOnError);
            match self.config.global_settings.notifications.provider {
                NotificationProvider::Webhook => {
                    fields.push(SettingsField::NotifWebhookUrl);
                }
                NotificationProvider::Telegram => {
                    fields.push(SettingsField::NotifTelegramToken);
                    fields.push(SettingsField::NotifTelegramChatId);
                }
                _ => {}
            }
        }

        fields
    }

    pub fn settings_field_count(&self) -> usize {
        self.visible_settings_fields().len()
    }

    pub fn current_settings_field(&self) -> SettingsField {
        let fields = self.visible_settings_fields();
        fields[self.settings.field.min(fields.len().saturating_sub(1))].clone()
    }

    /// Raw value that prefills the text editor. Confirming the editor saves this text, so it
    /// must never be a mask or a placeholder.
    pub fn get_settings_field_value(&self) -> String {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        match self.current_settings_field() {
            SettingsField::Destination => self.config.global_settings.destination.clone(),
            SettingsField::Interval => super::input_helper::format_duration_friendly(self.config.global_settings.interval_seconds),
            SettingsField::Retention => self.config.global_settings.retention_limit.to_string(),
            SettingsField::MaxConcurrentBackups => self.config.global_settings.max_concurrent_backups.to_string(),
            SettingsField::DelayedBackups => if self.config.global_settings.run_delayed_backups { locale.yes.into() } else { locale.no.into() },
            SettingsField::StartWithWindows => "".into(),
            SettingsField::Language => self.config.global_settings.language.display_name().into(),
            SettingsField::Timezone => self.config.global_settings.timezone.clone(),
            SettingsField::GlobalCloudProfile => {
                if let Some(id) = &self.config.global_settings.global_cloud_profile {
                    if let Some(profile) = self.config.cloud_profiles.iter().find(|p| p.id == *id) {
                        return format!("Perfil: {}", profile.name);
                    }
                    return "Nenhum (Inválido)".to_string();
                }
                "Nenhum".to_string()
            }
            SettingsField::CloudFolderName => self.config.global_settings.cloud_folder_name.clone(),
            SettingsField::UploadMode => self.config.global_settings.upload_mode.display(&self.config.global_settings.language).to_string(),
            SettingsField::UseVss => if self.config.global_settings.use_vss { locale.yes.into() } else { locale.no.into() },
            SettingsField::LowPriority => if self.config.global_settings.low_priority_backups { locale.yes.into() } else { locale.no.into() },
            SettingsField::EncryptionKey => self.config.global_settings.encryption_key.clone(),
            SettingsField::EnableCompression => if self.config.global_settings.enable_compression { locale.yes.into() } else { locale.no.into() },
            SettingsField::NotifProvider => self.config.global_settings.notifications.provider.display().to_string(),
            SettingsField::NotifOnSuccess => if self.config.global_settings.notifications.on_success { locale.yes.into() } else { locale.no.into() },
            SettingsField::NotifOnError => if self.config.global_settings.notifications.on_error { locale.yes.into() } else { locale.no.into() },
            SettingsField::NotifWebhookUrl => self.config.global_settings.notifications.webhook_url.clone(),
            SettingsField::NotifTelegramToken => self.config.global_settings.notifications.telegram_bot_token.clone(),
            SettingsField::NotifTelegramChatId => self.config.global_settings.notifications.telegram_chat_id.clone(),
            SettingsField::VerifyIntervalHours => self.config.global_settings.verify_interval_hours.to_string(),
            SettingsField::SystemDataDir => crate::system::get_data_dir().to_string_lossy().to_string(),
            SettingsField::IpcPort => self.config.global_settings.ipc_port.to_string(),
            SettingsField::DebugLog => if self.config.global_settings.debug_log { locale.yes.into() } else { locale.no.into() },
            SettingsField::CheckUpdates => if self.config.global_settings.check_updates { locale.yes.into() } else { locale.no.into() },
            SettingsField::GFSDaily => self.config.global_settings.gfs_config.keep_daily.to_string(),
            SettingsField::GFSWeekly => self.config.global_settings.gfs_config.keep_weekly.to_string(),
            SettingsField::GFSMonthly => self.config.global_settings.gfs_config.keep_monthly.to_string(),
            _ => String::new(),
        }
    }

    /// Returns `false`, with the reason in a toast, when the value was refused.
    pub fn apply_settings_input(&mut self) -> bool {
        let val = self.settings.input.trim().to_string();
        match self.current_settings_field() {
            SettingsField::Destination => self.config.global_settings.destination = val,
            SettingsField::Interval => {
                if let Some(v) = super::input_helper::parse_duration(&val) {
                    self.config.global_settings.interval_seconds = v;
                } else {
                    self.show_toast(crate::i18n::get_locale(&self.config.global_settings.language).msg_invalid_interval);
                    return false;
                }
            }
            SettingsField::Retention => {
                if let Ok(v) = val.parse::<u32>() {
                    if v == 0 {
                        self.show_toast(crate::i18n::get_locale(&self.config.global_settings.language).msg_retention_zero);
                        return false;
                    }
                    self.config.global_settings.retention_limit = v;
                } else {
                    return self.refuse_number(&val);
                }
            }
            SettingsField::MaxConcurrentBackups => {
                if let Ok(v) = val.parse::<usize>() {
                    self.config.global_settings.max_concurrent_backups = v.max(1);
                } else {
                    return self.refuse_number(&val);
                }
            }
            SettingsField::DelayedBackups => {
                self.config.global_settings.run_delayed_backups = !self.config.global_settings.run_delayed_backups;
            }
            SettingsField::StartWithWindows => {
                // Handled in tui/mod.rs directly
            }
            SettingsField::Language => {
                self.config.global_settings.language = self.config.global_settings.language.toggle();
            }
            SettingsField::Timezone => {
                self.config.global_settings.timezone = val;
            }
            SettingsField::GlobalCloudProfile => {
                let current = self.config.global_settings.global_cloud_profile.clone();
                let profiles = &self.config.cloud_profiles;
                if profiles.is_empty() {
                    self.config.global_settings.global_cloud_profile = None;
                } else if current.is_none() {
                    self.config.global_settings.global_cloud_profile = Some(profiles[0].id.clone());
                } else {
                    let mut found = false;
                    for (i, p) in profiles.iter().enumerate() {
                        if Some(&p.id) == current.as_ref() {
                            if i + 1 < profiles.len() {
                                self.config.global_settings.global_cloud_profile = Some(profiles[i+1].id.clone());
                            } else {
                                self.config.global_settings.global_cloud_profile = None;
                            }
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        self.config.global_settings.global_cloud_profile = None;
                    }
                }
            }
            SettingsField::CloudFolderName => {
                let sanitized = val.replace(['\0'], "").replace("..", "").trim().trim_matches(|c| c == '/' || c == '\\').to_string();
                self.config.global_settings.cloud_folder_name = sanitized;
            }
            SettingsField::UploadMode => {
                self.config.global_settings.upload_mode = self.config.global_settings.upload_mode.next();
            }
            SettingsField::UseVss => {
                self.config.global_settings.use_vss = !self.config.global_settings.use_vss;
            }
            SettingsField::LowPriority => {
                self.config.global_settings.low_priority_backups = !self.config.global_settings.low_priority_backups;
            }
            SettingsField::EncryptionKey => self.config.global_settings.encryption_key = val,
            SettingsField::EnableCompression => {
                self.config.global_settings.enable_compression = !self.config.global_settings.enable_compression;
            }
            SettingsField::NotifProvider => {
                self.config.global_settings.notifications.provider = self.config.global_settings.notifications.provider.next();
            }
            SettingsField::NotifOnSuccess => {
                self.config.global_settings.notifications.on_success = !self.config.global_settings.notifications.on_success;
            }
            SettingsField::NotifOnError => {
                self.config.global_settings.notifications.on_error = !self.config.global_settings.notifications.on_error;
            }
            SettingsField::NotifWebhookUrl => self.config.global_settings.notifications.webhook_url = val,
            SettingsField::NotifTelegramToken => self.config.global_settings.notifications.telegram_bot_token = val,
            SettingsField::NotifTelegramChatId => self.config.global_settings.notifications.telegram_chat_id = val,
            SettingsField::VerifyIntervalHours => {
                if let Ok(v) = val.parse::<u32>() {
                    self.config.global_settings.verify_interval_hours = v;
                } else {
                    return self.refuse_number(&val);
                }
            }
            SettingsField::IpcPort => {
                if let Ok(v) = val.parse::<u16>() {
                    self.config.global_settings.ipc_port = v;
                } else {
                    return self.refuse_number(&val);
                }
            }
            SettingsField::SystemDataDir => {
                let current_dir = crate::system::get_data_dir();
                let new_dir = std::path::PathBuf::from(&val);
                if new_dir != current_dir {
                    if !new_dir.exists() {
                        let _ = std::fs::create_dir_all(&new_dir);
                    }
                    let new_config = new_dir.join("config.json");
                    if !new_config.exists() {
                        let mut options = fs_extra::dir::CopyOptions::new();
                        options.content_only = true;
                        options.overwrite = true;
                        // H: checar o resultado da cópia em vez de descartar — copiar uma
                        // pasta parcialmente (ex: history.db bloqueado) e seguir em frente
                        // como se tivesse dado certo faz o usuário perder dados sem avisar.
                        if let Err(e) = fs_extra::dir::copy(&current_dir, &new_dir, &options) {
                            self.show_toast(&format!("Erro ao copiar dados para a nova pasta: {}", e));
                            return false;
                        }
                        // H: o `history.db` acabou de ser copiado como arquivo comum, com
                        // o daemon possivelmente escrevendo nele — e, com WAL ligado, o
                        // conteúdo recente nem está no arquivo principal. Regrava o
                        // destino com uma cópia consistente feita pelo próprio SQLite.
                        if let Err(e) = crate::database::backup_to(&new_dir) {
                            self.show_toast(&e);
                            return false;
                        }
                    }

                    // Salva config atual antes de mudar o ponteiro
                    let result = self.config.save_merged();
                    if !self.saved(result) {
                        return false;
                    }

                    // Atualiza boot.json para apontar para nova pasta
                    let mut boot = crate::system::BootConfig::load().unwrap_or(crate::system::BootConfig { config_path: None, log_path: None });
                    boot.config_path = Some(val);
                    let result = boot.save();
                    if !self.saved(result) {
                        return false;
                    }

                    // H: reabre a conexão do banco na nova pasta de verdade. `init_db()`
                    // não fazia isso — a conexão SQLite é aberta uma única vez por
                    // processo (OnceLock), então chamar init_db() de novo era um no-op
                    // silencioso: logs continuavam indo para o banco antigo até reiniciar
                    // o app, mesmo com a UI dizendo "alterado com sucesso".
                    if let Err(e) = crate::database::reopen_at(&new_dir) {
                        self.show_toast(&format!("Pasta alterada, mas falha ao abrir o banco novo: {}", e));
                        return false;
                    }

                    // Recarrega config da nova pasta (pode ter dados pre-existentes)
                    if let Ok(new_cfg) = crate::models::AppConfig::load() {
                        self.config = new_cfg;
                        self.sync_selected_jobs();
                    }

                    // Recarrega logs do novo DB
                    self.db_logs = crate::database::get_logs(100).unwrap_or_default();
                    self.storage_history = crate::database::get_storage_history(20).unwrap_or_default();
                    self.total_storage_bytes = crate::backup::calculate_total_storage(&self.config);
                    self.error_count = crate::database::get_total_error_count().unwrap_or(0);
                    self.total_log_count = crate::database::get_total_log_count().unwrap_or(0);

                    self.show_toast("Pasta de dados alterada com sucesso");
                    return true; // Já salvou, não precisa salvar novamente
                }
            }
            SettingsField::DebugLog => {
                self.config.global_settings.debug_log = !self.config.global_settings.debug_log;
            }
            SettingsField::CheckUpdates => {
                self.config.global_settings.check_updates = !self.config.global_settings.check_updates;
            }
            SettingsField::RetentionMode => {
                self.config.global_settings.retention_mode = self.config.global_settings.retention_mode.next();
            }
            SettingsField::GFSDaily => {
                if let Ok(v) = val.parse::<u32>() {
                    self.config.global_settings.gfs_config.keep_daily = v;
                } else {
                    return self.refuse_number(&val);
                }
            }
            SettingsField::GFSWeekly => {
                if let Ok(v) = val.parse::<u32>() {
                    self.config.global_settings.gfs_config.keep_weekly = v;
                } else {
                    return self.refuse_number(&val);
                }
            }
            SettingsField::GFSMonthly => {
                if let Ok(v) = val.parse::<u32>() {
                    self.config.global_settings.gfs_config.keep_monthly = v;
                } else {
                    return self.refuse_number(&val);
                }
            }
            _ => {}
        }
        let result = self.config.save_merged();
        let saved = self.saved(result);
        self.clamp_settings_field();
        saved
    }

    fn refuse_number(&mut self, value: &str) -> bool {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        self.show_toast(&locale.msg_invalid_number.replace("{}", value));
        false
    }

    /// Alternar o modo de retenção ou o provedor de notificação muda quantos campos são
    /// visíveis — mantém o cursor dentro da lista.
    fn clamp_settings_field(&mut self) {
        let max = self.settings_field_count().saturating_sub(1);
        if self.settings.field > max {
            self.settings.field = max;
        }
    }

    /// Returns whether the change was saved; if not, the reason is in a toast.
    pub fn apply_settings_toggle(&mut self, reverse: bool) -> bool {
        match self.current_settings_field() {
            SettingsField::DelayedBackups => self.config.global_settings.run_delayed_backups = !self.config.global_settings.run_delayed_backups,
            SettingsField::Language => self.config.global_settings.language = self.config.global_settings.language.toggle(),
            SettingsField::GlobalCloudProfile => {
                let current = self.config.global_settings.global_cloud_profile.clone();
                let profiles = &self.config.cloud_profiles;
                if profiles.is_empty() {
                    self.config.global_settings.global_cloud_profile = None;
                } else if current.is_none() {
                    self.config.global_settings.global_cloud_profile = if reverse { Some(profiles[profiles.len()-1].id.clone()) } else { Some(profiles[0].id.clone()) };
                } else {
                    let mut found = false;
                    for (i, p) in profiles.iter().enumerate() {
                        if Some(&p.id) == current.as_ref() {
                            if reverse {
                                if i > 0 {
                                    self.config.global_settings.global_cloud_profile = Some(profiles[i-1].id.clone());
                                } else {
                                    self.config.global_settings.global_cloud_profile = None;
                                }
                            } else {
                                if i + 1 < profiles.len() {
                                    self.config.global_settings.global_cloud_profile = Some(profiles[i+1].id.clone());
                                } else {
                                    self.config.global_settings.global_cloud_profile = None;
                                }
                            }
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        self.config.global_settings.global_cloud_profile = None;
                    }
                }
            }
            SettingsField::UploadMode => self.config.global_settings.upload_mode = if reverse { self.config.global_settings.upload_mode.prev() } else { self.config.global_settings.upload_mode.next() },
            SettingsField::UseVss => self.config.global_settings.use_vss = !self.config.global_settings.use_vss,
            SettingsField::LowPriority => self.config.global_settings.low_priority_backups = !self.config.global_settings.low_priority_backups,
            SettingsField::EnableCompression => self.config.global_settings.enable_compression = !self.config.global_settings.enable_compression,
            SettingsField::NotifProvider => self.config.global_settings.notifications.provider = if reverse { self.config.global_settings.notifications.provider.prev() } else { self.config.global_settings.notifications.provider.next() },
            SettingsField::NotifOnSuccess => self.config.global_settings.notifications.on_success = !self.config.global_settings.notifications.on_success,
            SettingsField::NotifOnError => self.config.global_settings.notifications.on_error = !self.config.global_settings.notifications.on_error,
            SettingsField::RetentionMode => self.config.global_settings.retention_mode = if reverse { self.config.global_settings.retention_mode.prev() } else { self.config.global_settings.retention_mode.next() },
            SettingsField::DebugLog => self.config.global_settings.debug_log = !self.config.global_settings.debug_log,
            SettingsField::CheckUpdates => self.config.global_settings.check_updates = !self.config.global_settings.check_updates,
            _ => return true,
        }
        // ←/→ salvava só em memória ("Atualizado temporariamente") e o daemon nunca via a
        // mudança; agora grava igual ao Enter.
        let result = self.config.save_merged();
        let saved = self.saved(result);
        self.clamp_settings_field();
        saved
    }
}
