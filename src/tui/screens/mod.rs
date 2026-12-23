pub mod popups;
pub mod logs;
pub mod settings;
pub mod restore;
pub mod restore_browser;
pub mod dashboard;
pub mod job_form;
pub mod cloud_profiles;

/// Abre um diálogo do sistema (seletor de pasta ou arquivo) e devolve a escolha.
///
/// No Linux o diálogo vem do `xdg-desktop-portal`, um serviço à parte: se ele cair com o
/// diálogo aberto, a resposta nunca chega. Por isso lá o diálogo roda numa thread e a TUI
/// aceita Esc para desistir. No Windows o diálogo é nativo e roda direto, como sempre.
pub(crate) fn dialogo<T: Send + 'static>(
    app: &mut crate::tui::app::App,
    abrir: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    if cfg!(windows) {
        return abrir();
    }
    use crossterm::event::{self, Event, KeyCode, KeyEventKind};
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(abrir());
    });

    // O quadro atual continua na tela; o aviso vai por cima da última linha.
    let aviso = crate::i18n::get_locale(&app.config.global_settings.language).msg_dialog_open;
    if let Ok((_, linhas)) = crossterm::terminal::size() {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = crossterm::queue!(
            out,
            crossterm::cursor::MoveTo(1, linhas.saturating_sub(1)),
            crossterm::style::SetColors(crossterm::style::Colors::new(
                crossterm::style::Color::Black,
                crossterm::style::Color::Yellow
            )),
            crossterm::style::Print(aviso),
            crossterm::style::ResetColor
        );
        let _ = out.flush();
    }
    app.redesenhar_tudo = true;

    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(escolha) => return escolha,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        // A thread do diálogo fica para trás se o usuário desistir; a resposta, se um dia
        // vier, cai num canal sem ninguém ouvindo.
        if event::poll(std::time::Duration::ZERO).unwrap_or(false) {
            if let Ok(Event::Key(k)) = event::read() {
                if k.kind == KeyEventKind::Press && k.code == KeyCode::Esc {
                    return None;
                }
            }
        }
    }
}

/// Ctrl+O vira Ctrl+Enter (abrir o seletor de pasta). Muitos terminais — os do Linux, o
/// tmux, SSH — entregam Ctrl+Enter como Enter comum, e o seletor nunca abria.
pub(crate) fn ctrl_o_abre_pasta(key: crossterm::event::KeyEvent) -> crossterm::event::KeyEvent {
    use crossterm::event::{KeyCode, KeyModifiers};
    if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('o') | KeyCode::Char('O')) {
        crossterm::event::KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)
    } else {
        key
    }
}

/// Ctrl+S saves like F2, which some terminals and laptops keep for themselves.
pub(crate) fn ctrl_s_saves(key: crossterm::event::KeyEvent) -> crossterm::event::KeyEvent {
    use crossterm::event::{KeyCode, KeyModifiers};
    if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S')) {
        crossterm::event::KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE)
    } else {
        key
    }
}
pub mod update;
