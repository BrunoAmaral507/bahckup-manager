use crate::tui::app::handle_text_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::Style;
use crate::tui::theme::*;
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::{App, Screen, JobField};

/// `retention::full_copy_every` for the values still being typed in the form.
fn full_copy_every(app: &App) -> u32 {
    let (data, global) = (&app.job.data, &app.config.global_settings);
    if data.use_global_limit {
        return crate::backup::retention::backups_kept(global.retention_mode, global.retention_limit, &global.gfs_config);
    }
    let number = |text: &str| text.trim().parse().unwrap_or(0);
    let gfs = crate::models::GFSConfig {
        keep_daily: number(&data.gfs_keep_daily),
        keep_weekly: number(&data.gfs_keep_weekly),
        keep_monthly: number(&data.gfs_keep_monthly),
    };
    crate::backup::retention::backups_kept(data.retention_mode, number(&data.retention_limit), &gfs)
}

/// Senha que o job do formulário usa de fato (mesma regra de `utils::job_encryption_key`).
fn chave_em_uso(app: &App) -> String {
    let data = &app.job.data;
    if data.use_global_encryption || data.encryption_key.is_empty() {
        app.config.global_settings.encryption_key.clone()
    } else {
        data.encryption_key.clone()
    }
}

fn save_and_close(app: &mut App, edit_index: Option<usize>, locale: &crate::i18n::Locale) {
    if app.save_job_form(edit_index) {
        app.sync_selected_jobs();
        app.show_toast(locale.msg_save_success);
        app.screen = Screen::Dashboard;
    }
}

pub fn handle_job_form_keys(app: &mut App, key: KeyEvent, edit_index: Option<usize>) {
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    // Fora da edição de texto, onde Ctrl+O não tem outro uso.
    let key = if app.job.editing { key } else { super::ctrl_o_abre_pasta(key) };
    let code = key.code;
    let modifiers = key.modifiers;

    if app.job.editing {
        if code == KeyCode::F(2) {
            if !app.apply_job_input() {
                return;
            }
            app.job.editing = false;
            save_and_close(app, edit_index, locale);
            return;
        }
        match code {
            KeyCode::Enter => {
                let chave_antiga = chave_em_uso(app);
                app.show_toast(locale.msg_update_temp);
                if !app.apply_job_input() {
                    return;
                }
                app.job.editing = false;
                let chave_nova = chave_em_uso(app);
                app.avisar_troca_de_senha(&chave_antiga, &chave_nova);
            }
            KeyCode::Esc => app.job.editing = false,
            KeyCode::Char('g') | KeyCode::Char('G') if modifiers.contains(KeyModifiers::CONTROL) => {
                match app.current_job_field() {
                    JobField::DestinationPath => app.job.data.use_global_dest = true,
                    JobField::Interval => app.job.data.use_global_interval = true,
                    JobField::Retention => app.job.data.use_global_limit = true,
                    JobField::EncryptionKey => app.job.data.use_global_encryption = true,
                    JobField::Format => app.job.data.use_global_compression = true,
                    JobField::CloudFolderName => app.job.data.use_global_cloud_folder = true,
                    _ => {}
                }
                app.job.editing = false;
                app.show_toast(locale.msg_global_restored);
            }
            other => { handle_text_key(&mut app.job.input, &mut app.cursor_pos, other, modifiers); }
        }
    } else {
        match code {
            KeyCode::Esc => app.screen = Screen::Dashboard,
            KeyCode::Down
                if app.job.field < app.job_field_count() - 1 => {
                    app.job.field += 1;
                }
            KeyCode::Up
                if app.job.field > 0 => {
                    app.job.field -= 1;
                }
            KeyCode::Left | KeyCode::Right => {
                match app.current_job_field() {
                    JobField::Format |
                    JobField::Mode |
                    JobField::ScheduleMode |
                    JobField::SendToCloud |
                    JobField::UploadMode |
                    JobField::EnableNotifications |
                    JobField::RetentionMode |
                    JobField::UseVss => {
                        app.show_toast(locale.msg_update_temp);
                        app.apply_job_toggle(code == KeyCode::Left);
                    }
                    _ => {}
                }
            }
            KeyCode::Enter => {
                if modifiers.contains(KeyModifiers::CONTROL) {
                    match app.current_job_field() {
                        JobField::SourcePath => {
                            if let Some(folder) = super::dialogo(app, || rfd::FileDialog::new().pick_folder()) {
                                app.job.data.source_path = folder.to_string_lossy().to_string();
                                if app.job.data.name.is_empty() {
                                    if let Some(name) = folder.file_name() {
                                        app.job.data.name = name.to_string_lossy().to_string();
                                    }
                                }
                            }
                        }
                        JobField::DestinationPath => {
                            if let Some(folder) = super::dialogo(app, || rfd::FileDialog::new().pick_folder()) {
                                app.job.data.destination_path = folder.to_string_lossy().to_string();
                                app.job.data.use_global_dest = false;
                                if app.job.data.name.is_empty() {
                                    if let Some(name) = folder.file_name() {
                                        app.job.data.name = name.to_string_lossy().to_string();
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                } else {
                    match app.current_job_field() {
                        JobField::Format |
                        JobField::Mode |
                        JobField::ScheduleMode |
                        JobField::SendToCloud |
                        JobField::UploadMode |
                        JobField::EnableNotifications |
                        JobField::UseVss => {
                            let old_field = app.current_job_field();
                            app.apply_job_input();
                            let new_fields = app.visible_job_fields();
                            if let Some(pos) = new_fields.iter().position(|f| *f == old_field) {
                                app.job.field = pos;
                            } else {
                                app.job.field = app.job.field.min(new_fields.len().saturating_sub(1));
                            }
                        },
                        _ => {
                            app.job.input = app.get_job_field_value();
                            app.cursor_pos = app.job.input.chars().count();
                            app.job.editing = true;
                        }
                    }
                }
            }

            KeyCode::F(2) => {
                save_and_close(app, edit_index, locale);
            }
            KeyCode::Char('g') | KeyCode::Char('G') if modifiers.contains(KeyModifiers::CONTROL) => {
                match app.current_job_field() {
                    JobField::DestinationPath => app.job.data.use_global_dest = true,
                    JobField::Interval => app.job.data.use_global_interval = true,
                    JobField::Retention => app.job.data.use_global_limit = true,
                    JobField::EncryptionKey => app.job.data.use_global_encryption = true,
                    JobField::CloudFolderName => app.job.data.use_global_cloud_folder = true,
                    JobField::UploadMode => app.job.data.use_global_upload_mode = true,
                    JobField::Format => app.job.data.use_global_compression = true,
                    _ => {}
                }
                app.show_toast(locale.msg_global_restored);
            }
            _ => {}
        }
    }
}

pub fn ui_job_form(f: &mut Frame, app: &App, title: &str, locale: &crate::i18n::Locale) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(100)].as_ref())
        .split(f.size());

    let block = Block::default()
        .title(format!(" {} - ESC | F2 ", title))
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_TEXT));

    let visible_fields = app.visible_job_fields();
    let mut display_fields: Vec<(&str, String, String, bool)> = Vec::new();

    for field in visible_fields {
        match field {
            JobField::Name => display_fields.push((locale.cat_general, locale.form_name.to_string(), app.job.data.name.clone(), false)),
            JobField::SourcePath => display_fields.push((locale.cat_general, locale.form_source.to_string(), app.job.data.source_path.clone(), false)),
            JobField::DestinationPath => display_fields.push((locale.cat_general, locale.form_destination.to_string(), if app.job.data.use_global_dest { format!("{} - Global", app.config.global_settings.destination) } else { app.job.data.destination_path.clone() }, false)),
            
            JobField::Mode => display_fields.push((locale.cat_strategy, "Modo / Estratégia".to_string(), {
                let mut modo = app.job.data.backup_mode.display(&app.config.global_settings.language).to_string();
                let every = full_copy_every(app);
                if app.job.data.backup_mode == crate::models::BackupMode::IncrementalFile && every > 0 {
                    modo = format!("{} ({})", modo, locale.full_copy_every.replace("{}", &every.to_string()));
                }
                let cifra = app.job.data.backup_mode == crate::models::BackupMode::DeduplicatedBlock;
                if cifra || chave_em_uso(app).is_empty() { modo } else { format!("{} {}", modo, locale.msg_mode_not_encrypted) }
            }, true)),
            JobField::Format => {
                if app.job.data.backup_mode == crate::models::BackupMode::DeduplicatedBlock {
                    let text = if app.job.data.use_global_compression {
                        format!("{} - Global", if app.config.global_settings.enable_compression { locale.yes } else { locale.no })
                    } else {
                        if app.job.data.enable_compression { locale.yes.to_string() } else { locale.no.to_string() }
                    };
                    display_fields.push((locale.cat_strategy, locale.form_compression.to_string(), text, true))
                } else {
                    let text = app.job.data.backup_format.display(&app.config.global_settings.language).to_string();
                    display_fields.push((locale.cat_strategy, locale.form_format.to_string(), text, true))
                }
            },
            JobField::ExcludeRules => display_fields.push((locale.cat_strategy, locale.form_exclude_rules.to_string(), if app.job.data.exclude_rules.is_empty() { locale.msg_empty.to_string() } else { app.job.data.exclude_rules.clone() }, false)),
            JobField::UseVss => display_fields.push((locale.cat_strategy, locale.form_use_vss.to_string(), app.job.data.vss_option.display(app.config.global_settings.use_vss, locale), true)),
            
            JobField::Retention => display_fields.push((locale.cat_schedule_retention, locale.form_retention.to_string(), if app.job.data.use_global_limit { format!("{} - Global", app.config.global_settings.retention_limit) } else { app.job.data.retention_limit.to_string() }, false)),
            JobField::ScheduleMode => display_fields.push((locale.cat_schedule_retention, locale.form_schedule_mode.to_string(), app.job.data.schedule_mode.display(&app.config.global_settings.language).to_string(), true)),
            JobField::Interval => display_fields.push((locale.cat_schedule_retention, locale.form_interval.to_string(), if app.job.data.use_global_interval { format!("{} - Global", crate::tui::app::format_duration_friendly(app.config.global_settings.interval_seconds)) } else { crate::tui::app::format_duration_friendly(app.job.data.interval_seconds) }, false)),
            JobField::CronExpression => display_fields.push((locale.cat_schedule_retention, locale.form_cron_expression.to_string(), app.job.data.cron_expression.clone(), false)),
            
            JobField::EncryptionKey => display_fields.push((locale.cat_security_cloud, locale.form_encryption_key.to_string(), if app.job.data.use_global_encryption { "Global".to_string() } else if app.job.data.encryption_key.is_empty() { locale.msg_empty.to_string() } else { "*".repeat(app.job.data.encryption_key.len().min(16)) }, false)),
            JobField::CloudFolderName => display_fields.push((locale.cat_general, locale.form_cloud_folder.to_string(), if app.job.data.use_global_cloud_folder { format!("{} - Global", app.config.global_settings.cloud_folder_name) } else if app.job.data.cloud_folder_name.is_empty() { locale.msg_not_defined.to_string() } else { app.job.data.cloud_folder_name.clone() }, false)),
            JobField::UploadMode => display_fields.push((locale.cat_security_cloud, locale.form_upload_mode.to_string(), if app.job.data.use_global_upload_mode { format!("{} - Global", app.config.global_settings.upload_mode.display(&app.config.global_settings.language)) } else { app.job.data.upload_mode.display(&app.config.global_settings.language).to_string() }, true)),
            JobField::EnableNotifications => display_fields.push((locale.cat_security_cloud, locale.form_enable_notifications.to_string(), if app.job.data.enable_notifications { locale.yes.to_string() } else { locale.no.to_string() }, true)),
            JobField::SendToCloud => display_fields.push((locale.cat_security_cloud, locale.form_send_to_cloud.to_string(), app.job.data.cloud_option.display(&app.config.global_settings.global_cloud_profile, &app.config.cloud_profiles), true)),
            JobField::RetentionMode => display_fields.push((locale.cat_schedule_retention, locale.settings_retention_mode.to_string(), app.job.data.retention_mode.display(&app.config.global_settings.language).to_string(), true)),
            JobField::GFSDaily => display_fields.push((locale.cat_schedule_retention, locale.form_gfs_daily.to_string(), app.job.data.gfs_keep_daily.clone(), false)),
            JobField::GFSWeekly => display_fields.push((locale.cat_schedule_retention, locale.form_gfs_weekly.to_string(), app.job.data.gfs_keep_weekly.clone(), false)),
            JobField::GFSMonthly => display_fields.push((locale.cat_schedule_retention, locale.form_gfs_monthly.to_string(), app.job.data.gfs_keep_monthly.clone(), false)),
        }
    }

    let mut lines = crate::tui::layout::field_list_lines(
        display_fields,
        app.job.field,
        app.job.editing,
        &app.job.input,
        app.cursor_pos,
        locale,
        |_| None,
    );

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        locale.form_footer,
        Style::default().fg(COLOR_MUTED),
    )));

    let p = Paragraph::new(lines).block(block);
    f.render_widget(p, chunks[0]);
}
