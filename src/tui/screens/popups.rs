use crossterm::event::{KeyCode, KeyEvent};
use ratatui::widgets::{Block, Borders, Paragraph, Clear};
use ratatui::layout::{Rect, Alignment};
use ratatui::style::{Style, Color, Modifier};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::App;
use crate::tui::theme::*;
use crate::i18n::Locale;

pub fn ui_help_popup(f: &mut Frame, locale: &Locale) {
    let area = f.size();
    let popup_area = Rect {
        x: area.width.saturating_sub(60) / 2,
        y: area.height.saturating_sub(29) / 2,
        width: 60.min(area.width),
        height: 29.min(area.height),
    };
    let block = Block::default()
        .title(format!(" {} / {} ", locale.help_title, locale.shortcut_config))
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_BG_HIGHLIGHT).fg(COLOR_TEXT));
        
    let text = vec![
        Line::from(vec![Span::styled(format!("{}:", locale.help_nav), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))]),
        Line::from(vec![Span::raw(format!("  ↑↓     : {}", locale.shortcut_nav))]),
        Line::from(vec![Span::raw(format!("  Q      : {}", locale.shortcut_quit))]),
        Line::from(""),
        Line::from(vec![Span::styled(format!("{}:", locale.help_sel), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))]),
        Line::from(vec![Span::raw(format!("  {:<7}: {}", locale.key_space, locale.shortcut_sel))]),
        Line::from(vec![Span::raw(format!("  Ctrl+A / * : {}", locale.shortcut_sel_all))]),
        Line::from(""),
        Line::from(vec![Span::styled(format!("{}:", locale.help_actions), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))]),
        Line::from(vec![Span::raw(format!("  Enter  : {}", locale.shortcut_play_pause))]),
        Line::from(vec![Span::raw(format!("  R      : {}", locale.shortcut_run))]),
        Line::from(vec![Span::raw(format!("  Shift+R: {}", locale.shortcut_dry_run))]),
        Line::from(vec![Span::raw(format!("  A      : {}", locale.shortcut_add))]),
        Line::from(vec![Span::raw(format!("  E      : {}", locale.shortcut_edit))]),
        Line::from(vec![Span::raw(format!("  DEL    : {}", locale.shortcut_delete))]),
        Line::from(vec![Span::raw(format!("  F5     : {}", locale.shortcut_restore))]),
        Line::from(vec![Span::raw(format!("  V      : {}", locale.cat_verify))]),
        Line::from(""),
        Line::from(vec![Span::styled(format!("{}:", locale.help_tools), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))]),
        Line::from(vec![Span::raw(format!("  O      : {}", locale.shortcut_source))]),
        Line::from(vec![Span::raw(format!("  Shift+O: {}", locale.shortcut_destination))]),
        Line::from(vec![Span::raw(format!("  Ctrl+F : {}", locale.shortcut_search))]),
        Line::from(vec![Span::raw(format!("  C      : {}", locale.shortcut_config))]),
        Line::from(vec![Span::raw(format!("  L      : {}", locale.shortcut_logs))]),
        Line::from(vec![Span::raw(format!("  Ctrl+P : {}", locale.cloud_title.trim()))]),
        Line::from(vec![Span::raw(format!("  F2 / Ctrl+S : {}", locale.shortcut_save))]),
    ];

    let p = Paragraph::new(text).block(block);
    f.render_widget(Clear, popup_area);
    f.render_widget(p, popup_area);
}

pub fn ui_verify_popup(f: &mut Frame, report: &crate::backup::verify::VerifyReport, locale: &Locale) {
    let area = f.size();
    let popup_area = Rect {
        x: area.width.saturating_sub(60) / 2,
        y: area.height.saturating_sub(16) / 2,
        width: 60.min(area.width),
        height: 16.min(area.height),
    };

    let is_healthy = report.is_healthy();
    let border_color = if is_healthy { COLOR_SUCCESS } else { COLOR_DANGER };
    
    let block = Block::default()
        .title(format!(" 🔍 {}: {} ", locale.cat_verify, report.job_name))
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_BG_HIGHLIGHT).fg(border_color));

    let status_text = if is_healthy { locale.status_healthy } else { locale.status_corrupt };
    let status_color = if is_healthy { COLOR_SUCCESS } else { COLOR_DANGER };

    let duration = if report.duration_ms >= 1000 {
        format!("{:.1}s", report.duration_ms as f64 / 1000.0)
    } else {
        format!("{}ms", report.duration_ms)
    };

    let text = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw(format!("  {}: ", locale.verify_blocks)),
            Span::styled(format!("{}", report.total_blocks), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::raw(format!("  {}:          ", locale.verify_ok)),
            Span::styled(format!("{}", report.ok_blocks), Style::default().fg(COLOR_SUCCESS)),
        ]),
        Line::from(vec![
            Span::raw(format!("  {}: ", locale.verify_corrupt)),
            Span::styled(format!("{}", report.corrupt_blocks.len()), Style::default().fg(if report.corrupt_blocks.is_empty() { COLOR_SUCCESS } else { COLOR_DANGER })),
        ]),
        Line::from(vec![
            Span::raw(format!("  {}:    ", locale.verify_missing)),
            Span::styled(format!("{}", report.missing_blocks.len()), Style::default().fg(if report.missing_blocks.is_empty() { COLOR_SUCCESS } else { COLOR_DANGER })),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw(format!("  {}: ", locale.verify_status)),
            Span::styled(status_text, Style::default().fg(status_color).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::raw(format!("  {}: ", locale.verify_time)),
            Span::styled(duration, Style::default().fg(COLOR_MUTED)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("          [{}/{} {}]", locale.key_enter, locale.key_esc, locale.shortcut_close.to_lowercase()), Style::default().fg(COLOR_MUTED)),
        ]),
    ];

    let p = Paragraph::new(text).block(block);
    f.render_widget(Clear, popup_area);
    f.render_widget(p, popup_area);
}

pub fn ui_toast(f: &mut Frame, msg: &str) {
    let area = f.size();
    // H: a largura precisa caber na tela. Sem o clamp, qualquer aviso mais largo que o
    // terminal (o de OAuth em tui/mod.rs tem 78 caracteres — já estoura numa janela de 80
    // colunas) fazia o ratatui escrever fora do buffer e derrubar a TUI com o terminal
    // ainda em raw mode, deixando o shell do usuário inutilizável.
    if area.width < 8 || area.height < 4 {
        return;
    }
    let length = msg.chars().count() as u16;
    let toast_len = (length + 4).min(area.width);
    // A long message, such as the reason of an error, takes more lines instead of being cut.
    let lines = (length / toast_len.saturating_sub(8).max(1) + 1).min(area.height - 3);
    let x = area.width.saturating_sub(toast_len + 2);
    let toast_area = Rect {
        x,
        y: area.height.saturating_sub(lines + 3),
        width: toast_len.min(area.width - x),
        height: lines + 2,
    };
    
    let block = Block::default()
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_SUCCESS).fg(Color::Black));
    
    let p = Paragraph::new(msg.to_string())
        .block(block)
        .wrap(ratatui::widgets::Wrap { trim: true })
        .alignment(Alignment::Center);

    f.render_widget(Clear, toast_area);
    f.render_widget(p, toast_area);
}

/// Something that failed while the user may have been away: stays until a key closes it.
pub fn ui_failure(f: &mut Frame, msg: &str, locale: &crate::i18n::Locale) {
    let block = Block::default()
        .title(format!(" {} ", locale.msg_error))
        .title_bottom(format!(" [{}/{}] {} ", locale.key_enter, locale.key_esc, locale.shortcut_close))
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_DANGER).fg(COLOR_TEXT));
    let area = f.size();
    let (width, height) = (area.width.min(76), area.height.min(16));
    let popup = Rect { x: (area.width - width) / 2, y: (area.height - height) / 2, width, height };
    f.render_widget(Clear, popup);
    f.render_widget(Paragraph::new(msg).block(block).wrap(ratatui::widgets::Wrap { trim: true }), popup);
}

pub fn handle_confirm_delete_keys(app: &mut crate::tui::app::App, key: crossterm::event::KeyCode, mode: crate::tui::app::DeleteMode, step: u8) {
    match key {
        crossterm::event::KeyCode::Esc | crossterm::event::KeyCode::Char('n') | crossterm::event::KeyCode::Char('N') => {
            app.screen = crate::tui::app::Screen::Dashboard;
        }
        crossterm::event::KeyCode::Enter | crossterm::event::KeyCode::Char('y') | crossterm::event::KeyCode::Char('Y') => {
            match mode {
                crate::tui::app::DeleteMode::Single(real_idx) => {
                    if real_idx < app.config.jobs.len() {
                        app.config.jobs.remove(real_idx);
                        let result = app.config.save_merged();
                        app.saved(result);
                        app.sync_selected_jobs();
                        let new_filtered = app.filtered_indices();
                        if new_filtered.is_empty() {
                            app.table_state.select(None);
                        } else if let Some(table_idx) = app.table_state.selected() {
                            if table_idx >= new_filtered.len() {
                                app.table_state.select(Some(new_filtered.len() - 1));
                            }
                        }
                    }
                    app.screen = crate::tui::app::Screen::Dashboard;
                }
                crate::tui::app::DeleteMode::Multiple(indices) => {
                    if step == 1 {
                        app.screen = crate::tui::app::Screen::ConfirmDelete(crate::tui::app::DeleteMode::Multiple(indices), 2);
                    } else {
                        let mut to_remove = indices.clone();
                        to_remove.sort_unstable_by(|a, b| b.cmp(a));
                        for idx in to_remove {
                            if idx < app.config.jobs.len() {
                                app.config.jobs.remove(idx);
                            }
                        }
                        let result = app.config.save_merged();
                        app.saved(result);
                        app.sync_selected_jobs();
                        app.selected_jobs.iter_mut().for_each(|s| *s = false);
                        app.table_state.select(Some(0));
                        app.screen = crate::tui::app::Screen::Dashboard;
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn ui_confirm_delete(f: &mut Frame, jobs: &[crate::models::JobConfig], mode: &crate::tui::app::DeleteMode, step: u8, locale: &crate::i18n::Locale) {
    let (mut msg, indices) = match mode {
        crate::tui::app::DeleteMode::Single(i) => (format!("{}{}", locale.confirm_delete_single, locale.confirm_yes_no), std::slice::from_ref(i)),
        crate::tui::app::DeleteMode::Multiple(indices) if step == 1 => (
            format!("{}{}{}{}", locale.confirm_delete_multiple_prefix, indices.len(), locale.confirm_delete_multiple_suffix, locale.confirm_yes_no),
            &indices[..],
        ),
        crate::tui::app::DeleteMode::Multiple(indices) => (format!("{}{}", locale.confirm_delete_final, locale.confirm_final_yes_no), &indices[..]),
    };
    // Which jobs, not only how many. The question stays first: it must fit in a small window.
    let room = (f.size().height as usize).saturating_sub(9).clamp(1, 15);
    let names: Vec<&str> = indices.iter().filter_map(|&i| jobs.get(i)).map(|j| j.name.as_str()).collect();
    msg.push('\n');
    for name in names.iter().take(room) {
        msg.push('\n');
        msg.push_str(name);
    }
    if names.len() > room {
        msg.push_str(&format!("\n(+{})", names.len() - room));
    }

    let block = Block::default()
        .title(locale.confirm_delete_title)
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_DANGER).fg(COLOR_TEXT));
    
    let rows = msg.lines().count() as u16 + 2;
    let p = Paragraph::new(msg)
        .block(block)
        .alignment(ratatui::layout::Alignment::Center);

    let width = f.size().width;
    let height = f.size().height;
    let area = ratatui::layout::Rect::new(
        width.saturating_sub(50) / 2,
        height.saturating_sub(rows) / 2,
        50.min(width),
        rows.min(height),
    );
    f.render_widget(Clear, area);
    f.render_widget(p, area);
}

pub fn handle_confirm_delete_logs_keys(app: &mut crate::tui::app::App, key: crossterm::event::KeyCode, mode: crate::tui::app::LogDeleteMode) {
    match key {
        crossterm::event::KeyCode::Esc | crossterm::event::KeyCode::Char('n') | crossterm::event::KeyCode::Char('N') => {
            app.screen = crate::tui::app::Screen::Logs;
        }
        crossterm::event::KeyCode::Enter | crossterm::event::KeyCode::Char('y') | crossterm::event::KeyCode::Char('Y') => {
            match mode {
                crate::tui::app::LogDeleteMode::Single(id) => {
                    let _ = crate::database::delete_log(id);
                }
                crate::tui::app::LogDeleteMode::Filtered(ids) => {
                    let _ = crate::database::delete_logs(&ids);
                }
                crate::tui::app::LogDeleteMode::All => {
                    let _ = crate::database::clear_all_logs();
                }
            }
            app.reload_logs();
            app.db_logs_state.select(Some(0));
            app.screen = crate::tui::app::Screen::Logs;
        }
        _ => {}
    }
}

pub fn ui_confirm_delete_logs(f: &mut Frame, mode: &crate::tui::app::LogDeleteMode, locale: &crate::i18n::Locale) {
    let msg = match mode {
        crate::tui::app::LogDeleteMode::Single(_) => format!("Excluir este registro de log?{}", locale.confirm_yes_no),
        crate::tui::app::LogDeleteMode::Filtered(ids) => format!("Excluir {} registro(s) de log filtrados?{}", ids.len(), locale.confirm_yes_no),
        crate::tui::app::LogDeleteMode::All => format!("Excluir TODOS os registros de log? Esta ação não pode ser desfeita.{}", locale.confirm_yes_no),
    };

    let block = Block::default()
        .title(locale.confirm_delete_title)
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_DANGER).fg(COLOR_TEXT));

    let p = Paragraph::new(msg)
        .block(block)
        .alignment(ratatui::layout::Alignment::Center)
        .wrap(ratatui::widgets::Wrap { trim: true });

    let width = f.size().width;
    let height = f.size().height;
    let area = ratatui::layout::Rect::new(
        width.saturating_sub(50) / 2,
        height.saturating_sub(7) / 2,
        50.min(width),
        7.min(height),
    );
    f.render_widget(Clear, area);
    f.render_widget(p, area);
}

pub fn handle_confirm_delete_cloud_profile_keys(app: &mut crate::tui::app::App, key: crossterm::event::KeyCode, index: usize, locale: &crate::i18n::Locale) {
    match key {
        crossterm::event::KeyCode::Esc | crossterm::event::KeyCode::Char('n') | crossterm::event::KeyCode::Char('N') => {
            app.screen = crate::tui::app::Screen::CloudProfiles;
        }
        crossterm::event::KeyCode::Enter | crossterm::event::KeyCode::Char('y') | crossterm::event::KeyCode::Char('Y') => {
            if index < app.config.cloud_profiles.len() {
                app.config.cloud_profiles.remove(index);
                let result = app.config.save_merged();
                if app.saved(result) {
                    app.show_toast(locale.cloud_profile_toast_deleted);
                }
            }
            app.screen = crate::tui::app::Screen::CloudProfiles;
        }
        _ => {}
    }
}

pub fn ui_confirm_delete_cloud_profile(f: &mut Frame, app: &crate::tui::app::App, index: usize, locale: &crate::i18n::Locale) {
    let name = app.config.cloud_profiles.get(index).map(|p| p.name.as_str()).unwrap_or("?");
    // H: perfis podem estar em uso por jobs (JobCloudOption::Profile ou o perfil de
    // nuvem global) — avisar explicitamente, já que excluir não atualiza esses jobs.
    let in_use = app.config.jobs.iter().any(|j| matches!(&j.cloud_option, crate::models::JobCloudOption::Profile(id) if Some(id) == app.config.cloud_profiles.get(index).map(|p| &p.id)))
        || (app.config.global_settings.global_cloud_profile.as_deref() == app.config.cloud_profiles.get(index).map(|p| p.id.as_str()));

    let mut msg = locale.cloud_profile_confirm_delete_msg.replace("{}", name);
    if in_use {
        msg.push_str(locale.cloud_profile_confirm_delete_in_use);
    }
    msg.push_str(locale.confirm_yes_no);

    let block = Block::default()
        .title(locale.confirm_delete_title)
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_DANGER).fg(COLOR_TEXT));

    let p = Paragraph::new(msg)
        .block(block)
        .alignment(ratatui::layout::Alignment::Center)
        .wrap(ratatui::widgets::Wrap { trim: true });

    let width = f.size().width;
    let height = f.size().height;
    let area = ratatui::layout::Rect::new(
        width.saturating_sub(56) / 2,
        height.saturating_sub(8) / 2,
        56.min(width),
        8.min(height),
    );
    f.render_widget(Clear, area);
    f.render_widget(p, area);
}

pub fn ui_dry_run_popup(f: &mut Frame, report: &crate::backup::DryRunReport, locale: &crate::i18n::Locale) {
    let area = f.size();
    let popup_area = Rect {
        x: area.width.saturating_sub(60) / 2,
        y: area.height.saturating_sub(18) / 2,
        width: 60.min(area.width),
        height: 18.min(area.height),
    };

    let block = Block::default()
        .title(format!(" {}: {} ", locale.dry_run_title_prefix, report.job_name))
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_BG_HIGHLIGHT).fg(COLOR_TEXT));

    let mb = report.total_bytes_to_copy as f64 / 1_048_576.0;
    let unit = locale.dry_run_files_unit;

    let next_full = match report.next_full_in {
        Some(0) => format!("  {}", locale.dry_run_full_now),
        Some(n) => format!("  {} {}", locale.dry_run_full_in, n),
        None => String::new(),
    };
    let text = vec![
        Line::from(""),
        Line::from(vec![Span::styled(format!("  {}", locale.dry_run_heading), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))]),
        Line::from("  ──────────────────────────────────────"),
        Line::from(vec![Span::raw(format!("  {} {} {}", locale.dry_run_new_files, report.new_files.len(), unit))]),
        Line::from(vec![Span::raw(format!("  {} {} {}", locale.dry_run_modified_files, report.modified_files.len(), unit))]),
        Line::from(vec![Span::raw(format!("  {} {} {}", locale.dry_run_deleted_files, report.deleted_files.len(), unit))]),
        Line::from("  ──────────────────────────────────────"),
        Line::from(vec![Span::raw(format!("  {} {:.2} MB", locale.dry_run_total_to_copy, mb))]),
        Line::from(""),
        Line::from(vec![Span::raw(format!("  {} {:.1} {}", locale.dry_run_estimated_time, report.estimated_duration_secs, locale.dry_run_seconds_unit))]),
        Line::from(next_full),
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("          {}", locale.dry_run_footer), Style::default().fg(COLOR_MUTED)),
        ]),
    ];

    let p = Paragraph::new(text).block(block);
    f.render_widget(Clear, popup_area);
    f.render_widget(p, popup_area);
}

pub fn ui_warning(f: &mut Frame, _app: &crate::tui::app::App, locale: &crate::i18n::Locale) {
    let area = f.size();
    let popup_area = Rect {
        x: area.width.saturating_sub(70) / 2,
        y: area.height.saturating_sub(18) / 2,
        width: 70.min(area.width),
        height: 19.min(area.height),
    };

    let block = Block::default()
        .title(locale.warning_title)
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_DANGER).fg(COLOR_TEXT));

    let mut text = vec![
        Line::from(""),
        Line::from(vec![Span::styled(locale.warning_heading, Style::default().add_modifier(Modifier::BOLD))]),
        Line::from(""),
    ];
    text.extend(locale.warning_body_1.split('\n').map(Line::from));
    text.push(Line::from(""));
    text.extend(locale.warning_body_2.split('\n').map(Line::from));
    text.push(Line::from(""));
    text.push(Line::from(""));
    text.push(Line::from(vec![Span::styled(locale.warning_footer, Style::default().add_modifier(Modifier::BOLD))]));

    let p = Paragraph::new(text).block(block).alignment(Alignment::Center);
    f.render_widget(Clear, popup_area);
    f.render_widget(p, popup_area);
}

pub fn handle_warning_keys(app: &mut crate::tui::app::App, key: crossterm::event::KeyCode) {
    match key {
        crossterm::event::KeyCode::Enter |
        crossterm::event::KeyCode::Char('n') | crossterm::event::KeyCode::Char('N') => {
            app.config.global_settings.last_seen_version = env!("CARGO_PKG_VERSION").to_string();
            let result = app.config.save_merged();
            app.saved(result);
            let _ = std::fs::remove_file(crate::system::marcador_primeira_execucao());
            app.screen = crate::tui::app::Screen::Dashboard;
        }
        crossterm::event::KeyCode::Esc => {
            // Apenas fecha sem salvar — popup reaparecerá na próxima execução
            app.screen = crate::tui::app::Screen::Dashboard;
        }
        _ => {}
    }
}

/// M: era uma sétima cópia do mesmo tratamento de teclas de texto; agora só repassa para
/// o helper compartilhado. Devolve `true` quando a tecla pertencia ao campo.
fn edit_password_field(input: &mut String, cursor_pos: &mut usize, key: &KeyEvent) -> bool {
    !matches!(
        crate::tui::app::handle_text_key(input, cursor_pos, key.code, key.modifiers),
        crate::tui::app::TextEdit::Ignored
    )
}

fn ui_password_popup(f: &mut Frame, title: &str, body_lines: Vec<Line<'static>>, input: &str, cursor_pos: usize, error: Option<&str>, footer: &str) {
    let area = f.size();
    let width = 60u16.min(area.width);
    let height = (body_lines.len() as u16 + 6 + if error.is_some() { 1 } else { 0 }).min(area.height);
    let popup_area = Rect {
        x: area.width.saturating_sub(width) / 2,
        y: area.height.saturating_sub(height) / 2,
        width,
        height,
    };

    let block = Block::default()
        .title(format!(" {} ", title))
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_TEXT));

    let mut lines = body_lines;
    lines.push(Line::from(""));

    let masked = "*".repeat(input.chars().count());
    let (before, after) = App::split_at_cursor(&masked, cursor_pos);
    lines.push(Line::from(vec![
        Span::styled("> ", Style::default().fg(COLOR_PRIMARY)),
        Span::styled(before.to_string(), Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::UNDERLINED)),
        Span::styled("█", Style::default().fg(COLOR_SECONDARY)),
        Span::styled(after.to_string(), Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::UNDERLINED)),
    ]));

    if let Some(err) = error {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(err.to_string(), Style::default().fg(COLOR_DANGER))));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(footer.to_string(), Style::default().fg(COLOR_MUTED))));

    let p = Paragraph::new(lines).block(block).wrap(ratatui::widgets::Wrap { trim: true });
    f.render_widget(Clear, popup_area);
    f.render_widget(p, popup_area);
}

pub fn handle_unlock_secrets_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.unlock_secrets = crate::tui::app::UnlockSecretsState::default();
            app.screen = app.post_unlock_screen();
        }
        KeyCode::Enter => {
            let passphrase = app.unlock_secrets.input.clone();
            let data_dir = crate::system::get_data_dir();
            match crate::secrets::unlock_with_passphrase(&mut app.config, &data_dir, crate::models::secrets_cache(), &passphrase) {
                Ok(()) => {
                    app.unlock_secrets = crate::tui::app::UnlockSecretsState::default();
                    let next = app.post_unlock_screen();
                    app.show_toast(crate::i18n::get_locale(&app.config.global_settings.language).msg_secrets_unlocked);
                    app.screen = next;
                }
                Err(_) => {
                    app.unlock_secrets.input.clear();
                    app.cursor_pos = 0;
                    app.unlock_secrets.error = Some(crate::i18n::get_locale(&app.config.global_settings.language).msg_secrets_wrong_password.to_string());
                }
            }
        }
        _ => {
            if edit_password_field(&mut app.unlock_secrets.input, &mut app.cursor_pos, &key) {
                app.unlock_secrets.error = None;
            }
        }
    }
}

pub fn ui_unlock_secrets_popup(f: &mut Frame, app: &App, locale: &Locale) {
    let body = vec![
        Line::from(locale.unlock_secrets_heading),
        Line::from(""),
        Line::from(Span::styled(locale.unlock_secrets_body, Style::default().fg(COLOR_MUTED))),
    ];
    ui_password_popup(
        f,
        locale.unlock_secrets_title,
        body,
        &app.unlock_secrets.input,
        app.cursor_pos,
        app.unlock_secrets.error.as_deref(),
        locale.unlock_secrets_footer,
    );
}

pub fn handle_set_recovery_passphrase_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.set_passphrase = crate::tui::app::SetPassphraseState::default();
            app.screen = crate::tui::app::Screen::Settings;
        }
        KeyCode::Enter => {
            if app.set_passphrase.input.is_empty() {
                app.set_passphrase.error = Some(crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_empty.to_string());
                return;
            }
            if app.set_passphrase.step == 0 {
                app.set_passphrase.first_entry = app.set_passphrase.input.clone();
                app.set_passphrase.input.clear();
                app.cursor_pos = 0;
                app.set_passphrase.step = 1;
                app.set_passphrase.error = None;
                return;
            }

            if app.set_passphrase.input != app.set_passphrase.first_entry {
                app.set_passphrase.error = Some(crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_mismatch.to_string());
                app.set_passphrase.step = 0;
                app.set_passphrase.first_entry.clear();
                app.set_passphrase.input.clear();
                app.cursor_pos = 0;
                return;
            }

            let data_dir = crate::system::get_data_dir();
            let passphrase = app.set_passphrase.input.clone();
            // H: a troca de chave e o aviso de que ela mudou sob a MESMA trava. Eram duas
            // operações independentes, e entre elas outro processo podia ler um
            // secrets.dat novo com um config.json que ainda dizia "nada mudou".
            let guard = match crate::models::lock_config_exclusive() {
                Ok(g) => g,
                Err(e) => {
                    app.set_passphrase.error = Some(format!("{} {}", crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_save_failed, e));
                    return;
                }
            };
            match crate::secrets::set_recovery_passphrase(&app.config, &data_dir, crate::models::secrets_cache(), &passphrase) {
                Ok(()) => {
                    // A DEK mudou (rotação) — toca config.json (sem alterar nenhum campo)
                    // só para avançar o mtime, já que engine.rs/tui/dashboard.rs recarregam
                    // com base nisso, não em secrets.dat/secrets.key.
                    let _ = app.config.save_merged_locked(&guard);
                    app.set_passphrase = crate::tui::app::SetPassphraseState::default();
                    app.screen = crate::tui::app::Screen::Settings;
                    app.show_toast(crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_set);
                }
                Err(e) => {
                    app.set_passphrase.error = Some(format!("{} {}", crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_save_failed, e));
                    app.set_passphrase.step = 0;
                    app.set_passphrase.first_entry.clear();
                    app.set_passphrase.input.clear();
                    app.cursor_pos = 0;
                }
            }
        }
        _ => {
            if edit_password_field(&mut app.set_passphrase.input, &mut app.cursor_pos, &key) {
                app.set_passphrase.error = None;
            }
        }
    }
}

pub fn ui_set_recovery_passphrase_popup(f: &mut Frame, app: &App, locale: &Locale) {
    let (title, heading) = if app.set_passphrase.step == 0 {
        (locale.set_passphrase_title, locale.set_passphrase_heading_step1)
    } else {
        (locale.set_passphrase_title, locale.set_passphrase_heading_step2)
    };
    let body = vec![
        Line::from(heading),
        Line::from(""),
        Line::from(Span::styled(locale.set_passphrase_body, Style::default().fg(COLOR_MUTED))),
    ];
    ui_password_popup(
        f,
        title,
        body,
        &app.set_passphrase.input,
        app.cursor_pos,
        app.set_passphrase.error.as_deref(),
        locale.set_passphrase_footer,
    );
}

pub fn handle_confirm_remove_recovery_passphrase_keys(app: &mut App, key: KeyCode) {
    match key {
        KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
            app.screen = crate::tui::app::Screen::Settings;
        }
        KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
            let data_dir = crate::system::get_data_dir();
            // H: mesma trava da rotação — remover a senha também mexe em secrets.key.
            let guard = crate::models::lock_config_exclusive().ok();
            match crate::secrets::remove_recovery_passphrase(&data_dir) {
                Ok(()) => {
                    if let Some(g) = &guard {
                        let _ = app.config.save_merged_locked(g);
                    }
                    app.show_toast(crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_removed)
                }
                Err(e) => app.show_toast(&format!("{} {}", crate::i18n::get_locale(&app.config.global_settings.language).msg_passphrase_remove_failed, e)),
            }
            app.screen = crate::tui::app::Screen::Settings;
        }
        _ => {}
    }
}

pub fn ui_confirm_remove_recovery_passphrase(f: &mut Frame, locale: &Locale) {
    let msg = format!("{}{}", locale.confirm_remove_recovery_passphrase_msg, locale.confirm_yes_no);

    let block = Block::default()
        .title(locale.confirm_delete_title)
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_DANGER).fg(COLOR_TEXT));

    let p = Paragraph::new(msg)
        .block(block)
        .alignment(Alignment::Center)
        .wrap(ratatui::widgets::Wrap { trim: true });

    let width = f.size().width;
    let height = f.size().height;
    let area = Rect::new(
        width.saturating_sub(56) / 2,
        height.saturating_sub(8) / 2,
        56.min(width),
        8.min(height),
    );
    f.render_widget(Clear, area);
    f.render_widget(p, area);
}

#[cfg(test)]
mod tests {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    /// H: um aviso mais largo que o terminal derrubava a TUI inteira (e deixava o
    /// terminal em raw mode). O de OAuth em `tui/mod.rs` tem 78 caracteres, ou seja,
    /// estourava numa janela padrão de 80 colunas.
    #[test]
    fn toast_longer_than_the_screen_does_not_panic() {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let msg = "Token OAuth gerado, mas o formulário foi fechado — gere novamente se precisar.";
        assert!(msg.chars().count() + 4 > 80, "a mensagem de teste precisa ser mais larga que a tela");
        terminal.draw(|f| super::ui_toast(f, msg)).unwrap();
    }

    #[test]
    fn toast_on_a_tiny_terminal_does_not_panic() {
        let mut terminal = Terminal::new(TestBackend::new(4, 2)).unwrap();
        terminal.draw(|f| super::ui_toast(f, "salvo")).unwrap();
    }
}
