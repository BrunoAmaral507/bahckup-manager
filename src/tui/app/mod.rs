pub mod state;
pub mod input_helper;
pub mod settings;
pub mod jobs;
pub mod restore;
pub mod update;

pub use state::{
    Screen, DeleteMode, LogDeleteMode, SettingsField, JobField, CloudProfileField, RestoreField,
    BrowserEntry, BrowserState, JobFormState, SettingsState, RestoreState,
    JobFormData, CloudProfileFormData, UnlockSecretsState, SetPassphraseState
};

pub use input_helper::{format_duration_friendly, handle_text_key, TextEdit};

use crate::models::AppConfig;
use ratatui::widgets::TableState;

/// Primeiros `max` **caracteres** de `s`.
///
/// `&s[..n]` corta por byte e entra em pânico se `n` cair no meio de um caractere — era o
/// que acontecia ao exibir um token do Telegram contendo acento, e no caminho de desenho,
/// ou seja, derrubando a TUI já na abertura da tela.
pub fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

pub struct App {
    pub should_quit: bool,
    pub logs: Vec<String>,
    pub config: AppConfig,
    pub table_state: TableState,
    pub screen: Screen,

    // Search
    pub search_query: String,
    pub searching: bool,

    // Database Logs
    pub db_logs: Vec<crate::database::LogEntry>,
    pub db_logs_state: TableState,
    pub log_search_query: String,
    pub log_searching: bool,

    // Batch selection
    pub selected_jobs: Vec<bool>,

    // Form fields for Settings
    pub settings: SettingsState,

    // Form fields for Add/Edit Job
    pub job: JobFormState,

    // Stats
    pub total_storage_bytes: u64,

    // M: cache do status de execução de cada job (por job_id). Sem isso, o Dashboard
    // chamava JobStatus::read (conexão TCP síncrona por job) a cada frame de renderização
    // — bloqueando o loop inteiro, escalando linearmente com o número de jobs. Atualizado
    // só periodicamente pelo loop principal (tui/mod.rs), não a cada desenho de tela.
    pub job_status_cache: std::collections::HashMap<String, crate::models::JobStatus>,

    // Restore state
    pub restore: RestoreState,

    // Granular Restore Browser
    pub browser: BrowserState,

    // Sparklines history
    pub storage_history: Vec<(u64, u64)>,

    // Cloud Profiles
    pub profile_table_state: TableState,
    pub profile_field: usize,
    pub profile_input: String,
    pub profile_editing: bool,
    pub profile_form: CloudProfileFormData,

    // UI enhancements
    pub show_help: bool,
    pub toast: Option<(String, std::time::Instant)>,
    /// Why something failed, shown until a key closes it.
    pub failure: Option<String>,
    /// Algo escreveu direto no terminal, fora do ratatui: o próximo quadro tem de ser inteiro.
    pub redesenhar_tudo: bool,

    // Verify report
    pub verify_report: Option<crate::backup::verify::VerifyReport>,
    /// Update window, above any screen.
    pub update: Option<update::UpdateStep>,
    /// The notice stops blinking once the user has opened the window.
    pub update_seen: bool,
    /// Printed after leaving the interface, where the user can select and copy it.
    /// Linux update: shell command run in the terminal once the interface has closed.
    pub exit_command: Option<String>,
    pub is_verifying: bool,
    /// Resultado do cálculo de armazenamento feito fora da thread de desenho.
    pub storage_rx: std::sync::mpsc::Receiver<u64>,
    pub storage_tx: std::sync::mpsc::Sender<u64>,
    /// Evita disparar um segundo cálculo enquanto o anterior ainda roda.
    pub storage_calculating: bool,

    pub verify_rx: std::sync::mpsc::Receiver<Result<crate::backup::verify::VerifyReport, String>>,
    pub verify_tx: std::sync::mpsc::Sender<Result<crate::backup::verify::VerifyReport, String>>,

    // OAuth
    pub oauth_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    // H: qual formulário de perfil estava aberto quando o OAuth foi disparado
    // (None = criando novo perfil, Some(i) = editando o perfil de índice i). O fluxo
    // roda em background por até 3 minutos — sem isso, se o usuário navegasse para editar
    // outro perfil nesse meio-tempo, o token acabava sendo gravado no formulário errado.
    pub oauth_target: Option<Option<usize>>,

    // Dry Run report
    pub dry_run_report: Option<crate::backup::DryRunReport>,
    pub is_dry_running: bool,
    /// Mensagens de progresso de uma restauração em andamento (ver `restore::RestoreDone`).
    pub restore_log_tx: tokio::sync::mpsc::UnboundedSender<String>,
    pub restore_log_rx: tokio::sync::mpsc::UnboundedReceiver<String>,
    pub restore_done_rx: std::sync::mpsc::Receiver<restore::RestoreDone>,
    pub restore_done_tx: std::sync::mpsc::Sender<restore::RestoreDone>,

    pub dry_run_rx: std::sync::mpsc::Receiver<Result<crate::backup::DryRunReport, String>>,
    pub dry_run_tx: std::sync::mpsc::Sender<Result<crate::backup::DryRunReport, String>>,
    pub error_count: i64,
    // Total real de execuções (COUNT no banco) — diferente de db_logs.len(), que é
    // limitado às últimas 100 linhas carregadas para exibição na tela de Logs.
    pub total_log_count: i64,

    // Cursor position for text input fields
    pub cursor_pos: usize,

    // "Iniciar com o Windows": estado cacheado (evita spawnar schtasks.exe a cada frame)
    // e canal para aplicar o toggle em background, sem travar a TUI.
    pub startup_enabled_cache: bool,
    pub is_toggling_startup: bool,
    pub startup_rx: std::sync::mpsc::Receiver<Result<bool, String>>,
    pub startup_tx: std::sync::mpsc::Sender<Result<bool, String>>,

    // Desbloqueio de segredos (criptografia em repouso) e fluxo de definir/trocar a
    // senha de recuperação — ver src/secrets/mod.rs.
    pub unlock_secrets: UnlockSecretsState,
    pub set_passphrase: SetPassphraseState,
}

impl App {
    pub fn new(config: AppConfig) -> App {
        let (storage_tx, storage_rx) = std::sync::mpsc::channel();
        let (verify_tx, verify_rx) = std::sync::mpsc::channel();
        let (restore_log_tx, restore_log_rx) = tokio::sync::mpsc::unbounded_channel();
        let (restore_done_tx, restore_done_rx) = std::sync::mpsc::channel();
        let (dry_run_tx, dry_run_rx) = std::sync::mpsc::channel();
        let (startup_tx, startup_rx) = std::sync::mpsc::channel();
        let mut table_state = TableState::default();
        let selected_jobs = vec![false; config.jobs.len()];
        if !config.jobs.is_empty() {
            table_state.select(Some(0));
        }

        let current_version = env!("CARGO_PKG_VERSION").to_string();
        let mut show_warning = config.global_settings.last_seen_version != current_version;
        if crate::system::marcador_primeira_execucao().exists() {
            show_warning = true;
        }
        let initial_screen = if config.secrets_needs_unlock {
            // Tem prioridade sobre a tela de "primeira execução": sem os segredos
            // destravados, nem faz sentido mostrar o resto ainda.
            Screen::UnlockSecrets
        } else if show_warning {
            Screen::Warning
        } else {
            Screen::Dashboard
        };

        App {
            should_quit: false,
            logs: Vec::new(),
            config,
            table_state,
            screen: initial_screen,
            search_query: String::new(),
            searching: false,
            
            db_logs: crate::database::get_logs(100).unwrap_or_default(),
            db_logs_state: TableState::default(),
            log_search_query: String::new(),
            log_searching: false,

            selected_jobs,
            settings: SettingsState::default(),
            job: JobFormState::default(),
            total_storage_bytes: 0,
            job_status_cache: std::collections::HashMap::new(),
            restore: RestoreState::default(),

            browser: BrowserState::default(),
            
            profile_table_state: TableState::default(),
            profile_field: 0,
            profile_input: String::new(),
            profile_editing: false,
            profile_form: CloudProfileFormData::default(),
            
            storage_history: Vec::new(),

            show_help: false,
            toast: None,
            failure: None,
            redesenhar_tudo: false,
            verify_report: None,
            update: None,
            update_seen: false,
            exit_command: None,
            is_verifying: false,
            storage_rx,
            storage_tx,
            storage_calculating: false,
            verify_rx,
            verify_tx,
            oauth_rx: None,
            oauth_target: None,
            dry_run_report: None,
            is_dry_running: false,
            dry_run_rx,
            restore_log_tx,
            restore_log_rx,
            restore_done_rx,
            restore_done_tx,
            dry_run_tx,
            error_count: crate::database::get_total_error_count().unwrap_or(0),
            total_log_count: crate::database::get_total_log_count().unwrap_or(0),
            cursor_pos: 0,

            startup_enabled_cache: crate::system::is_startup_enabled(),
            is_toggling_startup: false,
            startup_rx,
            startup_tx,

            unlock_secrets: UnlockSecretsState::default(),
            set_passphrase: SetPassphraseState::default(),
        }
    }

    pub fn show_toast(&mut self, message: &str) {
        self.toast = Some((message.to_string(), std::time::Instant::now()));
    }

    /// Whether the config was written. If not, shows why and goes back to what is on disk, so
    /// the screen does not show a change that was lost.
    pub fn saved(&mut self, result: Result<(), Box<dyn std::error::Error>>) -> bool {
        let Err(e) = result else { return true };
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        self.show_toast(&format!("{} {}", locale.msg_not_saved, e));
        if let Ok(config) = crate::models::AppConfig::load() {
            self.config = config;
            self.sync_selected_jobs();
        }
        false
    }

    /// Trocar a senha não regrava os backups existentes: eles continuam precisando da
    /// antiga. Fica 10 s na tela e também nos logs, porque perder a senha antiga é perder
    /// esses backups.
    pub fn avisar_troca_de_senha(&mut self, antiga: &str, nova: &str) {
        if antiga.is_empty() || antiga == nova {
            return;
        }
        let msg = crate::i18n::get_locale(&self.config.global_settings.language).msg_key_changed;
        self.logs.push(msg.to_string());
        self.toast = Some((msg.to_string(), std::time::Instant::now() + std::time::Duration::from_secs(7)));
    }

    /// Mesma decisão usada em `new()` para a tela inicial (Warning de primeira execução
    /// ou Dashboard) — reaproveitada depois que o popup de desbloqueio de segredos fecha,
    /// já que ele tem prioridade sobre ela na inicialização.
    pub fn post_unlock_screen(&self) -> Screen {
        let current_version = env!("CARGO_PKG_VERSION").to_string();
        let mut show_warning = self.config.global_settings.last_seen_version != current_version;
        if crate::system::marcador_primeira_execucao().exists() {
            show_warning = true;
        }
        if show_warning { Screen::Warning } else { Screen::Dashboard }
    }

    /// Reconsulta o status de execução de todos os jobs (conexão TCP síncrona por job
    /// contra o daemon). Chamado periodicamente pelo loop principal, não a cada frame.
    pub fn refresh_job_statuses(&mut self) {
        let port = self.config.global_settings.ipc_port;
        for job in &self.config.jobs {
            match crate::models::JobStatus::read(&job.job_id, port) {
                Some(status) => {
                    self.job_status_cache.insert(job.job_id.clone(), status);
                }
                None => {
                    self.job_status_cache.remove(&job.job_id);
                }
            }
        }
    }

    /// Reconsulta o estado real de "Iniciar com o Windows" (spawna schtasks.exe).
    /// Chamar apenas em transições de tela (ex: ao entrar em Settings), nunca a
    /// cada frame de renderização.
    pub fn refresh_startup_cache(&mut self) {
        self.startup_enabled_cache = crate::system::is_startup_enabled();
    }

    /// Dispara a troca de "Iniciar com o Windows" em background (schtasks/powershell
    /// podem levar centenas de ms) e reporta o resultado via toast quando terminar.
    pub fn toggle_startup_enabled(&mut self) {
        if self.is_toggling_startup {
            return;
        }
        self.is_toggling_startup = true;
        let target = !self.startup_enabled_cache;
        let tx = self.startup_tx.clone();
        std::thread::spawn(move || {
            let result = crate::system::set_startup_enabled(target)
                .map(|_| crate::system::is_startup_enabled())
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        if self.search_query.is_empty() {
            (0..self.config.jobs.len()).collect()
        } else {
            let q = self.search_query.to_lowercase();
            self.config.jobs.iter().enumerate()
                .filter(|(_, job)| {
                    job.name.to_lowercase().contains(&q) ||
                    job.source_path.to_lowercase().contains(&q)
                })
                .map(|(i, _)| i)
                .collect()
        }
    }

    pub fn sync_selected_jobs(&mut self) {
        self.selected_jobs.resize(self.config.jobs.len(), false);
    }

    pub fn toggle_selection(&mut self) {
        if let Some(table_idx) = self.table_state.selected() {
            let indices = self.filtered_indices();
            if let Some(&real_idx) = indices.get(table_idx) {
                if real_idx < self.selected_jobs.len() {
                    self.selected_jobs[real_idx] = !self.selected_jobs[real_idx];
                }
            }
        }
    }

    /// The marked jobs that the search shows. A hidden one must never be acted on.
    pub fn marked_jobs(&self) -> Vec<usize> {
        let mut visible = self.filtered_indices();
        visible.retain(|&i| self.selected_jobs.get(i).copied().unwrap_or(false));
        visible
    }

    /// What a key acts on: the marked jobs or, with none, the one under the cursor.
    pub fn target_jobs(&self) -> Vec<usize> {
        let marked = self.marked_jobs();
        if !marked.is_empty() {
            return marked;
        }
        let focused = self.table_state.selected().and_then(|i| self.filtered_indices().get(i).copied());
        focused.into_iter().collect()
    }

    /// Marks every job that the search shows, or unmarks them if all are marked.
    pub fn toggle_all(&mut self) {
        let visible = self.filtered_indices();
        let mark = self.marked_jobs().len() < visible.len();
        for i in visible {
            if let Some(marked) = self.selected_jobs.get_mut(i) {
                *marked = mark;
            }
        }
    }

    pub fn next(&mut self) {
        let filtered_len = self.filtered_indices().len();
        if filtered_len == 0 { return; }
        let i = match self.table_state.selected() {
            Some(i) => {
                if i >= filtered_len.saturating_sub(1) {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
    }

    pub fn previous(&mut self) {
        let filtered_len = self.filtered_indices().len();
        if filtered_len == 0 { return; }
        let i = match self.table_state.selected() {
            Some(i) => {
                if i == 0 {
                    filtered_len.saturating_sub(1)
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
    }

    pub fn get_filtered_logs(&self) -> Vec<crate::database::LogEntry> {
        let q = self.log_search_query.to_lowercase();
        
        let mut date_start: Option<String> = None;
        let mut date_end: Option<String> = None;
        let mut text_query = String::new();

        for part in q.split_whitespace() {
            if part.contains("..") {
                let mut split = part.splitn(2, "..");
                let s = split.next().unwrap_or("");
                let e = split.next().unwrap_or("");
                if !s.is_empty() { date_start = Some(s.to_string()); }
                if !e.is_empty() { date_end = Some(e.to_string()); }
            } else {
                if !text_query.is_empty() { text_query.push(' '); }
                text_query.push_str(part);
            }
        }

        let matching_job_ids: Vec<String> = if !text_query.is_empty() {
            self.config.jobs.iter()
                .filter(|j| j.name.to_lowercase().contains(&text_query))
                .map(|j| j.job_id.clone())
                .collect()
        } else {
            Vec::new()
        };

        let mut logs = crate::database::search_logs(
            100,
            &text_query,
            date_start.as_deref(),
            date_end.as_deref(),
            &matching_job_ids
        ).unwrap_or_default();

        let tz = &self.config.global_settings.timezone;
        for log in &mut logs {
            log.execution_time = crate::system::format_utc_to_tz(&log.execution_time, tz);
        }
        
        logs
    }

    pub fn reload_logs(&mut self) {
        self.db_logs = self.get_filtered_logs();
        self.error_count = crate::database::get_total_error_count().unwrap_or(0);
        self.total_log_count = crate::database::get_total_log_count().unwrap_or(0);
        
        if let Some(selected) = self.db_logs_state.selected() {
            if selected >= self.db_logs.len() {
                self.db_logs_state.select(if self.db_logs.is_empty() { None } else { Some(self.db_logs.len().saturating_sub(1)) });
            }
        }
    }

    pub fn format_storage(bytes: u64) -> String {
        crate::backup::utils::format_size(bytes)
    }
}
