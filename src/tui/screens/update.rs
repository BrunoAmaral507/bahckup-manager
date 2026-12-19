use std::sync::atomic::Ordering;

use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::atualizacao::{self, Package};
use crate::i18n::Locale;
use crate::tui::app::update::UpdateStep;
use crate::tui::app::App;
use crate::tui::theme::*;

/// Alternates about every 0.7 s between highlighted and plain, always readable.
pub fn notice_style(seen: bool) -> Style {
    let base = Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::BOLD);
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    if !seen && (millis / 700).is_multiple_of(2) {
        base.add_modifier(Modifier::REVERSED)
    } else {
        base
    }
}

pub fn handle_update_keys(app: &mut App, code: KeyCode) {
    let Some(version) = atualizacao::disponivel() else {
        app.update = None;
        return;
    };
    let close = matches!(code, KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N'));
    match &app.update {
        Some(UpdateStep::Ask { package }) => {
            let package = *package;
            match code {
                KeyCode::Enter if package != Package::Manual => app.start_update(package, version),
                KeyCode::Enter | KeyCode::Char('v') | KeyCode::Char('V') => {
                    crate::system::open_external(&atualizacao::release_page(version));
                }
                _ if close => app.update = None,
                _ => {}
            }
        }
        Some(UpdateStep::Downloading { cancel, .. }) if close => {
            cancel.store(true, Ordering::Relaxed);
            app.update = None;
        }
        Some(UpdateStep::Command(command)) => match code {
            KeyCode::Enter => {
                app.exit_message = Some(command.clone());
                app.should_quit = true;
            }
            _ if close => app.update = None,
            _ => {}
        },
        Some(UpdateStep::Failed(_)) if close || code == KeyCode::Enter => app.update = None,
        _ => {}
    }
}

pub fn ui_update(f: &mut Frame, step: &UpdateStep, version: &str, locale: &Locale) {
    let page = atualizacao::release_page(version);
    let (body, keys) = match step {
        UpdateStep::Ask { package } => (
            format!(
                "{}\n\n{}\n{page}",
                locale.update_question.replace("{new}", version).replace("{current}", env!("CARGO_PKG_VERSION")),
                if *package == Package::Manual { locale.update_manual } else { locale.update_whats_new },
            ),
            if *package == Package::Manual { locale.update_keys_manual } else { locale.update_keys_ask },
        ),
        UpdateStep::Downloading { percent, .. } => {
            let p = percent.load(Ordering::Relaxed) as usize;
            let filled = p * 40 / 100;
            (
                format!("{}\n\n{}{} {p}%", locale.update_downloading, "█".repeat(filled), "░".repeat(40 - filled)),
                locale.update_keys_cancel,
            )
        }
        UpdateStep::Launching(_) => (locale.update_launching.to_string(), ""),
        UpdateStep::Command(command) => (format!("{}\n\n{command}", locale.update_command), locale.update_keys_command),
        UpdateStep::Failed(message) => (format!("{message}\n\n{page}"), locale.update_keys_close),
    };
    let mut lines: Vec<Line> = body.lines().map(|l| Line::from(l.to_string())).collect();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(keys, Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD))));

    let screen = f.size();
    let (width, height) = (76.min(screen.width), 12.min(screen.height));
    let area = Rect::new((screen.width - width) / 2, (screen.height - height) / 2, width, height);
    let block = Block::default()
        .title(locale.update_title)
        .borders(Borders::ALL)
        .style(Style::default().bg(COLOR_BG_HIGHLIGHT).fg(COLOR_TEXT));
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: true }), area);
}
