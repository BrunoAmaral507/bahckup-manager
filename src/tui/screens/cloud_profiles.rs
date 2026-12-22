use crate::tui::app::handle_text_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::{Block, Borders, Paragraph, Table, Row, Cell, HighlightSpacing};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::{Style, Modifier};
use crate::tui::theme::*;
use ratatui::text::{Line, Span};
use ratatui::Frame;
use uuid::Uuid;

use crate::tui::app::{App, Screen, CloudProfileField, CloudProfileFormData};
use crate::models::{CloudProfile, CloudSettings};

pub fn handle_cloud_profiles_keys(app: &mut App, key: KeyEvent) {
    let code = key.code;

    match code {
        KeyCode::Esc => {
            app.refresh_startup_cache();
            app.screen = Screen::Settings;
        }
        KeyCode::Down => {
            let i = match app.profile_table_state.selected() {
                Some(i) => {
                    if i >= app.config.cloud_profiles.len().saturating_sub(1) { 0 } else { i + 1 }
                }
                None => 0,
            };
            app.profile_table_state.select(Some(i));
        }
        KeyCode::Up => {
            let i = match app.profile_table_state.selected() {
                Some(i) => {
                    if i == 0 { app.config.cloud_profiles.len().saturating_sub(1) } else { i - 1 }
                }
                None => 0,
            };
            app.profile_table_state.select(Some(i));
        }
        KeyCode::Char('a') | KeyCode::Char('A') => {
            app.profile_form = CloudProfileFormData::default();
            app.profile_field = 0;
            app.profile_editing = false;
            app.screen = Screen::CloudProfileForm(None);
        }
        KeyCode::Char('e') | KeyCode::Char('E') => {
            if let Some(i) = app.profile_table_state.selected() {
                if i < app.config.cloud_profiles.len() {
                    let profile = &app.config.cloud_profiles[i];
                    app.profile_form = CloudProfileFormData {
                        name: profile.name.clone(),
                        provider: profile.settings.provider.clone(),
                        bucket: profile.settings.bucket.clone(),
                        region: profile.settings.region.clone(),
                        endpoint: profile.settings.endpoint.clone(),
                        host: profile.settings.host.clone(),
                        port: profile.settings.port.to_string(),
                        access_key: profile.settings.access_key.clone(),
                        secret_key: profile.settings.secret_key.clone(),
                        refresh_token: profile.settings.refresh_token.clone(),
                    };
                    app.profile_field = 0;
                    app.profile_editing = false;
                    app.screen = Screen::CloudProfileForm(Some(i));
                }
            }
        }
        KeyCode::Delete => {
            if let Some(i) = app.profile_table_state.selected() {
                if i < app.config.cloud_profiles.len() {
                    app.screen = Screen::ConfirmDeleteCloudProfile(i);
                }
            }
        }
        _ => {}
    }
}

pub fn ui_cloud_profiles(f: &mut Frame, app: &mut App, locale: &crate::i18n::Locale) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Min(5), Constraint::Length(3)])
        .split(f.size());

    let header_labels = [locale.cloud_profiles_col_name, locale.cloud_profiles_col_provider, locale.cloud_profiles_col_host_bucket];
    let header_cells = header_labels.iter()
        .map(|h| Cell::from(*h).style(Style::default().fg(COLOR_PRIMARY)));
    let header = Row::new(header_cells).style(Style::default().add_modifier(Modifier::BOLD)).height(1).bottom_margin(1);

    let mut min_widths = [0u16; 3];
    let mut ideal_widths = [0u16; 3];
    for i in 0..3 {
        min_widths[i] = header_labels[i].chars().count() as u16 + 2;
        ideal_widths[i] = min_widths[i];
    }

    let mut row_items = Vec::new();

    for profile in &app.config.cloud_profiles {
        let host_or_bucket = if profile.settings.provider == crate::models::CloudProvider::S3 {
            profile.settings.bucket.clone()
        } else {
            profile.settings.host.clone()
        };

        let prov_str = profile.settings.provider.display().to_string();

        let cols = [
            profile.name.chars().count() as u16,
            prov_str.chars().count() as u16,
            host_or_bucket.chars().count() as u16,
        ];

        for i in 0..3 {
            ideal_widths[i] = ideal_widths[i].max(cols[i] + 2);
        }

        row_items.push(Row::new(vec![
            Cell::from(profile.name.clone()),
            Cell::from(prov_str),
            Cell::from(host_or_bucket),
        ]));
    }

    // Ensure a selection exists to prevent header shift
    if app.profile_table_state.selected().is_none() {
        app.profile_table_state.select(Some(0));
    }

    let table_width = chunks[0].width.saturating_sub(2);
    let constraints =
        crate::tui::layout::fit_column_widths(&ideal_widths, &min_widths, table_width, &[]);

    let table = Table::new(row_items, constraints)
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(locale.cloud_profiles_title))
    .highlight_style(Style::default().bg(COLOR_BG_HIGHLIGHT).add_modifier(Modifier::BOLD))
    .highlight_symbol(">> ")
    .highlight_spacing(HighlightSpacing::Always);

    f.render_stateful_widget(table, chunks[0], &mut app.profile_table_state);

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(" Esc", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.cloud_profiles_shortcut_back)),
        Span::styled("A", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.cloud_profiles_shortcut_add)),
        Span::styled("E", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.cloud_profiles_shortcut_edit)),
        Span::styled("DEL", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.cloud_profiles_shortcut_delete)),
    ]))
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(footer, chunks[1]);
}

pub fn handle_cloud_profile_form_keys(app: &mut App, key: KeyEvent, edit_index: Option<usize>, locale: &crate::i18n::Locale) {
    let code = key.code;

    if app.profile_editing {
        match code {
            KeyCode::Enter => {
                let val = app.profile_input.trim().to_string();
                let fields = get_visible_profile_fields(&app.profile_form);
                if let Some(field) = fields.get(app.profile_field) {
                    match field {
                        CloudProfileField::Name => app.profile_form.name = val,
                        CloudProfileField::Provider => app.profile_form.provider = app.profile_form.provider.next(),
                        CloudProfileField::Bucket => app.profile_form.bucket = val,
                        CloudProfileField::Region => app.profile_form.region = val,
                        CloudProfileField::Endpoint => app.profile_form.endpoint = val,
                        CloudProfileField::Host => app.profile_form.host = val,
                        CloudProfileField::Port => app.profile_form.port = val,
                        CloudProfileField::AccessKey => app.profile_form.access_key = val,
                        CloudProfileField::SecretKey => app.profile_form.secret_key = val,
                        CloudProfileField::RefreshToken => app.profile_form.refresh_token = val,
                    }
                }
                app.profile_editing = false;
            }
            KeyCode::Esc => app.profile_editing = false,
            code if code == KeyCode::F(2) || (code == KeyCode::Char('g') && key.modifiers.contains(KeyModifiers::CONTROL)) => {
                let val = app.profile_input.trim().to_string();
                let fields = get_visible_profile_fields(&app.profile_form);
                if let Some(field) = fields.get(app.profile_field) {
                    match field {
                        CloudProfileField::Name => app.profile_form.name = val,
                        CloudProfileField::Provider => app.profile_form.provider = app.profile_form.provider.next(),
                        CloudProfileField::Bucket => app.profile_form.bucket = val,
                        CloudProfileField::Region => app.profile_form.region = val,
                        CloudProfileField::Endpoint => app.profile_form.endpoint = val,
                        CloudProfileField::Host => app.profile_form.host = val,
                        CloudProfileField::Port => app.profile_form.port = val,
                        CloudProfileField::AccessKey => app.profile_form.access_key = val,
                        CloudProfileField::SecretKey => app.profile_form.secret_key = val,
                        CloudProfileField::RefreshToken => app.profile_form.refresh_token = val,
                    }
                }
                app.profile_editing = false;
                return handle_cloud_profile_form_keys(app, key, edit_index, locale);
            }
            other => { handle_text_key(&mut app.profile_input, &mut app.cursor_pos, other, key.modifiers); }
        }
        return;
    }

    let fields = get_visible_profile_fields(&app.profile_form);

    match code {
        KeyCode::Esc => app.screen = Screen::CloudProfiles,
        KeyCode::Down if app.profile_field < fields.len().saturating_sub(1) => {
            app.profile_field += 1;
        }
        KeyCode::Up if app.profile_field > 0 => {
            app.profile_field -= 1;
        }
        KeyCode::Left | KeyCode::Right => {
            if let Some(field) = fields.get(app.profile_field) {
                if *field == CloudProfileField::Provider {
                    app.profile_form.provider = if code == KeyCode::Left { app.profile_form.provider.prev() } else { app.profile_form.provider.next() };
                }
            }
        }
        KeyCode::Enter => {
            if let Some(field) = fields.get(app.profile_field) {
                if *field == CloudProfileField::Provider {
                    app.profile_form.provider = app.profile_form.provider.next();
                } else {
                    app.profile_input = match field {
                        CloudProfileField::Name => app.profile_form.name.clone(),
                        CloudProfileField::Bucket => app.profile_form.bucket.clone(),
                        CloudProfileField::Region => app.profile_form.region.clone(),
                        CloudProfileField::Endpoint => app.profile_form.endpoint.clone(),
                        CloudProfileField::Host => app.profile_form.host.clone(),
                        CloudProfileField::Port => app.profile_form.port.clone(),
                        CloudProfileField::AccessKey => app.profile_form.access_key.clone(),
                        CloudProfileField::SecretKey => app.profile_form.secret_key.clone(),
                        CloudProfileField::RefreshToken => app.profile_form.refresh_token.clone(),
                        _ => String::new(),
                    };
                    app.profile_editing = true;
                    app.cursor_pos = app.profile_input.chars().count();
                }
            }
        }
        KeyCode::F(2) => {
            let profile = CloudProfile {
                id: edit_index
                    .and_then(|i| app.config.cloud_profiles.get(i))
                    .map(|p| p.id.clone())
                    .unwrap_or_else(|| Uuid::new_v4().to_string()),
                name: app.profile_form.name.clone(),
                settings: CloudSettings {
                    enabled: true,
                    provider: app.profile_form.provider.clone(),
                    bucket: app.profile_form.bucket.clone(),
                    region: app.profile_form.region.clone(),
                    endpoint: app.profile_form.endpoint.clone(),
                    host: app.profile_form.host.clone(),
                    port: app.profile_form.port.parse::<u16>().unwrap_or(21),
                    access_key: app.profile_form.access_key.clone(),
                    secret_key: app.profile_form.secret_key.clone(),
                    refresh_token: app.profile_form.refresh_token.clone(),
                },
            };

            // H: mesmo motivo do formulário de job — índice guardado antes de um
            // recarregamento do config pode estar fora da lista atual.
            match edit_index.and_then(|i| app.config.cloud_profiles.get_mut(i)) {
                Some(slot) => *slot = profile,
                None => app.config.cloud_profiles.push(profile),
            }

            let result = app.config.save_merged();
            if app.saved(result) {
                app.screen = Screen::CloudProfiles;
            }
        }
        KeyCode::Char('g') if key.modifiers.contains(KeyModifiers::CONTROL) && app.profile_form.provider == crate::models::CloudProvider::GoogleDrive => {
            if app.profile_form.access_key.is_empty() || app.profile_form.secret_key.is_empty() {
                app.show_toast(locale.cloud_profile_toast_missing_gdrive_creds);
            } else {
                app.show_toast(locale.cloud_profile_toast_awaiting_oauth);
                let (tx, rx) = std::sync::mpsc::channel();
                app.oauth_rx = Some(rx);
                app.oauth_target = Some(edit_index);
                let client_id = app.profile_form.access_key.clone();
                let client_secret = app.profile_form.secret_key.clone();
                std::thread::spawn(move || {
                    let res = crate::backup::oauth::authorize_google_drive(&client_id, &client_secret);
                    let _ = tx.send(res);
                });
            }
        }
        _ => {}
    }
}

pub(crate) fn get_visible_profile_fields(form: &CloudProfileFormData) -> Vec<CloudProfileField> {
    let mut fields = vec![
        CloudProfileField::Name,
        CloudProfileField::Provider,
    ];

    match form.provider {
        crate::models::CloudProvider::S3 => {
            fields.push(CloudProfileField::Bucket);
            fields.push(CloudProfileField::Region);
            fields.push(CloudProfileField::Endpoint);
            fields.push(CloudProfileField::AccessKey);
            fields.push(CloudProfileField::SecretKey);
        }
        crate::models::CloudProvider::Ftp | crate::models::CloudProvider::Sftp => {
            fields.push(CloudProfileField::Host);
            fields.push(CloudProfileField::Port);
            fields.push(CloudProfileField::AccessKey);
            fields.push(CloudProfileField::SecretKey);
        }
        crate::models::CloudProvider::GoogleDrive => {
            fields.push(CloudProfileField::AccessKey);
            fields.push(CloudProfileField::SecretKey);
            fields.push(CloudProfileField::RefreshToken);
        }
    }
    fields
}

pub fn ui_cloud_profile_form(f: &mut Frame, app: &App, is_edit: bool, locale: &crate::i18n::Locale) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(100)].as_ref())
        .split(f.size());

    let title = if is_edit { locale.cloud_profile_form_title_edit } else { locale.cloud_profile_form_title_new };
    let mut footer_text = locale.cloud_profile_form_footer_default.to_string();
    if app.profile_form.provider == crate::models::CloudProvider::GoogleDrive {
        footer_text = locale.cloud_profile_form_footer_gdrive.to_string();
    }
    let block = Block::default()
        .title(format!("{} - {}", title, footer_text))
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_TEXT));

    let visible_fields = get_visible_profile_fields(&app.profile_form);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(""));

    for (i, field) in visible_fields.iter().enumerate() {
        let is_selected = i == app.profile_field;
        let arrow = if is_selected { "▸ " } else { "  " };
        let style = if is_selected {
            Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(COLOR_TEXT)
        };

        let (label, value, is_toggle) = match field {
            CloudProfileField::Name => (locale.cloud_profiles_col_name, app.profile_form.name.clone(), false),
            CloudProfileField::Provider => (locale.cloud_profiles_col_provider, app.profile_form.provider.display().to_string(), true),
            CloudProfileField::Bucket => (locale.cloud_profile_field_bucket, app.profile_form.bucket.clone(), false),
            CloudProfileField::Region => (locale.cloud_profile_field_region, app.profile_form.region.clone(), false),
            CloudProfileField::Endpoint => (locale.cloud_profile_field_endpoint, app.profile_form.endpoint.clone(), false),
            CloudProfileField::Host => (locale.cloud_profile_field_host, app.profile_form.host.clone(), false),
            CloudProfileField::Port => (locale.cloud_profile_field_port, app.profile_form.port.clone(), false),
            CloudProfileField::AccessKey => {
                if app.profile_form.provider == crate::models::CloudProvider::GoogleDrive {
                    (locale.cloud_profile_field_client_id, app.profile_form.access_key.clone(), false)
                } else {
                    (locale.cloud_profile_field_access_key, app.profile_form.access_key.clone(), false)
                }
            },
            CloudProfileField::SecretKey => {
                if app.profile_form.provider == crate::models::CloudProvider::GoogleDrive {
                    (locale.cloud_profile_field_client_secret, "*".repeat(app.profile_form.secret_key.len().min(16)), false)
                } else {
                    (locale.cloud_profile_field_secret_key, "*".repeat(app.profile_form.secret_key.len().min(16)), false)
                }
            },
            CloudProfileField::RefreshToken => (locale.cloud_profile_field_refresh_token, "*".repeat(app.profile_form.refresh_token.len().min(16)), false),
        };

        if is_selected && app.profile_editing {
            let (before, after) = App::split_at_cursor(&app.profile_input, app.cursor_pos);
            lines.push(Line::from(vec![
                Span::styled(format!("{}{}: ", arrow, label), style),
                Span::styled(
                    before,
                    Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::UNDERLINED),
                ),
                Span::styled("█", Style::default().fg(COLOR_SECONDARY)),
                Span::styled(
                    after,
                    Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::UNDERLINED),
                ),
            ]));
        } else {
            lines.push(Line::from(vec![
                Span::styled(format!("{}{}: ", arrow, label), style),
                Span::styled(
                    if value.is_empty() { locale.cloud_profile_empty_value.to_string() } else { value },
                    if is_toggle { Style::default().fg(COLOR_PRIMARY) } else { Style::default().fg(COLOR_SECONDARY) },
                ),
            ]));
        }
    }

    let p = Paragraph::new(lines).block(block);
    f.render_widget(p, chunks[0]);
}
