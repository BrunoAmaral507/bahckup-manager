use crossterm::event::{KeyCode, KeyEvent};
use ratatui::widgets::{Block, Borders, Paragraph, Table, Row, Cell};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::{Style, Modifier};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::{App, Screen, BrowserEntry};
use crate::tui::theme::*;

/// Initializes browser state for a given snapshot
pub fn init_browser(app: &mut App, job_idx: usize) {
    if app.restore.snapshots.is_empty() {
        return;
    }

    let snapshot = &app.restore.snapshots[app.restore.selected_snapshot];
    app.browser.snapshot = Some(snapshot.display_name.clone());
    app.browser.path.clear();
    app.browser.selected.clear();
    app.browser.job_idx = job_idx;

    let entries = crate::backup::restore::list_snapshot_entries(snapshot, "");
    app.browser.entries = entries
        .into_iter()
        .map(|e| BrowserEntry {
            name: e.name,
            is_dir: e.is_dir,
            size: e.size,
            relative_path: e.relative_path,
        })
        .collect();

    app.browser.table_state = ratatui::widgets::TableState::default();
    if !app.browser.entries.is_empty() {
        app.browser.table_state.select(Some(0));
    }
}

/// Refreshes browser entries for current path
fn refresh_entries(app: &mut App) {
    if app.restore.snapshots.is_empty() {
        return;
    }
    let snapshot = &app.restore.snapshots[app.restore.selected_snapshot];
    let entries = crate::backup::restore::list_snapshot_entries(snapshot, &app.browser.path);
    app.browser.entries = entries
        .into_iter()
        .map(|e| BrowserEntry {
            name: e.name,
            is_dir: e.is_dir,
            size: e.size,
            relative_path: e.relative_path,
        })
        .collect();

    if !app.browser.entries.is_empty() {
        app.browser.table_state.select(Some(0));
    } else {
        app.browser.table_state.select(None);
    }
}

pub fn handle_restore_browser_keys(
    app: &mut App,
    key: KeyEvent,
    _job_idx: usize,
) {
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    let code = key.code;

    match code {
        KeyCode::Esc => {
            app.screen = Screen::Restore(app.browser.job_idx);
        }
        KeyCode::Down => {
            if let Some(sel) = app.browser.table_state.selected() {
                if sel < app.browser.entries.len().saturating_sub(1) {
                    app.browser.table_state.select(Some(sel + 1));
                }
            } else if !app.browser.entries.is_empty() {
                app.browser.table_state.select(Some(0));
            }
        }
        KeyCode::Up => {
            if let Some(sel) = app.browser.table_state.selected() {
                if sel > 0 {
                    app.browser.table_state.select(Some(sel - 1));
                }
            }
        }
        KeyCode::Enter => {
            // Enter a directory
            if let Some(sel) = app.browser.table_state.selected() {
                if let Some(entry) = app.browser.entries.get(sel) {
                    if entry.is_dir {
                        app.browser.path = entry.relative_path.clone();
                        refresh_entries(app);
                    }
                }
            }
        }
        KeyCode::Backspace => {
            // Go up one level
            if app.browser.path.is_empty() {
                // Already at root, go back to restore screen
                app.screen = Screen::Restore(app.browser.job_idx);
            } else {
                let parts: Vec<&str> = app.browser.path.split('/').collect();
                if parts.len() <= 1 {
                    app.browser.path.clear();
                } else {
                    app.browser.path = parts[..parts.len() - 1].join("/");
                }
                refresh_entries(app);
            }
        }
        KeyCode::Char(' ') => {
            // Toggle selection
            if let Some(sel) = app.browser.table_state.selected() {
                if let Some(entry) = app.browser.entries.get(sel) {
                    let path = entry.relative_path.clone();
                    if app.browser.selected.contains(&path) {
                        app.browser.selected.remove(&path);
                    } else {
                        app.browser.selected.insert(path);
                    }
                }
            }
        }
        KeyCode::Char('r') | KeyCode::F(2) => {
            // Restore selected files
            if app.restore.running {
                return;
            }
            if app.browser.selected.is_empty() {
                app.show_toast(locale.browser_no_selection);
                return;
            }

            let snapshot = app.restore.snapshots[app.restore.selected_snapshot].clone();
            let dest = app.restore.dest.clone();
            let password = app.restore.password.clone();
            let global_key = app.config.global_settings.encryption_key.clone();
            let is_compressed = app.restore.is_compressed;
            let selected = app.browser.selected.clone();

            // Determinar a chave de criptografia (senha digitada > chave global)
            let derived_key = match crate::backup::utils::resolve_encryption_key(&password, &global_key) {
                Ok(k) => k,
                Err(e) => {
                    app.logs.push(format!("{} {}", locale.msg_key_derive_error, e));
                    app.screen = Screen::Logs;
                    return;
                }
            };

            // H: mesma mudança da restauração completa — fora da thread de desenho.
            let name = snapshot.display_name.clone();
            let owned_key = derived_key;
            app.spawn_restore(name, true, move |tx| {
                crate::backup::restore::restore_selected_files(
                    &snapshot,
                    &selected,
                    std::path::Path::new(&dest),
                    owned_key.as_ref(),
                    is_compressed,
                    tx,
                )
                .map(Some)
            });
        }
        KeyCode::Char('x') | KeyCode::Char('X') | KeyCode::Char('*') => {
            // Select all / deselect all
            if app.browser.selected.len() == app.browser.entries.len() {
                app.browser.selected.clear();
            } else {
                for entry in &app.browser.entries {
                    app.browser.selected.insert(entry.relative_path.clone());
                }
            }
        }
        _ => {}
    }
}

pub fn ui_restore_browser(f: &mut Frame, app: &mut App, locale: &crate::i18n::Locale) {
    let area = f.size();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),  // Header
            Constraint::Min(5),    // File list
            Constraint::Length(3), // Status + footer
        ])
        .split(area);

    // === Header ===
    let snapshot_name = app
        .browser
        .snapshot
        .as_deref()
        .unwrap_or("?");
    let path_display = if app.browser.path.is_empty() {
        "/".to_string()
    } else {
        format!("/{}/", app.browser.path)
    };

    let header_block = Block::default()
        .title(format!(" 📂 {}: \"{}\" ", locale.browser_title, snapshot_name))
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_PRIMARY));

    let header_text = Paragraph::new(Line::from(vec![
        Span::styled(format!("  {}: ", locale.browser_folder), Style::default().fg(COLOR_MUTED)),
        Span::styled(
            &path_display,
            Style::default()
                .fg(COLOR_SECONDARY)
                .add_modifier(Modifier::BOLD),
        ),
    ]))
    .block(header_block);
    f.render_widget(header_text, chunks[0]);

    // === File list ===
    let selected_count = app.browser.selected.len();
    let selected_size: u64 = app
        .browser
        .entries
        .iter()
        .filter(|e| app.browser.selected.contains(&e.relative_path))
        .map(|e| e.size)
        .sum();

    let header_cells = [
        Cell::from(" "),
        Cell::from(locale.browser_col_name),
        Cell::from(locale.browser_col_size),
    ];
    let header_row = Row::new(header_cells)
        .style(Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))
        .height(1);

    let rows: Vec<Row> = app
        .browser
        .entries
        .iter()
        .map(|entry| {
            let is_selected = app.browser.selected.contains(&entry.relative_path);
            let check = if is_selected { "[✓]" } else { "[ ]" };
            let icon = if entry.is_dir { "📁 " } else { "📄 " };
            let name = format!("{}{}", icon, entry.name);
            let size = if entry.is_dir {
                "—".to_string()
            } else {
                crate::backup::utils::format_size(entry.size)
            };

            let style = if is_selected {
                Style::default().fg(COLOR_SUCCESS)
            } else {
                Style::default().fg(COLOR_TEXT)
            };

            Row::new(vec![
                Cell::from(check.to_string()),
                Cell::from(name),
                Cell::from(size),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(5),
            Constraint::Percentage(70),
            Constraint::Percentage(25),
        ],
    )
    .header(header_row)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .style(Style::default().fg(COLOR_TEXT)),
    )
    .highlight_style(
        Style::default()
            .bg(COLOR_BG_HIGHLIGHT)
            .add_modifier(Modifier::BOLD),
    );

    f.render_stateful_widget(table, chunks[1], &mut app.browser.table_state);

    // === Footer ===
    let footer_block = Block::default()
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_MUTED));

    let sel_info = format!(
        "  {}: {} {} ({})  │  ",
        locale.browser_selected,
        selected_count,
        locale.browser_items,
        crate::backup::utils::format_size(selected_size),
    );

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(sel_info, Style::default().fg(COLOR_SECONDARY)),
        Span::styled(
            locale.browser_footer,
            Style::default().fg(COLOR_MUTED),
        ),
    ]))
    .block(footer_block);
    f.render_widget(footer, chunks[2]);
}
