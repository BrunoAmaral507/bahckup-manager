use crate::tui::app::{handle_text_key, TextEdit};
use crossterm::event::KeyCode;
use ratatui::widgets::{Block, Borders, Paragraph, Table, Row, Cell};
use ratatui::layout::{Layout, Constraint, Direction};
use ratatui::style::{Style, Modifier};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::tui::app::{App, Screen};
use crate::tui::theme::*;

pub fn handle_dashboard_keys(app: &mut App, key: crossterm::event::KeyEvent) {
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    let code = key.code;
    let modifiers = key.modifiers;

    if app.show_help {
        match code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('h') | KeyCode::Char('H') | KeyCode::Char('q') => {
                app.show_help = false;
            }
            _ => {}
        }
        return;
    }

    if app.searching {
        match code {
            KeyCode::Esc => {
                app.searching = false;
                app.search_query.clear();
            }
            KeyCode::Enter => {
                app.searching = false;
            }
            other => {
                if let TextEdit::Changed = handle_text_key(&mut app.search_query, &mut app.cursor_pos, other, modifiers) {
                    app.table_state.select(Some(0));
                }
            }
        }
        return;
    }

    let filtered = app.filtered_indices();

    match code {
        KeyCode::Esc => {
            if app.dry_run_report.is_some() {
                app.dry_run_report = None;
            } else {
                app.selected_jobs.fill(false);
            }
        }
        KeyCode::Char('q') if modifiers.is_empty() || modifiers.contains(crossterm::event::KeyModifiers::CONTROL) => {
            app.should_quit = true;
        }
        KeyCode::Char('u') | KeyCode::Char('U') => app.open_update(),
        KeyCode::Char('l') => {
            app.reload_logs();
            app.screen = Screen::Logs;
        }
        KeyCode::Char('/') => {
            app.searching = true;
            app.search_query.clear();
            app.cursor_pos = 0;
        }
        KeyCode::Char('f')
            if modifiers.contains(crossterm::event::KeyModifiers::CONTROL) => {
                app.searching = true;
                app.search_query.clear();
                app.cursor_pos = 0;
            }
        KeyCode::Char('c') => {
            app.settings.field = 0;
            app.settings.editing = false;
            app.refresh_startup_cache();
            app.screen = Screen::Settings;
        }
        KeyCode::Char('p') | KeyCode::Char('P') if modifiers.contains(crossterm::event::KeyModifiers::CONTROL) => {
            if app.config.cloud_profiles.is_empty() {
                app.profile_table_state.select(None);
            } else {
                app.profile_table_state.select(Some(0));
            }
            app.screen = Screen::CloudProfiles;
        }
        KeyCode::Char('a') | KeyCode::Char('A') if modifiers.contains(crossterm::event::KeyModifiers::CONTROL) => {
            let all_selected = app.selected_jobs.iter().all(|&s| s);
            let new_state = !all_selected;
            app.selected_jobs.fill(new_state);
        }
        KeyCode::Char('a') => {
            app.job.field = 0;
            app.job.editing = false;
            app.job.data = crate::tui::app::JobFormData::default();
            app.screen = Screen::AddJob;
        }
        KeyCode::Char('e') => {
            if let Some(table_idx) = app.table_state.selected() {
                if let Some(&real_idx) = filtered.get(table_idx) {
                    app.job.field = 0;
                    app.job.editing = false;
                    app.job.data = crate::tui::app::JobFormData::from_job(&app.config.jobs[real_idx]);
                    app.screen = Screen::EditJob(real_idx);
                }
            }
        }
        KeyCode::Char('r') | KeyCode::Char('R') => {
            if modifiers.contains(crossterm::event::KeyModifiers::SHIFT) {
                // Dry Run
                if !app.is_dry_running {
                    if let Some(table_idx) = app.table_state.selected() {
                        let filtered = app.filtered_indices();
                        if let Some(&real_idx) = filtered.get(table_idx) {
                            app.is_dry_running = true;
                            app.show_toast(locale.msg_dry_run_start);
                            let job = app.config.jobs[real_idx].clone();
                            let tx = app.dry_run_tx.clone();
                            let global_settings = app.config.global_settings.clone();
                            let profiles = app.config.cloud_profiles.clone();
                            std::thread::spawn(move || {
                                let res = crate::backup::dryrun::run_dry_run(&job, &global_settings, &profiles);
                                let _ = tx.send(res);
                            });
                        }
                    }
                }
            } else {
                // Execução normal
                // O backup não roda aqui: isto só marca o horário no config.json para o
                // daemon pegar. Sem daemon no ar a tecla não produzia backup nenhum e
                // também não avisava — o usuário ficava esperando algo que não vinha.
                if !crate::system::daemon_esta_rodando() {
                    app.show_toast(locale.msg_daemon_offline);
                    return;
                }
                if let Ok(new_config) = crate::models::AppConfig::load() {
                    app.config = new_config;
                }

                let selected: Vec<usize> = app.selected_jobs.iter().enumerate()
                    .filter(|(_, &s)| s)
                    .map(|(i, _)| i)
                    .collect();                let mut jobs_to_trigger = Vec::new();
                if !selected.is_empty() {
                    for idx in selected {
                        if idx < app.config.jobs.len() {
                            jobs_to_trigger.push(app.config.jobs[idx].job_id.clone());
                        }
                    }
                    let _ = app.config.save_and_trigger_jobs(&jobs_to_trigger);
                    app.selected_jobs.iter_mut().for_each(|s| *s = false);
                } else {
                    if let Some(table_idx) = app.table_state.selected() {
                        let filtered = app.filtered_indices();
                        if let Some(&real_idx) = filtered.get(table_idx) {
                            if real_idx < app.config.jobs.len() {
                                jobs_to_trigger.push(app.config.jobs[real_idx].job_id.clone());
                                let _ = app.config.save_and_trigger_jobs(&jobs_to_trigger);
                            }
                        }
                    }
                }
            }
        }
        KeyCode::Char('o') => {
            if let Some(table_idx) = app.table_state.selected() {
                if let Some(&real_idx) = filtered.get(table_idx) {
                    crate::system::open_folder(&app.config.jobs[real_idx].source_path);
                }
            }
        }
        KeyCode::Char('O') => {
            if let Some(table_idx) = app.table_state.selected() {
                if let Some(&real_idx) = filtered.get(table_idx) {
                    let dest = if app.config.jobs[real_idx].use_global_destination {
                        &app.config.global_settings.destination
                    } else {
                        &app.config.jobs[real_idx].destination_path
                    };
                    crate::system::open_folder(dest);
                }
            }
        }
        KeyCode::Char('x') | KeyCode::Char('X') | KeyCode::Char('*') => {
            let all_selected = app.selected_jobs.iter().all(|&s| s);
            let new_state = !all_selected;
            app.selected_jobs.fill(new_state);
        }
        KeyCode::Char(' ') => {
            app.toggle_selection();
        }
        KeyCode::Down => app.next(),
        KeyCode::Up => app.previous(),
        KeyCode::Enter => {
            if app.dry_run_report.is_some() {
                app.dry_run_report = None;
                return;
            }
            // Recarrega a config para evitar salvar um estado antigo que dispare outros jobs acidentalmente (como ao pausar)
            if let Ok(new_config) = crate::models::AppConfig::load() {
                app.config = new_config;
            }

            let now = chrono::Utc::now();
            let selected: Vec<usize> = app.selected_jobs.iter().enumerate()
                .filter(|(_, &s)| s)
                .map(|(i, _)| i)
                .collect();
                
            let update_next_time = |job: &mut crate::models::JobConfig, global: &crate::models::GlobalSettings| {
                if let Some(next) = job.next_backup_time {
                    if next <= now {
                        job.update_next_time(now, global.interval_seconds, &global.timezone);
                    }
                }
            };

            if !selected.is_empty() {
                // H: `app.config` acabou de ser recarregado do disco logo acima e a lista
                // de jobs pode ter encolhido (outra janela da TUI, edição externa),
                // enquanto `selected_jobs` ainda tem o tamanho antigo. Indexar direto
                // derrubava a TUI numa tecla normal.
                let any_paused = selected.iter().any(|&i| app.config.jobs.get(i).is_some_and(|j| !j.is_enabled));
                let global = app.config.global_settings.clone();
                let mut reagendados = Vec::new();
                for &idx in &selected {
                    let Some(job) = app.config.jobs.get_mut(idx) else { continue };
                    job.is_enabled = any_paused;
                    
                    // Se estamos resumindo e o tempo passou, reagenda para o futuro ao invés de rodar na hora
                    if any_paused {
                        update_next_time(job, &global);
                        reagendados.push(job.job_id.clone());
                    }
                }
                if let Err(e) = app.config.save_and_reschedule_jobs(&reagendados) { app.show_toast(&format!("{}: {}", locale.msg_error, e)); }
            } else {
                // Sem seleção: toggle no focado
                if let Some(table_idx) = app.table_state.selected() {
                    let filtered = app.filtered_indices();
                    if let Some(&real_idx) = filtered.get(table_idx) {
                        let Some(job) = app.config.jobs.get_mut(real_idx) else { return };
                        let new_state = !job.is_enabled;
                        job.is_enabled = new_state;
                        
                        // Se estamos resumindo e o tempo passou, reagenda para o futuro ao invés de rodar na hora
                        let mut reagendados = Vec::new();
                        if new_state {
                            let global = app.config.global_settings.clone();
                            update_next_time(job, &global);
                            reagendados.push(job.job_id.clone());
                        }
                        
                        if let Err(e) = app.config.save_and_reschedule_jobs(&reagendados) { app.show_toast(&format!("{}: {}", locale.msg_error, e)); }
                    }
                }
            }
        }
        KeyCode::Delete | KeyCode::Backspace => {
            let selected: Vec<usize> = app.selected_jobs.iter().enumerate()
                .filter(|(_, &s)| s)
                .map(|(i, _)| i)
                .collect();
            if !selected.is_empty() {
                // Com seleção: deletar selecionados (confirmação dupla)
                app.screen = Screen::ConfirmDelete(crate::tui::app::DeleteMode::Multiple(selected), 1);
            } else {
                // Sem seleção: deletar o focado (confirmação simples)
                if let Some(table_idx) = app.table_state.selected() {
                    if let Some(&real_idx) = filtered.get(table_idx) {
                        app.screen = Screen::ConfirmDelete(crate::tui::app::DeleteMode::Single(real_idx), 1);
                    }
                }
            }
        }
        KeyCode::F(5) | KeyCode::Char('t') | KeyCode::Char('T') => {
            if let Some(table_idx) = app.table_state.selected() {
                let filtered = app.filtered_indices();
                if let Some(&real_idx) = filtered.get(table_idx) {
                    app.init_restore(real_idx);
                    app.screen = Screen::Restore(real_idx);
                }
            }
        }
        KeyCode::Char('v') => {
            if let Some(table_idx) = app.table_state.selected() {
                let filtered = app.filtered_indices();
                if let Some(&real_idx) = filtered.get(table_idx) {
                    let job = app.config.jobs[real_idx].clone();
                    let global_settings = app.config.global_settings.clone();
                    if job.backup_mode != crate::models::BackupMode::DeduplicatedBlock {
                        app.show_toast(locale.msg_verify_dedup_only);
                    } else if !app.is_verifying {
                        app.is_verifying = true;
                        app.show_toast(locale.msg_verify_start);
                        let tx = app.verify_tx.clone();
                        let log_tx = tokio::sync::mpsc::unbounded_channel().0;
                        std::thread::spawn(move || {
                            let res = crate::backup::verify::verify_job_integrity(&job, &global_settings, &log_tx);
                            let _ = tx.send(res);
                        });
                    }
                }
            }
        }
        KeyCode::F(1) | KeyCode::Char('h') | KeyCode::Char('H') | KeyCode::Char('?') => {
            app.show_help = true;
        }
        _ => {}
    }
}

pub fn ui_dashboard(f: &mut Frame, app: &mut App, locale: &crate::i18n::Locale) {
    let constraints = if app.searching || !app.search_query.is_empty() {
        vec![Constraint::Length(3), Constraint::Min(5), Constraint::Length(3)]
    } else {
        vec![Constraint::Min(5), Constraint::Length(3)]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(constraints.clone())
        .split(f.size());

    let (main_chunk, footer_chunk) = if app.searching || !app.search_query.is_empty() {
        // Search bar
        let search_style = if app.searching {
            Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(COLOR_PRIMARY)
        };
        let search_text = format!("{}: {}", locale.search_label, app.search_query);
        let search_bar = Paragraph::new(search_text)
            .style(search_style)
            .block(Block::default().borders(Borders::ALL).title(locale.search_title));
        f.render_widget(search_bar, chunks[0]);
        
        if app.searching {
            let cursor_x = chunks[0].x + locale.search_label.chars().count() as u16 + 2 + app.cursor_pos as u16 + 1;
            let cursor_y = chunks[0].y + 1;
            f.set_cursor(cursor_x, cursor_y);
        }
        
        (chunks[1], chunks[2])
    } else {
        (chunks[0], chunks[1])
    };

    // Table (ocupa toda a largura agora)
    let table_chunk = main_chunk;

    // Table
    let filtered = app.filtered_indices();

    // Garantir que sempre há uma seleção ativa para o highlight_symbol
    // reservar espaço consistentemente (evita shift do header)
    if app.table_state.selected().is_none() {
        app.table_state.select(Some(0));
    }
    let block = Block::default()
        .title(locale.title)
        .borders(Borders::ALL)
        .border_type(ratatui::widgets::BorderType::Rounded)
        .style(Style::default().fg(COLOR_TEXT));

    let header_labels = ["☑", locale.col_name, locale.col_source, locale.col_destination, locale.col_mode, locale.col_format, locale.col_retention, locale.col_interval, locale.col_status, locale.col_history];
    let header_cells = header_labels.iter()
        .map(|h| Cell::from(*h).style(Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)));
    let header = Row::new(header_cells)
        .style(Style::default())
        .height(1)
        .bottom_margin(1);

    let mut min_widths = [0u16; 10];
    let mut ideal_widths = [0u16; 10];
    for i in 0..10 {
        min_widths[i] = header_labels[i].chars().count() as u16 + 2;
        if i == 0 {
            min_widths[0] = 6; // Espaço reservado para o ">> " + "[✓]"
        }
        ideal_widths[i] = min_widths[i];
    }

    let mut row_items = Vec::new();

    for &idx in &filtered {
        let job = &app.config.jobs[idx];
        let selected = if app.selected_jobs.get(idx).copied().unwrap_or(false) { "[x]" } else { "[ ]" };
        let mut status = if job.is_enabled { locale.status_active.to_string() } else { locale.status_paused.to_string() };
        let mut status_color = if job.is_enabled { COLOR_SUCCESS } else { COLOR_DANGER };

        // M: lê do cache (atualizado periodicamente pelo loop principal) em vez de abrir
        // uma conexão TCP síncrona por job a cada frame de renderização.
        if let Some(running_status) = app.job_status_cache.get(&job.job_id) {
            let pct = (running_status.display_progress().clamp(0.0, 100.0) as u16).min(100);
            let bar_len = 10;
            let filled = (pct as usize * bar_len) / 100;
            let empty = bar_len.saturating_sub(filled);
            let bar = format!("[{}{}] {}%", "=".repeat(filled), " ".repeat(empty), pct);
            status = bar;
            status_color = COLOR_PRIMARY;
        }

        let mut dest = if job.use_global_destination { app.config.global_settings.destination.clone() } else { job.destination_path.clone() };
        if job.cloud_option != crate::models::JobCloudOption::None {
            let profile_opt = match &job.cloud_option {
                crate::models::JobCloudOption::Global => {
                    if let Some(id) = &app.config.global_settings.global_cloud_profile {
                        app.config.cloud_profiles.iter().find(|p| p.id == *id)
                    } else {
                        None
                    }
                },
                crate::models::JobCloudOption::Profile(id) => {
                    app.config.cloud_profiles.iter().find(|p| p.id == *id)
                },
                _ => None,
            };
            if let Some(p) = profile_opt {
                dest = p.settings.provider.display().to_string();
            }
        }
        let modo = job.backup_mode.display(&app.config.global_settings.language).to_string();
        let formato = if job.backup_mode == crate::models::BackupMode::DeduplicatedBlock {
            let compressed = if job.use_global_compression {
                app.config.global_settings.enable_compression
            } else {
                job.enable_compression
            };
            if compressed { format!("Zstd ({})", locale.yes) } else { "Zstd".to_string() }
        } else {
            job.backup_format.display(&app.config.global_settings.language).to_string()
        };
        let interval = if job.use_global_interval { format!("{}s", app.config.global_settings.interval_seconds) } else { format!("{}s", job.interval_seconds) };
        let limit = if job.use_global_limit { app.config.global_settings.retention_limit.to_string() } else { job.retention_limit.to_string() };

        let mut spikes = Vec::new();
        let mut job_logs: Vec<_> = app.db_logs.iter().filter(|l| l.job_id == job.job_id).take(10).collect();
        job_logs.reverse(); // Mais antigas à esquerda, mais recentes à direita
        
        for log in job_logs {
            let color = if log.status == "SKIPPED" || log.status == "PARTIAL" {
                COLOR_WARNING
            } else if job.cloud_option == crate::models::JobCloudOption::None {
                if log.status == "SUCCESS" { COLOR_SUCCESS } else { COLOR_DANGER }
            } else {
                if log.status == "SUCCESS" { COLOR_SECONDARY } else { COLOR_DANGER }
            };
            spikes.push(Span::styled("┃", Style::default().fg(color).add_modifier(Modifier::BOLD)));
        }
        
        while spikes.len() < 10 {
            spikes.push(Span::styled("·", Style::default().fg(COLOR_MUTED)));
        }
        let history_line = Line::from(spikes);

        let cols = [
            selected.chars().count() as u16,
            job.name.chars().count() as u16,
            job.source_path.chars().count() as u16,
            dest.chars().count() as u16,
            modo.chars().count() as u16,
            formato.chars().count() as u16,
            limit.chars().count() as u16,
            interval.chars().count() as u16,
            status.chars().count() as u16,
            10,
        ];

        for i in 0..10 {
            ideal_widths[i] = ideal_widths[i].max(cols[i] + 2);
        }

        row_items.push(Row::new(vec![
            Cell::from(selected),
            Cell::from(job.name.clone()),
            Cell::from(job.source_path.clone()),
            Cell::from(dest),
            Cell::from(modo),
            Cell::from(formato),
            Cell::from(limit),
            Cell::from(interval),
            Cell::from(status.clone()).style(Style::default().fg(status_color)),
            Cell::from(history_line),
        ]).height(1));
    }

    let table_width = table_chunk.width.saturating_sub(2); // Descontar as bordas
    // Em último caso corta Destino, Origem e Nome, nessa ordem.
    let constraints =
        crate::tui::layout::fit_column_widths(&ideal_widths, &min_widths, table_width, &[3, 2, 1]);

    let table = Table::new(row_items, constraints)
    .header(header)
    .highlight_style(Style::default().bg(COLOR_BG_HIGHLIGHT).fg(COLOR_TEXT).add_modifier(Modifier::BOLD))
    .highlight_symbol(">> ")
    .block(block);

    f.render_stateful_widget(table, table_chunk, &mut app.table_state);

    // Estatísticas para o rodapé
    // total_log_count vem de um COUNT(*) real no banco — db_logs.len() ficaria
    // travado em 100 (limite de carregamento para exibição na tela de Logs).
    let total_backups = app.total_log_count;
    let last_success = app.db_logs.iter().find(|l| l.status == "SUCCESS").map(|l| l.execution_time.clone()).unwrap_or_default();

    // Footer cleaner version
    let storage_text = App::format_storage(app.total_storage_bytes);
    let mut footer_spans = vec![
        Span::styled(" Q", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.shortcut_quit)),
        Span::styled("↑↓", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.shortcut_nav)),
        Span::styled(locale.key_enter, Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.shortcut_play_pause)),
        Span::styled(" R", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.shortcut_run)),
        Span::styled(" C", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.shortcut_config)),
        Span::styled(" H", Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {} ", locale.shortcut_help)),
    ];

    if app.has_selection() {
        footer_spans.push(Span::styled(
            format!(" │ {}: {}", locale.shortcut_sel_count, app.selected_count()),
            Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::BOLD),
        ));
    }

    let err_count = app.error_count;
    let last_success_part = if last_success.is_empty() {
        "".to_string()
    } else {
        format!(" │ OK: {}", last_success)
    };
    
    footer_spans.push(Span::styled(
        format!(" │ {}: {} │ {}: {}{} │ {} │ {}: {}",
            locale.footer_jobs, app.config.jobs.len(), locale.footer_runs, total_backups, last_success_part, storage_text, locale.logs_col_error, err_count),
        if err_count > 0 { Style::default().fg(COLOR_DANGER).add_modifier(Modifier::BOLD) } else { Style::default().fg(COLOR_MUTED) },
    ));

    let mut footer_block = Block::default().borders(Borders::ALL).border_type(ratatui::widgets::BorderType::Rounded).title(locale.shortcuts_title);
    if let Some(versao) = crate::atualizacao::disponivel() {
        let aviso = locale.msg_update_available.replace("{}", versao);
        footer_block = footer_block.title(
            ratatui::widgets::block::Title::from(Span::styled(aviso, crate::tui::screens::update::notice_style(app.update_seen)))
                .alignment(ratatui::layout::Alignment::Right),
        );
    }
    let footer = Paragraph::new(Line::from(footer_spans)).block(footer_block);

    f.render_widget(footer, footer_chunk);
}
