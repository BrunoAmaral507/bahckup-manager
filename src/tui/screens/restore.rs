use crate::tui::app::handle_text_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::{Style, Modifier};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::{App, Screen, RestoreField};
use crate::tui::theme::*;

pub fn handle_restore_keys(
    app: &mut App,
    key: KeyEvent,
    _job_idx: usize,
) {
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    // Fora da edição de texto, onde Ctrl+O não tem outro uso.
    let key = if app.restore.editing { key } else { super::ctrl_o_abre_pasta(key) };
    let code = key.code;

    if app.restore.running {
        return; // Bloqueia input durante a restauração
    }

    if app.restore.editing {
        match code {
            KeyCode::Enter => {
                app.restore.editing = false;
                // Aplicar o valor editado
                match app.current_restore_field() {
                    RestoreField::RestorePath => {
                        app.restore.dest = app.restore.input.trim().to_string();
                    }
                    RestoreField::Password => {
                        app.restore.password = app.restore.input.trim().to_string();
                    }
                    _ => {}
                }
            }
            KeyCode::Esc => app.restore.editing = false,
            other => { handle_text_key(&mut app.restore.input, &mut app.cursor_pos, other, key.modifiers); }
        }
        return;
    }

    match code {
        KeyCode::Esc => {
            app.screen = Screen::Dashboard;
        }
        KeyCode::Down if app.restore.field < app.restore_field_count().saturating_sub(1) => {
            app.restore.field += 1;
        }
        KeyCode::Up if app.restore.field > 0 => {
            app.restore.field -= 1;
        }
        KeyCode::Right
            if matches!(app.current_restore_field(), RestoreField::SnapshotSelection)
                && app.restore.selected_snapshot < app.restore.snapshots.len().saturating_sub(1) => {
                app.restore.selected_snapshot += 1;
        }
        KeyCode::Left
            if matches!(app.current_restore_field(), RestoreField::SnapshotSelection)
                && app.restore.selected_snapshot > 0 => {
                app.restore.selected_snapshot -= 1;
        }
        KeyCode::Enter => {
            match app.current_restore_field() {
                RestoreField::SnapshotSelection => {
                    // Nada — usa ←→ para trocar
                }
                RestoreField::RestorePath => {
                    if key.modifiers.contains(KeyModifiers::CONTROL) {
                        // Ctrl+Enter: abrir diálogo de pasta
                        if let Some(folder) = super::dialogo(app, || rfd::FileDialog::new().pick_folder()) {
                            app.restore.dest = folder.to_string_lossy().to_string();
                        }
                    } else {
                        app.restore.input = app.restore.dest.clone();
                        app.cursor_pos = app.restore.input.chars().count();
                        app.restore.editing = true;
                    }
                }
                RestoreField::Password => {
                    app.restore.input = app.restore.password.clone();
                    app.cursor_pos = app.restore.input.chars().count();
                    app.restore.editing = true;
                }
                RestoreField::Confirm => {
                    // Executar restauração
                    // Uma restauração já em andamento roda em outra thread: não dispara
                    // uma segunda em cima da primeira, gravando no mesmo destino.
                    if app.restore.running || app.restore.snapshots.is_empty() {
                        return;
                    }

                    let set = app.selected_restore_set();
                    let dest = app.restore.dest.clone();
                    let password = app.restore.password.clone();
                    let global_key = app.config.global_settings.encryption_key.clone();
                    let is_compressed = app.restore.is_compressed;

                    // Determinar a chave de criptografia (senha digitada > chave global)
                    let derived_key = match crate::backup::utils::resolve_encryption_key(&password, &global_key) {
                        Ok(k) => k,
                        Err(e) => {
                            app.logs.push(format!("{} {}", locale.msg_key_derive_error, e));
                            app.screen = Screen::Logs;
                            return;
                        }
                    };

                    // H: roda fora da thread de desenho. A tela continua viva, mostrando
                    // o aviso de "restaurando..." e as mensagens de progresso conforme
                    // chegam; o resultado final é tratado no laço principal da TUI.
                    let name = set[0].display_name.clone();
                    let owned_key = derived_key;
                    app.spawn_restore(name, false, move |tx| {
                        crate::backup::execute_restore_set(
                            &set,
                            std::path::Path::new(&dest),
                            owned_key.as_ref(),
                            is_compressed,
                            tx,
                        )
                        .map(|()| None)
                    });
                }
            }
        }
        KeyCode::F(5) if !app.restore.snapshots.is_empty() => {
            // Open granular restore browser
            crate::tui::screens::restore_browser::init_browser(app, _job_idx);
            app.screen = Screen::RestoreBrowser(_job_idx);
        }
        _ => {}
    }
}

pub fn ui_restore(f: &mut Frame, app: &App, locale: &crate::i18n::Locale) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(100)].as_ref())
        .split(f.size());

    let block = Block::default()
        .title(format!("{} - ESC", locale.restore_title))
        .borders(Borders::ALL)
        .style(Style::default().fg(COLOR_TEXT));

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(""));

    if app.restore.running {
        lines.push(Line::from(Span::styled(
            locale.restore_running,
            Style::default().fg(COLOR_WARNING).add_modifier(Modifier::BOLD),
        )));
        let p = Paragraph::new(lines).block(block);
        f.render_widget(p, chunks[0]);
        return;
    }

    if app.restore.snapshots.is_empty() {
        lines.push(Line::from(Span::styled(
            locale.restore_no_snapshots,
            Style::default().fg(COLOR_DANGER).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("  {} {}", locale.key_esc, locale.shortcut_close.to_lowercase()),
            Style::default().fg(COLOR_MUTED),
        )));
        let p = Paragraph::new(lines).block(block);
        f.render_widget(p, chunks[0]);
        return;
    }

    let fields = app.visible_restore_fields();

    for (i, field) in fields.iter().enumerate() {
        let is_selected = i == app.restore.field;
        let arrow = if is_selected { "▸ " } else { "  " };
        let style = if is_selected {
            Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(COLOR_TEXT)
        };

        match field {
            RestoreField::SnapshotSelection => {
                let snapshot = &app.restore.snapshots[app.restore.selected_snapshot];
                let total = app.restore.snapshots.len();
                let current = app.restore.selected_snapshot + 1;
                let kind_label = snapshot.kind.display();

                lines.push(Line::from(vec![
                    Span::styled(format!("{}{}: ", arrow, locale.restore_snapshot), style),
                    Span::styled(
                        &snapshot.display_name,
                        Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  [{}]  ({}/{})", kind_label, current, total),
                        Style::default().fg(COLOR_MUTED),
                    ),
                ]));

                let set = app.selected_restore_set().len();
                if set > 1 {
                    lines.push(Line::from(Span::styled(
                        format!("     {}", locale.restore_set_notice.replace("{}", &set.to_string())),
                        Style::default().fg(COLOR_WARNING),
                    )));
                }

                if is_selected {
                    lines.push(Line::from(Span::styled(
                        format!("     {}", locale.msg_switch_snapshot),
                        Style::default().fg(COLOR_MUTED),
                    )));
                }
            }
            RestoreField::RestorePath => {
                if is_selected && app.restore.editing {
                    let (before, after) = App::split_at_cursor(&app.restore.input, app.cursor_pos);
                    lines.push(Line::from(vec![
                        Span::styled(format!("{}{}: ", arrow, locale.restore_dest), style),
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
                        Span::styled(format!("{}{}: ", arrow, locale.restore_dest), style),
                        Span::styled(
                            &app.restore.dest,
                            Style::default().fg(COLOR_SECONDARY),
                        ),
                    ]));
                }
                
                // Adiciona o aviso logo abaixo do caminho
                lines.push(Line::from(vec![
                    Span::raw("     "),
                    Span::styled(
                        locale.msg_restore_warn,
                        Style::default().fg(COLOR_WARNING).add_modifier(Modifier::BOLD),
                    ),
                ]));
            }
            RestoreField::Password => {
                if is_selected && app.restore.editing {
                    let before = "*".repeat(app.cursor_pos);
                    let len = app.restore.input.chars().count();
                    let after = "*".repeat(len.saturating_sub(app.cursor_pos));
                    lines.push(Line::from(vec![
                        Span::styled(format!("{}{}: ", arrow, locale.restore_password), style),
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
                    let display = if app.restore.password.is_empty() {
                        if app.config.global_settings.encryption_key.is_empty() {
                            locale.msg_not_defined.to_string()
                        } else {
                            format!("({})", locale.msg_using_global_pass)
                        }
                    } else {
                        "*".repeat(app.restore.password.len().min(16))
                    };
                    lines.push(Line::from(vec![
                        Span::styled(format!("{}{}: ", arrow, locale.restore_password), style),
                        Span::styled(
                            display,
                            Style::default().fg(COLOR_SECONDARY),
                        ),
                    ]));
                }
            }
            RestoreField::Confirm => {
                lines.push(Line::from(""));
                let confirm_style = if is_selected {
                    Style::default().fg(COLOR_SUCCESS).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(COLOR_MUTED)
                };
                lines.push(Line::from(Span::styled(
                    format!("  {}", locale.restore_confirm),
                    confirm_style,
                )));
            }
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        locale.restore_footer,
        Style::default().fg(COLOR_MUTED),
    )));
    lines.push(Line::from(Span::styled(
        locale.restore_granular_hint,
        Style::default().fg(COLOR_MUTED),
    )));

    let p = Paragraph::new(lines).block(block);
    f.render_widget(p, chunks[0]);
}
