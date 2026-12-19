use crate::tui::app::{handle_text_key, TextEdit};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::{Block, Borders, Paragraph, Table, Row, Cell, HighlightSpacing};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::{Style, Modifier};
use crate::tui::theme::*;
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::{App, Screen, LogDeleteMode};

pub fn handle_logs_keys(app: &mut App, key: KeyEvent) {
    let code = key.code;
    let modifiers = key.modifiers;

    if app.log_searching {
        match code {
            KeyCode::Enter => {
                app.log_searching = false;
            }
            KeyCode::Esc => {
                app.log_searching = false;
                app.log_search_query.clear();
                app.cursor_pos = 0;
                app.reload_logs();
                app.db_logs_state.select(Some(0));
            }
            other => {
                if let TextEdit::Changed = handle_text_key(&mut app.log_search_query, &mut app.cursor_pos, other, modifiers) {
                    app.reload_logs();
                    app.db_logs_state.select(Some(0));
                }
            }
        }
        return;
    }

    match code {
        KeyCode::Esc => app.screen = Screen::Dashboard,
        KeyCode::Char('f') if modifiers.contains(KeyModifiers::CONTROL) => {
            app.log_searching = true;
            app.cursor_pos = app.log_search_query.chars().count();
        }
        KeyCode::Down => {
            let i = match app.db_logs_state.selected() {
                Some(i) => {
                    if i >= app.db_logs.len().saturating_sub(1) { 0 } else { i + 1 }
                }
                None => 0,
            };
            app.db_logs_state.select(Some(i));
        }
        KeyCode::Up => {
            let i = match app.db_logs_state.selected() {
                Some(i) => {
                    if i == 0 { app.db_logs.len().saturating_sub(1) } else { i - 1 }
                }
                None => 0,
            };
            app.db_logs_state.select(Some(i));
        }
        KeyCode::Delete => {
            if modifiers.contains(KeyModifiers::CONTROL) {
                if app.log_search_query.is_empty() {
                    app.screen = Screen::ConfirmDeleteLogs(LogDeleteMode::All);
                } else {
                    let ids: Vec<i64> = app.get_filtered_logs().into_iter().map(|log| log.id).collect();
                    if !ids.is_empty() {
                        app.screen = Screen::ConfirmDeleteLogs(LogDeleteMode::Filtered(ids));
                    }
                }
            } else if let Some(i) = app.db_logs_state.selected() {
                if let Some(log) = app.db_logs.get(i) {
                    app.screen = Screen::ConfirmDeleteLogs(LogDeleteMode::Single(log.id));
                }
            }
        }
        KeyCode::Char('e') | KeyCode::Char('E') => {
            if let Some(path) = super::dialogo(app, || {
                rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .add_filter("CSV", &["csv"])
                    .set_file_name("logs_export")
                    .save_file()
            }) {
                
                let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("json");
                let result = if ext.to_lowercase() == "csv" {
                    crate::backup::export::export_logs_csv(&path)
                } else {
                    crate::backup::export::export_logs_json(&path)
                };

                let locale = crate::i18n::get_locale(&app.config.global_settings.language);
                match result {
                    Ok(_) => app.show_toast(locale.msg_logs_exported),
                    Err(e) => app.show_toast(&format!("{} {}", locale.msg_logs_export_error, e)),
                }
            }
        }
        _ => {}
    }
}

pub fn ui_logs(f: &mut Frame, app: &mut App, locale: &crate::i18n::Locale) {
    let constraints = if app.log_searching || !app.log_search_query.is_empty() {
        vec![Constraint::Length(3), Constraint::Min(5), Constraint::Length(3)]
    } else {
        vec![Constraint::Min(5), Constraint::Length(3)]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(constraints.clone())
        .split(f.size());

    let (table_chunk, footer_chunk) = if app.log_searching || !app.log_search_query.is_empty() {
        let title = if app.log_searching { format!(" {} ({}) ", locale.logs_search, locale.editing) } else { format!(" {} (Ctrl+F) ", locale.logs_search) };
        let search_style = if app.log_searching { Style::default().fg(COLOR_SECONDARY) } else { Style::default().fg(COLOR_TEXT) };
        let content = if app.log_searching {
            let (before, after) = App::split_at_cursor(&app.log_search_query, app.cursor_pos);
            Line::from(vec![
                Span::raw(before),
                Span::styled("█", Style::default().fg(COLOR_SECONDARY)),
                Span::raw(after),
            ])
        } else {
            Line::from(app.log_search_query.clone())
        };
        let search_box = Paragraph::new(content)
            .block(Block::default().borders(Borders::ALL).title(title).border_style(search_style));
        f.render_widget(search_box, chunks[0]);
        (chunks[1], chunks[2])
    } else {
        (chunks[0], chunks[1])
    };

    let header_labels = [locale.logs_col_id, "Job", locale.logs_col_date, "Status", locale.logs_col_duration, locale.logs_col_size, locale.logs_col_error];
    let header_cells = header_labels.iter()
        .map(|&h| Cell::from(h).style(Style::default().fg(COLOR_PRIMARY)));
    let header = Row::new(header_cells).style(Style::default().add_modifier(Modifier::BOLD)).height(1).bottom_margin(1);

    let mut min_widths = [0u16; 7];
    let mut ideal_widths = [0u16; 7];
    for i in 0..7 {
        min_widths[i] = header_labels[i].chars().count() as u16 + 2;
        ideal_widths[i] = min_widths[i];
    }

    let mut row_items = Vec::new();

    for log in &app.db_logs {
        let color = if log.status == "ERROR" { COLOR_DANGER } else if log.status == "SUCCESS" { COLOR_SUCCESS } else if log.status == "PARTIAL" { COLOR_WARNING } else { COLOR_TEXT };
        let style = Style::default().fg(color);
        
        let size_str = App::format_storage(log.backup_size_bytes as u64);
        let duration_str = format!("{}ms", log.duration_ms);
        let error_str = log.error_message.clone().unwrap_or_default();
        let error_clean = error_str.replace('\n', " ");
        
        let job_name = app.config.jobs.iter()
            .find(|j| j.job_id == log.job_id)
            .map(|j| j.name.clone())
            .unwrap_or(log.job_id.clone());
            
        let cols = [
            log.id.to_string().chars().count() as u16,
            job_name.chars().count() as u16,
            log.execution_time.chars().count() as u16,
            log.status.chars().count() as u16,
            duration_str.chars().count() as u16,
            size_str.chars().count() as u16,
            error_clean.chars().count() as u16,
        ];

        for i in 0..7 {
            ideal_widths[i] = ideal_widths[i].max(cols[i] + 2);
        }

        row_items.push(Row::new(vec![
            Cell::from(log.id.to_string()),
            Cell::from(job_name),
            Cell::from(log.execution_time.clone()),
            Cell::from(log.status.clone()),
            Cell::from(duration_str),
            Cell::from(size_str),
            Cell::from(error_clean),
        ]).style(style));
    }

    // Ensure a selection exists to prevent header shift
    if app.db_logs_state.selected().is_none() {
        app.db_logs_state.select(Some(0));
    }

    let table_width = table_chunk.width.saturating_sub(2);
    let constraints =
        crate::tui::layout::fit_column_widths(&ideal_widths, &min_widths, table_width, &[]);

    let table = Table::new(row_items, constraints)
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(locale.logs_title))
    .highlight_style(Style::default().bg(COLOR_BG_HIGHLIGHT).add_modifier(Modifier::BOLD))
    .highlight_symbol(">> ")
    .highlight_spacing(HighlightSpacing::Always);

    f.render_stateful_widget(table, table_chunk, &mut app.db_logs_state);

    let footer_spans = vec![
        Span::styled(" Esc", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.shortcut_close)),
        Span::styled("Ctrl+F", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.logs_search)),
        Span::styled("DEL", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.logs_shortcut_delete_one)),
        Span::styled("Ctrl+DEL", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} │ ", locale.logs_shortcut_delete_all)),
        Span::styled("E", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.logs_shortcut_export)),
    ];

    let footer = Paragraph::new(Line::from(footer_spans))
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(footer, footer_chunk);
}
