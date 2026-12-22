use crate::tui::app::handle_text_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::Style;
use crate::tui::theme::*;
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::{App, Screen, SettingsField};

pub fn handle_settings_keys(app: &mut App, key: KeyEvent) {
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    // Fora da edição de texto, onde Ctrl+O não tem outro uso.
    let key = if app.settings.editing { key } else { super::ctrl_o_abre_pasta(key) };
    let code = key.code;
    let modifiers = key.modifiers;

    if app.settings.editing {
        match code {
            KeyCode::Enter => {
                let chave_antiga = app.config.global_settings.encryption_key.clone();
                let saved = app.apply_settings_input();
                app.settings.editing = false;
                if saved {
                    app.show_toast(locale.msg_save_success);
                }
                let chave_nova = app.config.global_settings.encryption_key.clone();
                app.avisar_troca_de_senha(&chave_antiga, &chave_nova);
            }
            KeyCode::Esc => app.settings.editing = false,
            other => { handle_text_key(&mut app.settings.input, &mut app.cursor_pos, other, modifiers); }
        }
    } else {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => app.screen = Screen::Dashboard,
            KeyCode::Down
                if app.settings.field < app.settings_field_count() - 1 => {
                    app.settings.field += 1;
                }
            KeyCode::Up
                if app.settings.field > 0 => {
                    app.settings.field -= 1;
                }
            KeyCode::Left | KeyCode::Right => {
                match app.current_settings_field() {
                    SettingsField::DelayedBackups |
                    SettingsField::Language |
                    SettingsField::GlobalCloudProfile |
                    SettingsField::UploadMode |
                    SettingsField::UseVss |
                    SettingsField::LowPriority |
                    SettingsField::EnableCompression |
                    SettingsField::NotifProvider |
                    SettingsField::NotifOnSuccess |
                    SettingsField::NotifOnError |
                    SettingsField::RetentionMode |
                    SettingsField::DebugLog |
                    SettingsField::CheckUpdates => {
                        app.show_toast(locale.msg_save_success);
                        app.apply_settings_toggle(code == KeyCode::Left); // replaces the message if it fails
                    }
                    _ => {}
                }
            }
            KeyCode::Enter => {
                if modifiers.contains(KeyModifiers::CONTROL) {
                    if let SettingsField::Destination = app.current_settings_field() {
                        if let Some(folder) = super::dialogo(app, || rfd::FileDialog::new().pick_folder()) {
                            app.config.global_settings.destination = folder.to_string_lossy().to_string();
                            let result = app.config.save_merged();
                            if app.saved(result) {
                                app.show_toast(locale.msg_dest_global_updated);
                            }
                        }
                    }
                } else {
                    match app.current_settings_field() {
                        SettingsField::DelayedBackups |
                        SettingsField::Language |
                        SettingsField::UseVss |
                        SettingsField::LowPriority |
                        SettingsField::EnableCompression |
                        SettingsField::DebugLog |
                        SettingsField::CheckUpdates |
                        SettingsField::UploadMode |
                        SettingsField::RetentionMode |
                        SettingsField::NotifOnSuccess |
                        SettingsField::NotifOnError => { app.apply_settings_input(); }
                        SettingsField::GlobalCloudProfile => {
                            app.apply_settings_input();
                        }
                        SettingsField::StartWithWindows => {
                            app.toggle_startup_enabled();
                        }
                        SettingsField::RecoveryPassphrase => {
                            app.set_passphrase = crate::tui::app::SetPassphraseState::default();
                            app.cursor_pos = 0;
                            app.screen = Screen::SetRecoveryPassphrase;
                        }
                        SettingsField::NotifProvider => {
                            app.apply_settings_input();
                            let max = app.settings_field_count().saturating_sub(1);
                            if app.settings.field > max { app.settings.field = max; }
                        }
                        _ => {
                            app.settings.input = app.get_settings_field_value();
                            app.cursor_pos = app.settings.input.chars().count();
                            app.settings.editing = true;
                        }
                    }
                }
            }
            KeyCode::Char(' ') => {
                if let SettingsField::Destination = app.current_settings_field() {
                    if let Some(folder) = super::dialogo(app, || rfd::FileDialog::new().pick_folder()) {
                        app.config.global_settings.destination = folder.to_string_lossy().to_string();
                        let result = app.config.save_merged();
                        app.saved(result);
                    }
                }
            }
            KeyCode::Delete
                if matches!(app.current_settings_field(), SettingsField::RecoveryPassphrase)
                    && crate::secrets::has_recovery_passphrase(&crate::system::get_data_dir()) =>
            {
                app.screen = Screen::ConfirmRemoveRecoveryPassphrase;
            }
            KeyCode::Char('p') | KeyCode::Char('P') if modifiers.contains(KeyModifiers::CONTROL) => {
                if app.config.cloud_profiles.is_empty() {
                    app.profile_table_state.select(None);
                } else {
                    app.profile_table_state.select(Some(0));
                }
                app.screen = Screen::CloudProfiles;
            }
            _ => {}
        }
    }
}

pub fn ui_settings(f: &mut Frame, app: &App, locale: &crate::i18n::Locale) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(100)].as_ref())
        .split(f.size());

    let block = Block::default()
        .title(locale.settings_title)
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_TEXT));

    let visible_fields = app.visible_settings_fields();
    let mut display_fields = Vec::new();

    for field in visible_fields.iter() {
        let (category, label, value, is_toggle) = match field {
            SettingsField::Language => (locale.cat_general, locale.settings_language, app.config.global_settings.language.display_name().to_string(), true),
            SettingsField::Timezone => (locale.cat_general, locale.settings_timezone, app.config.global_settings.timezone.clone(), false),
            SettingsField::StartWithWindows => (locale.cat_general, locale.settings_startup, {
                if app.is_toggling_startup {
                    "...".to_string()
                } else if app.startup_enabled_cache { locale.yes.to_string() } else { locale.no.to_string() }
            }, true),
            SettingsField::SystemDataDir => (locale.cat_general, locale.settings_data_dir, crate::system::get_data_dir().to_string_lossy().to_string(), false),
            SettingsField::IpcPort => (locale.cat_general, locale.settings_ipc_port, app.config.global_settings.ipc_port.to_string(), false),
            SettingsField::CheckUpdates => (locale.cat_general, locale.settings_check_updates, if app.config.global_settings.check_updates { locale.yes.to_string() } else { locale.no.to_string() }, true),
            SettingsField::Destination => (locale.cat_general, locale.settings_global_dest, app.config.global_settings.destination.clone(), false),
            
            SettingsField::EnableCompression => (locale.cat_strategy, locale.settings_compression, if app.config.global_settings.enable_compression { locale.yes.to_string() } else { locale.no.to_string() }, true),
            SettingsField::UseVss => (locale.cat_strategy, locale.settings_vss, if app.config.global_settings.use_vss { locale.yes.to_string() } else { locale.no.to_string() }, true),
            SettingsField::LowPriority => (locale.cat_strategy, locale.settings_low_priority, if app.config.global_settings.low_priority_backups { locale.yes.to_string() } else { locale.no.to_string() }, true),
            SettingsField::VerifyIntervalHours => (locale.cat_strategy, locale.settings_verify_integrity, {
                let h = app.config.global_settings.verify_interval_hours;
                if h == 0 { format!("{} (0)", locale.disabled) } else { format!("{} {}", h, locale.hours) }
            }, false),

            SettingsField::Interval => (locale.cat_schedule_retention, locale.settings_interval, app.config.global_settings.interval_seconds.to_string(), false),
            SettingsField::Retention => (locale.cat_schedule_retention, locale.settings_retention, app.config.global_settings.retention_limit.to_string(), false),
            SettingsField::MaxConcurrentBackups => (locale.cat_schedule_retention, locale.settings_max_concurrent, app.config.global_settings.max_concurrent_backups.to_string(), false),
            SettingsField::DelayedBackups => (locale.cat_schedule_retention, locale.settings_delayed, if app.config.global_settings.run_delayed_backups { locale.yes.to_string() } else { locale.no.to_string() }, true),
            
            SettingsField::GlobalCloudProfile => (locale.cat_security_cloud, locale.settings_global_cloud, {
                if let Some(id) = &app.config.global_settings.global_cloud_profile {
                    if let Some(profile) = app.config.cloud_profiles.iter().find(|p| p.id == *id) {
                        format!("{}: {}", locale.settings_profile_prefix, profile.name)
                    } else {
                        format!("{} ({})", locale.none, locale.msg_not_defined)
                    }
                } else {
                    locale.none.to_string()
                }
            }, true),
            SettingsField::CloudFolderName => (locale.cat_general, locale.settings_cloud_folder, {
                let folder = &app.config.global_settings.cloud_folder_name;
                if folder.is_empty() { locale.msg_not_defined.to_string() } else { folder.clone() }
            }, false),
            SettingsField::UploadMode => (locale.cat_security_cloud, locale.settings_upload_mode, app.config.global_settings.upload_mode.display(&app.config.global_settings.language).to_string(), true),
            SettingsField::EncryptionKey => (locale.cat_security_cloud, locale.settings_encryption_key, {
                let key = &app.config.global_settings.encryption_key;
                if key.is_empty() { locale.msg_not_defined.to_string() } else { "*".repeat(key.len().min(16)) }
            }, false),
            SettingsField::RecoveryPassphrase => (locale.cat_security_cloud, locale.settings_recovery_passphrase, {
                if crate::secrets::has_recovery_passphrase(&crate::system::get_data_dir()) {
                    locale.settings_recovery_passphrase_set.to_string()
                } else {
                    locale.settings_recovery_passphrase_unset.to_string()
                }
            }, false),

            SettingsField::NotifProvider => (locale.cat_notifications, locale.settings_notif_provider, app.config.global_settings.notifications.provider.display().to_string(), true),
            SettingsField::NotifOnSuccess => (locale.cat_notifications, locale.settings_notif_success, if app.config.global_settings.notifications.on_success { locale.yes.to_string() } else { locale.no.to_string() }, true),
            SettingsField::NotifOnError => (locale.cat_notifications, locale.settings_notif_error, if app.config.global_settings.notifications.on_error { locale.yes.to_string() } else { locale.no.to_string() }, true),
            SettingsField::NotifWebhookUrl => (locale.cat_notifications, locale.settings_notif_webhook, {
                let url = &app.config.global_settings.notifications.webhook_url;
                if url.is_empty() { locale.msg_not_defined.to_string() } else { url.clone() }
            }, false),
            SettingsField::NotifTelegramToken => (locale.cat_notifications, locale.settings_notif_telegram_token, {
                let t = &app.config.global_settings.notifications.telegram_bot_token;
                if t.is_empty() { locale.msg_not_defined.to_string() } else { format!("{}...", crate::tui::app::truncate_chars(t, 10)) }
            }, false),
            SettingsField::NotifTelegramChatId => (locale.cat_notifications, locale.settings_notif_telegram_chat, {
                let c = &app.config.global_settings.notifications.telegram_chat_id;
                if c.is_empty() { locale.msg_not_defined.to_string() } else { c.clone() }
            }, false),
            SettingsField::RetentionMode => (locale.cat_schedule_retention, locale.settings_retention_mode, app.config.global_settings.retention_mode.display(&app.config.global_settings.language).to_string(), true),
            SettingsField::GFSDaily => (locale.cat_schedule_retention, locale.settings_gfs_daily, app.config.global_settings.gfs_config.keep_daily.to_string(), false),
            SettingsField::GFSWeekly => (locale.cat_schedule_retention, locale.settings_gfs_weekly, app.config.global_settings.gfs_config.keep_weekly.to_string(), false),
            SettingsField::GFSMonthly => (locale.cat_schedule_retention, locale.settings_gfs_monthly, app.config.global_settings.gfs_config.keep_monthly.to_string(), false),
            SettingsField::DebugLog => (locale.cat_strategy, locale.settings_debug_log, if app.config.global_settings.debug_log { locale.yes.to_string() } else { locale.no.to_string() }, true),
        };
        display_fields.push((category, label.to_string(), value, is_toggle));
    }

    let mut lines = crate::tui::layout::field_list_lines(
        display_fields,
        app.settings.field,
        app.settings.editing,
        &app.settings.input,
        app.cursor_pos,
        locale,
        |i| {
            // Única diferença em relação ao formulário de job: a dica da senha de
            // recuperação, que depende de haver uma configurada.
            if matches!(visible_fields.get(i), Some(SettingsField::RecoveryPassphrase)) {
                Some(if crate::secrets::has_recovery_passphrase(&crate::system::get_data_dir()) {
                    locale.settings_recovery_passphrase_hint_set.to_string()
                } else {
                    locale.settings_recovery_passphrase_hint_unset.to_string()
                })
            } else {
                None
            }
        },
    );

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!("{} │ Ctrl+P: {}", locale.settings_footer, locale.cloud_title.trim()),
        Style::default().fg(COLOR_MUTED),
    )));

    let p = Paragraph::new(lines).block(block);
    f.render_widget(p, chunks[0]);
}
