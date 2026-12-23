pub mod app;
pub mod layout;
pub mod theme;
pub mod screens;

use std::io;

use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};

use crate::models::AppConfig;
use app::Screen;
use screens::popups::{ui_help_popup, ui_verify_popup, ui_toast, ui_failure, ui_confirm_delete, handle_confirm_delete_keys, ui_confirm_delete_logs, handle_confirm_delete_logs_keys, ui_confirm_delete_cloud_profile, handle_confirm_delete_cloud_profile_keys, ui_warning, handle_warning_keys, ui_dry_run_popup, ui_unlock_secrets_popup, handle_unlock_secrets_keys, ui_set_recovery_passphrase_popup, handle_set_recovery_passphrase_keys, ui_confirm_remove_recovery_passphrase, handle_confirm_remove_recovery_passphrase_keys};
use screens::logs::{ui_logs, handle_logs_keys};
use screens::settings::{ui_settings, handle_settings_keys};
use screens::restore::{ui_restore, handle_restore_keys};
use screens::restore_browser::{ui_restore_browser, handle_restore_browser_keys};
use screens::dashboard::{ui_dashboard, handle_dashboard_keys};
use screens::job_form::{ui_job_form, handle_job_form_keys};
use screens::cloud_profiles::{ui_cloud_profiles, handle_cloud_profiles_keys, ui_cloud_profile_form, handle_cloud_profile_form_keys};

pub async fn run_tui(mut rx: tokio::sync::mpsc::UnboundedReceiver<String>, config: AppConfig) -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    // Only in the window that main opened for itself: another terminal belongs to the user.
    let own_window = cfg!(windows) && std::env::var("BAHMAN_CONSOLE_CLASSICO").is_ok() && !crate::system::sob_conpty();
    if own_window {
        execute!(stdout, crossterm::style::Print(window_background()))?;
    }
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = app::App::new(config);
    let res = run_app(&mut terminal, &mut app, &mut rx);

    disable_raw_mode()?;
    if own_window {
        execute!(terminal.backend_mut(), crossterm::style::Print("\x1b]111\x1b\\"))?;
    }
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Some(command) = &app.exit_command {
        let locale = crate::i18n::get_locale(&app.config.global_settings.language);
        println!("{command}");
        let ok = std::process::Command::new("sh").args(["-c", command]).status().is_ok_and(|s| s.success());
        if ok {
            println!("\n{}", locale.update_done);
        } else {
            println!("\n{}\n{command}", locale.update_install_failed);
        }
    }

    if let Err(err) = res {
        println!("{:?}", err)
    }

    Ok(())
}

/// Makes the program's color the background of the whole window. The interface only paints
/// whole lines, and the rest of a line at the bottom of a resized window kept another color.
fn window_background() -> String {
    let ratatui::style::Color::Rgb(r, g, b) = theme::COLOR_BG else { return String::new() };
    format!("\x1b]11;rgb:{r:02x}/{g:02x}/{b:02x}\x1b\\")
}

/// Soma o tamanho dos backups numa thread separada e devolve o resultado por canal.
/// Enquanto um cálculo estiver em andamento, não dispara outro.
fn spawn_storage_calc(app: &mut app::App) {
    if app.storage_calculating {
        return;
    }
    app.storage_calculating = true;
    let config = app.config.clone();
    let tx = app.storage_tx.clone();
    std::thread::spawn(move || {
        let total = crate::backup::calculate_total_storage(&config);
        let _ = tx.send(total);
    });
}

/// Os popups que ficam por cima de qualquer tela comem a tecla antes dela chegar ao
/// handler da tela. Devolve `true` quando consumiu.
///
/// Estava solto dentro do laço do `run_app`, que lê o teclado de verdade e por isso não
/// tem como ser testado.
fn popup_consumiu_a_tecla(app: &mut app::App, key: &crossterm::event::KeyEvent) -> bool {
    use crossterm::event::KeyCode;

    if app.update.is_some() {
        screens::update::handle_update_keys(app, key.code);
        return true;
    }

    if app.failure.is_some() {
        if matches!(key.code, KeyCode::Enter | KeyCode::Esc) {
            app.failure = None;
        }
        return true;
    }

    if app.verify_report.is_some() {
        if matches!(key.code, KeyCode::Enter | KeyCode::Esc) {
            app.verify_report = None;
        }
        return true;
    }

    if app.dry_run_report.is_some() {
        match key.code {
            KeyCode::Enter | KeyCode::Esc => app.dry_run_report = None,
            KeyCode::Char('r') | KeyCode::Char('R') => {
                // R dentro do ensaio dispara o backup de verdade.
                if let Some(report) = &app.dry_run_report {
                    let job_name = report.job_name.clone();
                    if let Some(job_idx) = app.config.jobs.iter().position(|j| j.name == job_name) {
                        app.dry_run_report = None;
                        if app.run_now(&[job_idx]) {
                            app.show_toast("Backup iniciado via Dry Run");
                        }
                    }
                }
            }
            _ => {}
        }
        return true;
    }

    if app.show_help {
        app.show_help = false;
        return true;
    }

    false
}

/// Aplica o resultado do login do Google. `target` é o formulário de perfil que disparou
/// o fluxo; ele roda em background por até 3 minutos, e sem essa conferência o token
/// podia ser gravado em cima de outro perfil que o usuário tivesse aberto nesse meio.
fn aplicar_token_oauth(app: &mut app::App, res: Result<String, String>, target: Option<Option<usize>>) {
    let mesmo_formulario = matches!(&app.screen, Screen::CloudProfileForm(idx) if Some(*idx) == target);
    match res {
        Ok(token) => {
            if mesmo_formulario {
                app.profile_form.refresh_token = token;
                app.show_toast("Token OAuth gerado com sucesso!");
            } else {
                app.show_toast("Token OAuth gerado, mas o formulário foi fechado — gere novamente se precisar.");
            }
        }
        Err(e) => {
            app.show_toast(&format!("Erro OAuth: {}", e));
        }
    }
}

fn finish_restore(app: &mut app::App, done: app::restore::RestoreDone) {
    app.restore.running = false;
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    match done.result {
        Ok(Some(total)) => {
            app.logs.push(format!(
                "{}: {} {} '{}'",
                locale.browser_done, total, locale.browser_bytes_from, done.snapshot_name,
            ));
            app.show_toast(locale.msg_restore_success);
        }
        Ok(None) => {
            app.logs.push(format!("{} {}", locale.msg_restore_success, done.snapshot_name));
        }
        Err(e) => {
            // The files that failed were named along the way, in warnings no screen shows.
            let details = app.logs[app.restore.first_log.min(app.logs.len())..].iter()
                .filter(|m| m.starts_with('⚠'))
                .fold(String::new(), |text, m| text + "\n" + m);
            app.failure = Some(format!("{} {}\n{}\n{}", locale.msg_restore_error, done.snapshot_name, e, details));
        }
    }
    app.screen = Screen::Logs;
}

fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut app::App,
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
) -> io::Result<()> {
    let mut last_storage_calc = std::time::Instant::now();
    let mut last_log_refresh = std::time::Instant::now();
    let mut last_status_refresh = std::time::Instant::now();
    app.storage_history = crate::database::get_storage_history(20).unwrap_or_default();
    spawn_storage_calc(app);
    let pedido_de_foco = crate::system::caminho_pedido_de_foco();
    if app.config.global_settings.check_updates {
        crate::atualizacao::verificar_em_segundo_plano();
    }

    loop {
        if std::mem::take(&mut app.redesenhar_tudo) {
            terminal.clear()?;
        }
        terminal.draw(|f| ui(f, app))?;

        // H8: a cada 30s, e o cálculo em si roda fora desta thread — `dir_size` percorre
        // a pasta de backups inteira e, num destino grande, congelava a TUI por segundos
        // (sem desenhar e sem ler teclado) em cada passada.
        if last_storage_calc.elapsed() >= std::time::Duration::from_secs(30) {
            spawn_storage_calc(app);

            if let Ok(new_config) = crate::models::AppConfig::load() {
                app.config = new_config;
            }

            last_storage_calc = std::time::Instant::now();
        }

        if let Ok(total) = app.storage_rx.try_recv() {
            app.storage_calculating = false;
            app.total_storage_bytes = total;
            let _ = crate::database::record_storage_stats(total, 0);
            app.storage_history = crate::database::get_storage_history(20).unwrap_or_default();
        }

        if (app.screen == Screen::Logs || app.screen == Screen::Dashboard) && last_log_refresh.elapsed() >= std::time::Duration::from_secs(1) {
            app.reload_logs();
            last_log_refresh = std::time::Instant::now();
        }

        // M: JobStatus::read é uma conexão TCP síncrona por job — reconsultar a cada
        // frame de renderização (antes) escalava com o número de jobs e bloqueava a UI.
        if app.screen == Screen::Dashboard && last_status_refresh.elapsed() >= std::time::Duration::from_millis(500) {
            app.refresh_job_statuses();
            last_status_refresh = std::time::Instant::now();
        }

        while let Ok(log_msg) = rx.try_recv() {
            app.logs.push(log_msg);
        }

        // Progresso e desfecho de uma restauração rodando fora desta thread.
        while let Ok(msg) = app.restore_log_rx.try_recv() {
            app.logs.push(msg);
        }
        if let Ok(done) = app.restore_done_rx.try_recv() {
            finish_restore(app, done);
        }

        app.poll_update();

        if let Ok(res) = app.verify_rx.try_recv() {
            app.is_verifying = false;
            match res {
                Ok(report) => app.verify_report = Some(report),
                Err(e) => app.show_toast(&format!("Erro Verify: {}", e)),
            }
        }

        if let Ok(res) = app.dry_run_rx.try_recv() {
            app.is_dry_running = false;
            match res {
                Ok(report) => app.dry_run_report = Some(report),
                Err(e) => app.show_toast(&format!("Erro Dry Run: {}", e)),
            }
        }

        if let Ok(res) = app.startup_rx.try_recv() {
            app.is_toggling_startup = false;
            let locale = crate::i18n::get_locale(&app.config.global_settings.language);
            match res {
                Ok(new_state) => {
                    app.startup_enabled_cache = new_state;
                    let msg = if new_state { locale.msg_startup_enabled } else { locale.msg_startup_disabled };
                    app.show_toast(msg);
                }
                Err(e) => {
                    app.show_toast(&format!("{} {}", locale.msg_startup_error, e));
                }
            }
        }

        // Outra instancia pedindo que esta janela volte para a frente.
        crate::system::atender_pedido_de_foco(&pedido_de_foco);

        if crossterm::event::poll(std::time::Duration::from_millis(100))? {
            if let crossterm::event::Event::Key(key) = crossterm::event::read()? {
                // M9: Incluir Repeat para navegação contínua ao segurar tecla
                if (key.kind == crossterm::event::KeyEventKind::Press
                    || key.kind == crossterm::event::KeyEventKind::Repeat)
                    && !popup_consumiu_a_tecla(app, &key)
                {
                    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
                    match &app.screen {
                        Screen::Dashboard => handle_dashboard_keys(app, key),
                        Screen::Logs => handle_logs_keys(app, key),
                        Screen::Settings => handle_settings_keys(app, key),
                        Screen::AddJob => handle_job_form_keys(app, key, None),
                        Screen::EditJob(idx) => {
                            let idx = *idx;
                            handle_job_form_keys(app, key, Some(idx));
                        }
                        Screen::ConfirmDelete(mode, step) => {
                            let mode = mode.clone();
                            let step = *step;
                            handle_confirm_delete_keys(app, key.code, mode, step);
                        }
                        Screen::ConfirmDeleteLogs(mode) => {
                            let mode = mode.clone();
                            handle_confirm_delete_logs_keys(app, key.code, mode);
                        }
                        Screen::ConfirmDeleteCloudProfile(index) => {
                            let index = *index;
                            handle_confirm_delete_cloud_profile_keys(app, key.code, index, locale);
                        }
                        Screen::Restore(job_idx) => {
                            let idx = *job_idx;
                            handle_restore_keys(app, key, idx);
                        }
                        Screen::RestoreBrowser(job_idx) => {
                            let idx = *job_idx;
                            handle_restore_browser_keys(app, key, idx);
                        }
                        Screen::CloudProfiles => handle_cloud_profiles_keys(app, key),
                        Screen::CloudProfileForm(idx) => {
                            let i = *idx;
                            handle_cloud_profile_form_keys(app, key, i, locale);
                        }
                        Screen::Warning => handle_warning_keys(app, key.code),
                        Screen::UnlockSecrets => handle_unlock_secrets_keys(app, key),
                        Screen::SetRecoveryPassphrase => handle_set_recovery_passphrase_keys(app, key),
                        Screen::ConfirmRemoveRecoveryPassphrase => handle_confirm_remove_recovery_passphrase_keys(app, key.code),
                    }
                }
            }
        }

        // Check OAuth completion
        if let Some(rx) = &app.oauth_rx {
            if let Ok(res) = rx.try_recv() {
                app.oauth_rx = None;
                let target = app.oauth_target.take();
                aplicar_token_oauth(app, res, target);
            }
        }

        if app.should_quit {
            return Ok(());
        }
    }
}

fn ui(f: &mut ratatui::Frame, app: &mut app::App) {
    let screen = app.screen.clone();
    let locale = crate::i18n::get_locale(&app.config.global_settings.language);
    match screen {
        Screen::Dashboard => ui_dashboard(f, app, locale),
        Screen::Logs => ui_logs(f, app, locale),
        Screen::Settings => ui_settings(f, app, locale),
        Screen::AddJob => ui_job_form(f, app, locale.form_new_job, locale),
        Screen::EditJob(_) => ui_job_form(f, app, locale.form_edit_job, locale),
        Screen::ConfirmDelete(mode, step) => {
            ui_dashboard(f, app, locale);
            ui_confirm_delete(f, &app.config.jobs, &mode, step, locale);
        }
        Screen::ConfirmDeleteLogs(mode) => {
            ui_logs(f, app, locale);
            ui_confirm_delete_logs(f, &mode, locale);
        }
        Screen::ConfirmDeleteCloudProfile(index) => {
            ui_cloud_profiles(f, app, locale);
            ui_confirm_delete_cloud_profile(f, app, index, locale);
        }
        Screen::Restore(_) => ui_restore(f, app, locale),
        Screen::RestoreBrowser(_) => ui_restore_browser(f, app, locale),
        Screen::CloudProfiles => ui_cloud_profiles(f, app, locale),
        Screen::CloudProfileForm(idx) => ui_cloud_profile_form(f, app, idx.is_some(), locale),
        Screen::Warning => {
            ui_dashboard(f, app, locale);
            ui_warning(f, app, locale);
        }
        Screen::UnlockSecrets => {
            ui_dashboard(f, app, locale);
            ui_unlock_secrets_popup(f, app, locale);
        }
        Screen::SetRecoveryPassphrase => {
            ui_settings(f, app, locale);
            ui_set_recovery_passphrase_popup(f, app, locale);
        }
        Screen::ConfirmRemoveRecoveryPassphrase => {
            ui_settings(f, app, locale);
            ui_confirm_remove_recovery_passphrase(f, locale);
        }
    }

    if app.show_help {
        ui_help_popup(f, locale);
    }

    if let Some(report) = &app.verify_report {
        let report_clone = report.clone();
        ui_verify_popup(f, &report_clone, locale);
    }

    if let Some(report) = &app.dry_run_report {
        let report_clone = report.clone();
        ui_dry_run_popup(f, &report_clone, locale);
    }

    if let (Some(step), Some(version)) = (&app.update, crate::atualizacao::disponivel()) {
        screens::update::ui_update(f, step, version, locale);
    }

    if let Some(msg) = &app.failure {
        ui_failure(f, msg, locale);
    }

    if let Some((msg, time)) = &app.toast {
        if time.elapsed() < std::time::Duration::from_secs(3) {
            ui_toast(f, msg);
        } else {
            app.toast = None;
        }
    }

    // A paleta é escura e não pinta fundo: num terminal de tema claro o texto claro sumia.
    // Pintar o fundo padrão do quadro inteiro (popups com `Clear` incluídos) resolve todos.
    for cell in f.buffer_mut().content.iter_mut() {
        if cell.bg == ratatui::style::Color::Reset {
            cell.bg = theme::COLOR_BG;
        }
        if cell.fg == ratatui::style::Color::Reset {
            cell.fg = theme::COLOR_TEXT;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::models::{AppConfig, CloudProfile, CloudProvider, CloudSettings};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{backend::TestBackend, Terminal};

    fn config_de_exemplo() -> AppConfig {
        // Nem GlobalSettings nem JobConfig derivam Default; os campos que faltam vêm
        // dos defaults do serde, como nos testes do engine.
        let mut gs: crate::models::GlobalSettings = serde_json::from_str(
            r#"{"destination":"","interval_seconds":3600,"retention_limit":5,
                "run_delayed_backups":false}"#,
        )
        .unwrap();
        gs.destination = "C:\\destino\\com nome longo e acentuação".to_string();
        gs.encryption_key = "chave-secreta".to_string();
        let mut jobs = Vec::new();
        for (i, nome) in ["Documentos", "Fotos da família — 2026", "x"].iter().enumerate() {
            let mut j: crate::models::JobConfig = serde_json::from_str(
                r#"{"job_id":"j","name":"n","source_path":"","destination_path":"",
                    "backup_format":"Folder","retention_limit":3,"interval_seconds":3600,
                    "is_enabled":true,"use_global_interval":false,
                    "use_global_destination":false,"use_global_limit":true,
                    "last_backup_time":null,"next_backup_time":null}"#,
            )
            .unwrap();
            j.job_id = format!("job-{}", i);
            j.name = nome.to_string();
            j.source_path = format!("C:\\origem\\{}", nome);
            j.destination_path = gs.destination.clone();
            j.is_enabled = i % 2 == 0;
            j.next_backup_time = Some(chrono::Utc::now());
            jobs.push(j);
        }
        AppConfig {
            global_settings: gs,
            cloud_profiles: vec![CloudProfile {
                id: "perfil-1".to_string(),
                name: "Servidor da firma".to_string(),
                // CloudSettings implementa Drop (zera as credenciais), então nada de
                // ..Default::default() aqui.
                settings: CloudSettings {
                    enabled: true,
                    provider: CloudProvider::Sftp,
                    bucket: String::new(),
                    region: String::new(),
                    endpoint: String::new(),
                    host: "backup.exemplo.com".to_string(),
                    port: 22,
                    access_key: "bruno".to_string(),
                    secret_key: "senha".to_string(),
                    refresh_token: String::new(),
                },
            }],
            jobs,
            secrets_needs_unlock: false,
        }
    }

    fn app_de_exemplo() -> app::App {
        app::App::new(config_de_exemplo())
    }

    /// Todas as telas, incluindo as que abrem popup por cima de outra.
    fn todas_as_telas() -> Vec<Screen> {
        vec![
            Screen::Dashboard,
            Screen::Logs,
            Screen::Settings,
            Screen::AddJob,
            Screen::EditJob(0),
            Screen::ConfirmDelete(app::DeleteMode::Single(0), 1),
            Screen::ConfirmDelete(app::DeleteMode::Multiple(vec![0, 1]), 2),
            Screen::ConfirmDeleteLogs(app::LogDeleteMode::All),
            Screen::ConfirmDeleteCloudProfile(0),
            Screen::Restore(0),
            Screen::RestoreBrowser(0),
            Screen::CloudProfiles,
            Screen::CloudProfileForm(None),
            Screen::CloudProfileForm(Some(0)),
            Screen::Warning,
            Screen::UnlockSecrets,
            Screen::SetRecoveryPassphrase,
            Screen::ConfirmRemoveRecoveryPassphrase,
        ]
    }

    fn desenhar(app: &mut app::App, largura: u16, altura: u16) {
        let mut terminal = Terminal::new(TestBackend::new(largura, altura)).unwrap();
        let quadro = terminal.draw(|f| ui(f, app)).unwrap();
        // Nada pode ficar com a cor padrão do terminal: num tema claro o texto some.
        assert!(quadro.buffer.content.iter().all(|c| c.bg != ratatui::style::Color::Reset && c.fg != ratatui::style::Color::Reset));
    }

    /// Um pânico no desenho não trava uma tela: derruba a TUI inteira, e só aparece
    /// quando o usuário abre aquela tela naquele tamanho de janela. Já aconteceu de
    /// verdade — um token com acento cortado no meio de um caractere.
    #[test]
    fn painel_mostra_versao_nova_no_rodape() {
        crate::atualizacao::simular("9.9.9");
        let mut app = app_de_exemplo();
        app.screen = Screen::Dashboard;
        let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
        let quadro = terminal.draw(|f| ui(f, &mut app)).unwrap();
        let texto: String = quadro.buffer.content.iter().map(|c| c.symbol()).collect();
        assert!(texto.contains("9.9.9 dispon") || texto.contains("9.9.9 avail"), "aviso de versão nova não apareceu no painel");
        assert!(texto.contains("[U]"));
    }

    fn texto_da_tela(app: &mut app::App, largura: u16, altura: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(largura, altura)).unwrap();
        let quadro = terminal.draw(|f| ui(f, app)).unwrap();
        quadro.buffer.content.iter().map(|c| c.symbol()).collect()
    }

    /// The rows of the screen, to check what is really visible.
    fn screen_rows(app: &mut app::App, width: u16, height: u16) -> Vec<String> {
        let text: Vec<char> = texto_da_tela(app, width, height).chars().collect();
        text.chunks(width as usize).map(|row| row.iter().collect()).collect()
    }

    /// The classic console ignores the command when it is not exactly in this form.
    #[test]
    fn the_window_background_is_the_color_of_the_interface() {
        assert_eq!(window_background(), "\x1b]11;rgb:00/00/00\x1b\\");
    }

    #[test]
    fn a_low_window_shows_the_selected_field_and_the_keys() {
        let mut app = app_de_exemplo();
        app.restore.snapshots = vec![crate::backup::restore::RestoreSnapshot {
            display_name: "20260101_000000".to_string(),
            path: std::path::PathBuf::from("x"),
            kind: crate::backup::restore::SnapshotKind::Zip,
        }];
        app.config.global_settings.retention_mode = crate::models::RetentionMode::GFS;
        let locale = crate::i18n::get_locale(&app.config.global_settings.language);

        for screen in [Screen::Settings, Screen::AddJob, Screen::CloudProfileForm(None), Screen::Restore(0)] {
            for height in [12, 16, 24] {
                app.screen = screen.clone();
                (app.settings.field, app.job.field, app.profile_field, app.restore.field) = (0, 0, 0, 0);
                for code in [KeyCode::Down, KeyCode::Up] {
                    let mut previous = String::new();
                    for step in 0..40 {
                        let rows = screen_rows(&mut app, 80, height);
                        let at = format!("{screen:?} {height} {code:?} {step}:\n{}", rows.join("\n"));
                        // The button of the restore screen has no arrow.
                        let selected = rows.iter().find(|r| r.contains('▸')).cloned().unwrap_or_else(|| {
                            assert!(matches!(screen, Screen::Restore(_)), "the selection is out of sight: {at}");
                            rows.iter().find(|r| r.contains(locale.restore_confirm.trim())).cloned().expect(&at)
                        });
                        assert!(rows.iter().any(|r| r.contains("ESC")), "no keys: {at}");
                        if screen == Screen::Settings {
                            assert!(rows.iter().any(|r| r.contains("Ctrl+P:")), "keys cut: {at}");
                        }
                        if let Some(keys) = rows.iter().position(|r| r.contains("↑↓")) {
                            assert!(rows[keys - 1].replace('│', "").trim().is_empty(), "no space above the keys: {at}");
                        }
                        if selected == previous {
                            assert!(step > 1, "the keys do not move: {at}");
                            break;
                        }
                        previous = selected;
                        match screen {
                            Screen::Settings => handle_settings_keys(&mut app, tecla(code)),
                            Screen::AddJob => handle_job_form_keys(&mut app, tecla(code), None),
                            Screen::Restore(_) => handle_restore_keys(&mut app, tecla(code), 0),
                            _ => handle_cloud_profile_form_keys(&mut app, tecla(code), None, locale),
                        }
                    }
                }
            }
        }

        // Back at the first field, the title of its group shows too.
        app.screen = Screen::Settings;
        let rows = screen_rows(&mut app, 80, 12);
        assert!(rows.iter().any(|r| r.contains(locale.cat_general)), "{}", rows.join("\n"));
    }

    /// The footer promises Ctrl+S: a repeated name is refused only when something tries to save.
    #[test]
    fn ctrl_s_saves_the_job_while_typing_or_not() {
        let mut app = app_de_exemplo();
        let locale = crate::i18n::get_locale(&app.config.global_settings.language);
        let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
        for editing in [false, true] {
            app.screen = Screen::AddJob;
            app.job.data = app::JobFormData::from_job(&app.config.jobs[0]);
            app.job.field = 0;
            app.job.editing = editing;
            app.job.input = app.config.jobs[0].name.clone();
            app.toast = None;
            handle_job_form_keys(&mut app, ctrl_s, None);
            assert_eq!(app.toast.as_ref().map(|t| t.0.as_str()), Some(locale.msg_duplicate_job_name), "editing: {editing}");
        }
    }

    /// The user may be away during a long restore: the reason of a failure waits for them.
    #[test]
    fn a_failed_restore_stays_on_screen_with_its_reason() {
        let mut app = app_de_exemplo();
        app.logs.push("⚠ aviso antigo".to_string());
        app.restore.first_log = app.logs.len();
        app.logs.push("⚠ foto.jpg: acesso negado".to_string());
        finish_restore(&mut app, app::restore::RestoreDone {
            snapshot_name: "Fotos_20260101_000000".to_string(),
            result: Err("1 arquivo(s) não restaurado(s)".to_string()),
        });
        let screen = texto_da_tela(&mut app, 100, 30);
        assert!(screen.contains("1 arquivo(s) não restaurado(s)") && screen.contains("foto.jpg: acesso negado"), "{screen}");
        assert!(!screen.contains("aviso antigo"));
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Char('d'))) && app.failure.is_some());
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Enter)) && app.failure.is_none());
        app.failure = Some("x".repeat(3000));
        for (width, height) in [(80, 24), (20, 6), (1, 1)] {
            desenhar(&mut app, width, height);
        }
    }

    #[test]
    fn the_delete_question_names_the_jobs() {
        let mut app = app_de_exemplo();
        for (mode, step) in [(app::DeleteMode::Multiple(vec![0, 1]), 1), (app::DeleteMode::Multiple(vec![0, 1]), 2)] {
            app.screen = Screen::ConfirmDelete(mode, step);
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            let frame = terminal.draw(|f| ui(f, &mut app)).unwrap();
            // Only the red box: the names are also in the list behind it.
            let text: String = frame.buffer.content.iter().filter(|c| c.bg == theme::COLOR_DANGER).map(|c| c.symbol()).collect();
            assert!(text.contains("Documentos") && text.contains("Fotos da família") && text.contains("(Y/Enter)"), "{text}");
        }
    }

    #[test]
    fn a_janela_de_atualizacao_pergunta_antes_e_esc_desiste() {
        use crate::atualizacao::Package;
        use app::update::UpdateStep;
        crate::atualizacao::simular("9.9.9");
        let mut app = app_de_exemplo();
        app.screen = Screen::Dashboard;
        handle_dashboard_keys(&mut app, tecla(KeyCode::Char('u')));
        assert!(matches!(app.update, Some(UpdateStep::Ask { .. })), "nada pode ser baixado sem confirmação");
        assert!(app.update_seen, "depois de vista, para de piscar");

        app.update = Some(UpdateStep::Ask { package: Package::Deb });
        let texto = texto_da_tela(&mut app, 120, 30);
        assert!(texto.contains("9.9.9") && texto.contains(env!("CARGO_PKG_VERSION")));
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Esc)));
        assert!(app.update.is_none());
    }

    #[test]
    fn a_atualizacao_nao_comeca_com_trabalho_em_andamento() {
        use app::update::UpdateStep;
        crate::atualizacao::simular("9.9.9");
        let mut app = app_de_exemplo();
        app.restore.running = true;
        app.update = Some(UpdateStep::Ask { package: crate::atualizacao::Package::Deb });
        popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Enter));
        assert!(matches!(app.update, Some(UpdateStep::Failed(_))));
    }

    #[test]
    fn cancelar_o_download_impede_a_instalacao() {
        use app::update::UpdateStep;
        use std::sync::{atomic::*, mpsc, Arc};
        crate::atualizacao::simular("9.9.9");
        let mut app = app_de_exemplo();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        app.update = Some(UpdateStep::Downloading {
            package: crate::atualizacao::Package::Deb, percent: Arc::new(AtomicU8::new(50)), cancel: cancel.clone(), rx,
        });
        assert!(texto_da_tela(&mut app, 120, 30).contains("50%"));
        popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Esc));
        let _ = tx.send(Ok("setup.exe".into()));
        app.poll_update();
        assert!(cancel.load(Ordering::Relaxed) && app.update.is_none() && !app.should_quit);
    }

    #[test]
    fn no_linux_o_comando_sai_no_terminal_depois_de_fechar() {
        use app::update::UpdateStep;
        crate::atualizacao::simular("9.9.9");
        let mut app = app_de_exemplo();
        let real = "sudo apt install '/home/fulano/.cache/bahckup-manager-update/bahman_1.0.1_amd64.deb' && systemctl --user restart bahckup-manager";
        app.update = Some(UpdateStep::Command(real.to_string()));
        let tela = texto_da_tela(&mut app, 80, 24);
        assert!(tela.contains("[Enter] Instalar") && tela.contains("restart bahckup-manager"), "{tela}");
        for (largura, altura) in [(80, 24), (20, 6), (1, 1)] {
            app.update = Some(UpdateStep::Command("sudo apt install x.deb".to_string()));
            desenhar(&mut app, largura, altura);
        }
        popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Enter));
        assert!(app.should_quit);
        assert_eq!(app.exit_command.as_deref(), Some("sudo apt install x.deb"));
    }

    #[test]
    fn todas_as_telas_desenham_em_tamanhos_normais_e_absurdos() {
        // One App for the 90 combinations: `App::new` asks the Task Scheduler.
        let mut app = app_de_exemplo();
        for tela in todas_as_telas() {
            for (largura, altura) in [(120, 40), (80, 24), (40, 12), (8, 4), (1, 1)] {
                app.screen = tela.clone();
                if matches!(tela, Screen::RestoreBrowser(_)) {
                    app.browser.path = "sub/deep".to_string();
                }
                desenhar(&mut app, largura, altura);
            }
        }
    }

    /// Os popups que ficam por cima de qualquer tela.
    #[test]
    fn os_popups_de_cima_desenham_sobre_todas_as_telas() {
        let mut app = app_de_exemplo();
        for tela in todas_as_telas() {
            for (largura, altura) in [(100, 30), (20, 6)] {
                app.screen = tela.clone();
                app.show_help = true;
                app.toast = Some((
                    "salvo com acentuação — e um texto bem mais comprido do que a tela".to_string(),
                    std::time::Instant::now(),
                ));
                app.dry_run_report = Some(crate::backup::DryRunReport {
                    job_name: "Documentos".to_string(),
                    new_files: vec![("a.txt".to_string(), 10)],
                    modified_files: vec![("b.txt".to_string(), 20)],
                    deleted_files: vec!["c.txt".to_string()],
                    total_bytes_to_copy: 30,
                    estimated_duration_secs: 1.5,
                    next_full_in: Some(2),
                });
                desenhar(&mut app, largura, altura);
            }
        }
    }

    #[test]
    fn dashboard_vazio_e_busca_sem_resultado_desenham() {
        let mut app = app::App::new(AppConfig {
            jobs: vec![],
            cloud_profiles: vec![],
            ..config_de_exemplo()
        });
        app.screen = Screen::Dashboard;
        desenhar(&mut app, 80, 24);

        let mut app = app_de_exemplo();
        app.screen = Screen::Dashboard;
        app.searching = true;
        app.search_query = "não existe nenhum job assim".to_string();
        app.cursor_pos = app.search_query.chars().count();
        desenhar(&mut app, 80, 24);
    }

    /// O aviso some sozinho depois de 3 s — quem o apaga é o próprio desenho.
    #[test]
    fn o_toast_some_sozinho_depois_de_tres_segundos() {
        let mut app = app_de_exemplo();
        app.show_toast("salvo");
        desenhar(&mut app, 80, 24);
        assert!(app.toast.is_some(), "recém-criado, o aviso tem de aparecer");

        app.toast = Some((
            "antigo".to_string(),
            std::time::Instant::now() - std::time::Duration::from_secs(4),
        ));
        desenhar(&mut app, 80, 24);
        assert!(app.toast.is_none(), "passados 3 s o aviso tem de sair sozinho");
    }

    /// Só o modo deduplicado cifra. O campo de senha aparecia justamente nos outros, onde
    /// não fazia nada, e os arquivos subiam para a nuvem abertos sem ninguém ser avisado.
    #[test]
    fn o_formulario_so_oferece_senha_no_modo_que_cifra() {
        use crate::models::BackupMode::*;
        use crate::tui::app::JobField;
        let mut app = app_de_exemplo();
        app.screen = Screen::AddJob;
        for modo in [Full, SmartFull, IncrementalFile, DeduplicatedBlock] {
            let cifra = modo == DeduplicatedBlock;
            app.job.data.backup_mode = modo;
            assert_eq!(app.visible_job_fields().contains(&JobField::EncryptionKey), cifra);

            let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
            term.draw(|f| crate::tui::screens::job_form::ui_job_form(f, &app, "t", crate::i18n::get_locale(&app.config.global_settings.language))).unwrap();
            let tela: String = term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
            let aviso = tela.contains("NÃO cifrado") || tela.contains("NOT encrypted");
            assert_eq!(aviso, !cifra, "há senha global configurada: o modo sem cifra tem de avisar");
        }
    }

    #[test]
    fn trocar_a_senha_avisa_para_guardar_a_antiga() {
        let mut app = app_de_exemplo();
        app.avisar_troca_de_senha("", "nova");
        app.avisar_troca_de_senha("igual", "igual");
        assert!(app.toast.is_none(), "sem senha anterior não há nada a guardar");

        app.avisar_troca_de_senha("antiga", "nova");
        let msg = app.toast.as_ref().unwrap().0.clone();
        assert!(app.logs.contains(&msg), "o aviso também fica nos logs");
        desenhar(&mut app, 80, 24);
        assert!(app.toast.is_some());
    }

    // === popup_consumiu_a_tecla: o que os popups comem antes da tela ===

    fn tecla(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn relatorio(job: &str) -> crate::backup::DryRunReport {
        crate::backup::DryRunReport {
            job_name: job.to_string(),
            new_files: vec![],
            modified_files: vec![],
            deleted_files: vec![],
            total_bytes_to_copy: 0,
            estimated_duration_secs: 0.0,
            next_full_in: None,
        }
    }

    #[test]
    fn sem_popup_aberto_a_tecla_passa_para_a_tela() {
        let mut app = app_de_exemplo();
        assert!(!popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Char('a'))));
    }

    #[test]
    fn o_popup_de_verificacao_come_a_tecla_e_so_sai_com_enter_ou_esc() {
        let mut app = app_de_exemplo();
        app.verify_report = Some(crate::backup::verify::VerifyReport {
            job_name: "Documentos".to_string(),
            total_blocks: 10,
            ok_blocks: 10,
            corrupt_blocks: vec![],
            missing_blocks: vec![],
            duration_ms: 5,
        });

        // Qualquer tecla é consumida — senão o 'a' abriria o formulário atrás do popup.
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Char('a'))));
        assert!(app.verify_report.is_some(), "só Enter/Esc fecham");

        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Esc)));
        assert!(app.verify_report.is_none());
    }

    #[test]
    fn a_ajuda_fecha_com_qualquer_tecla_e_nao_deixa_ela_vazar() {
        let mut app = app_de_exemplo();
        app.show_help = true;
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Char('q'))));
        assert!(!app.show_help);
        assert!(!app.should_quit, "a tecla que fechou a ajuda não pode também encerrar a TUI");
    }

    #[test]
    fn enter_fecha_o_relatorio_do_ensaio() {
        let mut app = app_de_exemplo();
        app.dry_run_report = Some(relatorio("Documentos"));
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Enter)));
        assert!(app.dry_run_report.is_none());
    }

    /// R no relatório do ensaio manda rodar o backup de verdade. Um nome que não está
    /// mais na lista (job apagado enquanto o relatório estava aberto) não pode derrubar
    /// nem disparar outro job.
    #[test]
    fn r_no_ensaio_nao_dispara_job_que_nao_existe_mais() {
        let mut app = app_de_exemplo();
        app.dry_run_report = Some(relatorio("job que foi apagado"));
        assert!(popup_consumiu_a_tecla(&mut app, &tecla(KeyCode::Char('r'))));
        assert!(app.dry_run_report.is_some(), "sem job correspondente, nada acontece");
        assert!(app.toast.is_none());
    }

    // === aplicar_token_oauth ===

    #[test]
    fn o_token_vai_para_o_formulario_que_pediu_o_login() {
        let mut app = app_de_exemplo();
        app.screen = Screen::CloudProfileForm(Some(0));
        aplicar_token_oauth(&mut app, Ok("1//refresh".to_string()), Some(Some(0)));
        assert_eq!(app.profile_form.refresh_token, "1//refresh");
    }

    /// O login roda em background por até 3 minutos. Se nesse meio o usuário abriu outro
    /// perfil, o token não pode cair nele.
    #[test]
    fn o_token_nao_entra_num_formulario_que_nao_pediu_o_login() {
        let mut app = app_de_exemplo();
        app.screen = Screen::CloudProfileForm(Some(1)); // outro perfil
        aplicar_token_oauth(&mut app, Ok("1//refresh".to_string()), Some(Some(0)));
        assert!(app.profile_form.refresh_token.is_empty(), "token gravado no perfil errado");
        assert!(app.toast.is_some(), "o usuário tem de ser avisado de que o token não foi aplicado");
    }

    #[test]
    fn o_token_nao_entra_se_o_formulario_ja_foi_fechado() {
        let mut app = app_de_exemplo();
        app.screen = Screen::Dashboard;
        aplicar_token_oauth(&mut app, Ok("1//refresh".to_string()), Some(Some(0)));
        assert!(app.profile_form.refresh_token.is_empty());
    }

    #[test]
    fn erro_no_login_vira_aviso_e_nao_apaga_o_token_que_ja_existia() {
        let mut app = app_de_exemplo();
        app.screen = Screen::CloudProfileForm(None);
        app.profile_form.refresh_token = "token-antigo".to_string();
        aplicar_token_oauth(&mut app, Err("Timeout de 3 minutos excedido.".to_string()), Some(None));
        assert_eq!(app.profile_form.refresh_token, "token-antigo");
        assert!(app.toast.as_ref().unwrap().0.contains("Timeout"));
    }
}
