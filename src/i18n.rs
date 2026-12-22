use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[derive(Default)]
pub enum Language {
    #[default]
    PtBr,
    En,
}

impl Language {
    pub fn display_name(&self) -> &'static str {
        match self {
            Language::PtBr => "Português (BR)",
            Language::En => "English",
        }
    }

    pub fn toggle(&self) -> Language {
        match self {
            Language::PtBr => Language::En,
            Language::En => Language::PtBr,
        }
    }
}


// Sem `allow(dead_code)`: era ele que escondia 26 campos que nenhuma tela usava mais
// (entre eles um bloco `cloud_*` inteiro, substituído por `cloud_profiles_*` com os
// mesmos textos). Agora o compilador avisa assim que um texto deixa de ser usado.
pub struct Locale {
    // Dashboard
    pub title: &'static str,
    pub shortcuts_title: &'static str,

    // Table headers
    pub col_name: &'static str,
    pub col_source: &'static str,
    pub col_destination: &'static str,
    pub col_mode: &'static str,
    pub col_format: &'static str,
    pub col_retention: &'static str,
    pub col_interval: &'static str,
    pub col_status: &'static str,

    // Status values
    pub status_active: &'static str,
    pub status_paused: &'static str,
    pub status_healthy: &'static str,
    pub status_corrupt: &'static str,

    // Categories
    pub cat_general: &'static str,
    pub cat_strategy: &'static str,
    pub cat_schedule_retention: &'static str,
    pub cat_security_cloud: &'static str,
    pub cat_notifications: &'static str,
    pub cat_verify: &'static str,

    // Footer shortcuts
    pub shortcut_quit: &'static str,
    pub shortcut_nav: &'static str,
    pub shortcut_sel: &'static str,
    pub shortcut_sel_all: &'static str,
    pub shortcut_play_pause: &'static str,
    pub shortcut_run: &'static str,
    pub shortcut_delete: &'static str,
    pub shortcut_add: &'static str,
    pub shortcut_edit: &'static str,
    pub shortcut_destination: &'static str,
    pub shortcut_source: &'static str,
    pub shortcut_search: &'static str,
    pub shortcut_config: &'static str,
    pub shortcut_logs: &'static str,
    pub shortcut_sel_count: &'static str,
    pub shortcut_help: &'static str,
    pub shortcut_restore: &'static str,
    pub shortcut_dry_run: &'static str,
    pub shortcut_close: &'static str,
    pub shortcut_save: &'static str,

    // Search
    pub search_label: &'static str,
    pub search_title: &'static str,

    // Logs
    pub logs_title: &'static str,
    pub logs_search: &'static str,
    pub editing: &'static str,
    pub logs_col_id: &'static str,
    pub logs_col_date: &'static str,
    pub logs_col_duration: &'static str,
    pub logs_col_size: &'static str,
    pub logs_col_error: &'static str,
    pub logs_shortcut_delete_one: &'static str,
    pub logs_shortcut_delete_all: &'static str,
    pub logs_shortcut_export: &'static str,

    // Settings
    pub settings_title: &'static str,
    pub settings_global_dest: &'static str,
    pub settings_interval: &'static str,
    pub settings_retention: &'static str,
    pub settings_delayed: &'static str,
    pub settings_startup: &'static str,
    pub settings_language: &'static str,
    pub settings_timezone: &'static str,
    pub settings_data_dir: &'static str,
    pub settings_compression: &'static str,
    pub settings_vss: &'static str,
    pub settings_low_priority: &'static str,
    pub settings_verify_integrity: &'static str,
    pub settings_encryption_key: &'static str,
    pub settings_global_cloud: &'static str,
    pub settings_cloud_folder: &'static str,
    pub settings_upload_mode: &'static str,
    pub settings_notif_provider: &'static str,
    pub settings_notif_success: &'static str,
    pub settings_notif_error: &'static str,
    pub settings_notif_webhook: &'static str,
    pub settings_notif_telegram_token: &'static str,
    pub settings_notif_telegram_chat: &'static str,
    pub settings_footer: &'static str,
    pub settings_ipc_port: &'static str,
    pub settings_max_concurrent: &'static str,
    pub settings_retention_mode: &'static str,
    pub settings_gfs_daily: &'static str,
    pub settings_gfs_weekly: &'static str,
    pub settings_gfs_monthly: &'static str,
    pub settings_debug_log: &'static str,
    pub settings_check_updates: &'static str,
    pub msg_update_available: &'static str,
    pub update_title: &'static str,
    pub update_question: &'static str,
    pub update_whats_new: &'static str,
    pub update_manual: &'static str,
    pub update_downloading: &'static str,
    pub update_launching: &'static str,
    pub update_command: &'static str,
    pub update_busy: &'static str,
    pub update_failed: &'static str,
    pub update_keys_ask: &'static str,
    pub update_keys_manual: &'static str,
    pub update_keys_cancel: &'static str,
    pub update_keys_command: &'static str,
    pub update_keys_close: &'static str,
    pub update_done: &'static str,
    pub update_install_failed: &'static str,

    // Boolean and special values
    pub yes: &'static str,
    pub no: &'static str,
    pub none: &'static str,
    pub hours: &'static str,
    pub disabled: &'static str,

    // Job Form
    pub form_new_job: &'static str,
    pub form_edit_job: &'static str,
    pub form_name: &'static str,
    pub form_source: &'static str,
    pub form_destination: &'static str,
    pub form_format: &'static str,
    pub form_retention: &'static str,
    pub form_interval: &'static str,
    pub form_send_to_cloud: &'static str,
    pub form_cloud_folder: &'static str,
    pub form_upload_mode: &'static str,
    pub form_toggle_hint: &'static str,
    pub form_footer: &'static str,

    // Confirm Delete
    pub confirm_delete_title: &'static str,
    pub confirm_delete_single: &'static str,
    pub confirm_delete_multiple_prefix: &'static str,
    pub confirm_delete_multiple_suffix: &'static str,
    pub confirm_delete_final: &'static str,
    pub confirm_yes_no: &'static str,
    pub confirm_final_yes_no: &'static str,

    // Keys
    pub key_space: &'static str,
    pub key_enter: &'static str,
    pub key_esc: &'static str,

    // Restore
    pub restore_title: &'static str,
    pub restore_snapshot: &'static str,
    pub restore_dest: &'static str,
    pub restore_password: &'static str,
    pub restore_confirm: &'static str,
    pub restore_no_snapshots: &'static str,
    pub restore_running: &'static str,
    pub restore_footer: &'static str,

    // Cloud Profiles
    pub cloud_title: &'static str,

    // Help Popup
    pub help_title: &'static str,
    pub help_nav: &'static str,
    pub help_sel: &'static str,
    pub help_actions: &'static str,
    pub help_tools: &'static str,

    // Messages / Toasts
    pub msg_save_success: &'static str,
    pub msg_update_temp: &'static str,
    pub msg_retention_zero: &'static str,
    pub msg_invalid_number: &'static str,
    pub msg_invalid_interval: &'static str,
    pub msg_not_saved: &'static str,
    pub msg_job_paused: &'static str,
    pub msg_duplicate_job_name: &'static str,
    pub msg_invalid_cron: &'static str,
    pub msg_restore_success: &'static str,
    pub msg_restore_error: &'static str,
    pub msg_verify_start: &'static str,
    pub msg_verify_dedup_only: &'static str,
    pub msg_key_changed: &'static str,
    pub msg_mode_not_encrypted: &'static str,
    pub msg_global_restored: &'static str,
    pub msg_dest_global_updated: &'static str,
    pub msg_empty: &'static str,
    pub msg_not_defined: &'static str,
    pub msg_using_global_pass: &'static str,
    pub msg_startup_enabled: &'static str,
    pub msg_startup_disabled: &'static str,
    pub msg_startup_error: &'static str,
    pub msg_switch_snapshot: &'static str,
    pub msg_restore_warn: &'static str,
    pub restore_set_notice: &'static str,
    pub full_copy_every: &'static str,
    pub dry_run_full_now: &'static str,
    pub dry_run_full_in: &'static str,
    pub msg_dry_run_start: &'static str,
    /// Mostrada ao pedir backup sem daemon no ar. A TUI nao executa backup: ela so marca
    /// o horario no config.json, e sem daemon a tecla nao produziria nada nem avisaria.
    pub msg_daemon_offline: &'static str,

    // Verification
    pub verify_blocks: &'static str,
    pub verify_ok: &'static str,
    pub verify_corrupt: &'static str,
    pub verify_missing: &'static str,

    // Warning popup (primeira execução / atualização de versão)
    pub warning_title: &'static str,
    pub warning_heading: &'static str,
    pub warning_body_1: &'static str,
    pub warning_body_2: &'static str,
    pub warning_footer: &'static str,

    // Dry Run popup
    pub dry_run_title_prefix: &'static str,
    pub dry_run_heading: &'static str,
    pub dry_run_new_files: &'static str,
    pub dry_run_modified_files: &'static str,
    pub dry_run_deleted_files: &'static str,
    pub dry_run_files_unit: &'static str,
    pub dry_run_total_to_copy: &'static str,
    pub dry_run_estimated_time: &'static str,
    pub dry_run_seconds_unit: &'static str,
    pub dry_run_footer: &'static str,

    // Cloud
    pub msg_cloud_connecting: &'static str,
    pub msg_cloud_uploading_zip: &'static str,
    pub msg_cloud_uploading: &'static str,
    pub msg_cloud_upload_progress: &'static str,
    pub msg_cloud_upload_success: &'static str,
    pub msg_cloud_sftp_init: &'static str,

    // Cloud Profiles screen
    pub cloud_profiles_title: &'static str,
    pub cloud_profiles_col_name: &'static str,
    pub cloud_profiles_col_provider: &'static str,
    pub cloud_profiles_col_host_bucket: &'static str,
    pub cloud_profiles_shortcut_back: &'static str,
    pub cloud_profiles_shortcut_add: &'static str,
    pub cloud_profiles_shortcut_edit: &'static str,
    pub cloud_profiles_shortcut_delete: &'static str,
    pub cloud_profile_form_title_edit: &'static str,
    pub cloud_profile_form_title_new: &'static str,
    pub cloud_profile_form_footer_default: &'static str,
    pub cloud_profile_form_footer_gdrive: &'static str,
    pub cloud_profile_field_bucket: &'static str,
    pub cloud_profile_field_region: &'static str,
    pub cloud_profile_field_endpoint: &'static str,
    pub cloud_profile_field_host: &'static str,
    pub cloud_profile_field_port: &'static str,
    pub cloud_profile_field_client_id: &'static str,
    pub cloud_profile_field_access_key: &'static str,
    pub cloud_profile_field_client_secret: &'static str,
    pub cloud_profile_field_secret_key: &'static str,
    pub cloud_profile_field_refresh_token: &'static str,
    pub cloud_profile_empty_value: &'static str,
    pub cloud_profile_toast_missing_gdrive_creds: &'static str,
    pub cloud_profile_toast_awaiting_oauth: &'static str,
    pub cloud_profile_confirm_delete_msg: &'static str,
    pub cloud_profile_confirm_delete_in_use: &'static str,
    pub cloud_profile_toast_deleted: &'static str,

    // Criptografia em repouso (secrets)
    pub settings_recovery_passphrase: &'static str,
    pub settings_recovery_passphrase_set: &'static str,
    pub settings_recovery_passphrase_unset: &'static str,
    pub settings_recovery_passphrase_hint_set: &'static str,
    pub settings_recovery_passphrase_hint_unset: &'static str,
    pub unlock_secrets_title: &'static str,
    pub unlock_secrets_heading: &'static str,
    pub unlock_secrets_body: &'static str,
    pub unlock_secrets_footer: &'static str,
    pub set_passphrase_title: &'static str,
    pub set_passphrase_heading_step1: &'static str,
    pub set_passphrase_heading_step2: &'static str,
    pub set_passphrase_body: &'static str,
    pub set_passphrase_footer: &'static str,
    pub confirm_remove_recovery_passphrase_msg: &'static str,

    // TUI: textos antes fixos nas telas
    pub col_history: &'static str,
    pub footer_jobs: &'static str,
    pub footer_runs: &'static str,
    pub msg_error: &'static str,
    pub form_compression: &'static str,
    pub form_exclude_rules: &'static str,
    pub form_use_vss: &'static str,
    pub form_schedule_mode: &'static str,
    pub form_cron_expression: &'static str,
    pub form_encryption_key: &'static str,
    pub form_enable_notifications: &'static str,
    pub form_gfs_daily: &'static str,
    pub form_gfs_weekly: &'static str,
    pub form_gfs_monthly: &'static str,
    pub msg_logs_exported: &'static str,
    pub msg_dialog_open: &'static str,
    pub msg_logs_export_error: &'static str,
    pub verify_status: &'static str,
    pub verify_time: &'static str,
    pub msg_secrets_unlocked: &'static str,
    pub msg_secrets_wrong_password: &'static str,
    pub msg_passphrase_empty: &'static str,
    pub msg_passphrase_mismatch: &'static str,
    pub msg_passphrase_set: &'static str,
    pub msg_passphrase_save_failed: &'static str,
    pub msg_passphrase_removed: &'static str,
    pub msg_passphrase_remove_failed: &'static str,
    pub msg_key_derive_error: &'static str,
    pub restore_granular_hint: &'static str,
    pub browser_title: &'static str,
    pub browser_folder: &'static str,
    pub browser_col_name: &'static str,
    pub browser_col_size: &'static str,
    pub browser_selected: &'static str,
    pub browser_items: &'static str,
    pub browser_no_selection: &'static str,
    pub browser_done: &'static str,
    pub browser_bytes_from: &'static str,
    pub browser_footer: &'static str,
    pub settings_profile_prefix: &'static str,
}

pub const PT_BR: Locale = Locale {
    // Dashboard
    title: " Bahckup Manager TUI ",
    shortcuts_title: " Atalhos ",

    // Table headers
    col_name: "Nome",
    col_source: "Origem",
    col_destination: "Destino",
    col_mode: "Modo",
    col_format: "Formato",
    col_retention: "Retenção",
    col_interval: "Intervalo",
    col_status: "Status",

    // Status values
    status_active: "● Ativo",
    status_paused: "○ Pausado",
    status_healthy: "ÍNTEGRO (OK)",
    status_corrupt: "PROBLEMAS ENCONTRADOS (!)",

    // Categories
    cat_general: "Geral",
    cat_strategy: "Estratégia & Formato",
    cat_schedule_retention: "Agendamento & Retenção",
    cat_security_cloud: "Segurança & Nuvem",
    cat_notifications: "Notificações",
    cat_verify: "Verificação",

    // Footer shortcuts
    shortcut_quit: "Sair",
    shortcut_nav: "Nav",
    shortcut_sel: "Sel",
    shortcut_sel_all: "Sel Todos",
    shortcut_play_pause: "Iniciar/Pausar",
    shortcut_run: "Executar",
    shortcut_delete: "Apagar",
    shortcut_add: "Novo",
    shortcut_edit: "Editar",
    shortcut_destination: "Destino",
    shortcut_source: "Origem",
    shortcut_search: "Busca",
    shortcut_config: "Configurações Globais",
    shortcut_logs: "Logs",
    shortcut_sel_count: "Sel",
    shortcut_help: "Ajuda",
    shortcut_restore: "Restaurar",
    shortcut_dry_run: "Simular",
    shortcut_close: "Fechar",
    shortcut_save: "Salvar",

    // Search
    search_label: "Pesquisar",
    search_title: " Busca (ESC limpar) ",

    // Logs
    logs_title: " Logs - ESC para voltar ",
    logs_search: "Pesquisa",
    editing: "Editando",
    logs_col_id: "ID",
    logs_col_date: "Data",
    logs_col_duration: "Duração",
    logs_col_size: "Tamanho",
    logs_col_error: "Erro",
    logs_shortcut_delete_one: "Excluir",
    logs_shortcut_delete_all: "Limpar Todos",
    logs_shortcut_export: "Exportar (CSV/JSON)",

    // Settings
    settings_title: " Configurações Globais - ESC para voltar ",
    settings_global_dest: "Destino Global",
    settings_interval: "Intervalo (ex: 10s, 30m, 2h)",
    settings_retention: "Limite de Retenção",
    settings_delayed: "Backups Atrasados",
    settings_startup: "Iniciar com o sistema",
    settings_language: "Idioma",
    settings_timezone: "Fuso Horário TZ",
    settings_data_dir: "Pasta de Dados",
    settings_compression: "Compactação Global (Zstd)",
    settings_vss: "Usar VSS Global",
    settings_low_priority: "Backup em prioridade baixa (não atrapalha jogos)",
    settings_verify_integrity: "Verificação de Integridade (horas)",
    settings_encryption_key: "Chave de Criptografia (só Deduplicado)",
    settings_global_cloud: "Perfil de Nuvem Global",
    settings_cloud_folder: "Subpasta (Pasta dentro do Destino/Bucket)",
    settings_upload_mode: "Modo de Envio",
    settings_notif_provider: "Provedor de Notificações",
    settings_notif_success: "Notificar em Sucesso",
    settings_notif_error: "Notificar em Erro",
    settings_notif_webhook: "Webhook URL",
    settings_notif_telegram_token: "Telegram Bot Token",
    settings_notif_telegram_chat: "Telegram Chat ID",
    settings_footer: "  ↑↓ Navegar  │  Enter editar/alternar  │  Ctrl+O procurar pasta  │  ESC voltar",
    settings_ipc_port: "Porta IPC (Status/TCP)",
    settings_max_concurrent: "Backups Simultâneos (Máx)",
    settings_retention_mode: "Modo de Retenção",
    settings_gfs_daily: "GFS: Dias",
    settings_gfs_weekly: "GFS: Semanas",
    settings_gfs_monthly: "GFS: Meses",
    settings_debug_log: "Log de Debug (Arquivo)",
    settings_check_updates: "Avisar de Versão Nova",
    msg_update_available: " Versão {} disponível: [U] Atualizar ",
    update_title: " Atualização ",
    update_question: "Versão {new} disponível (você tem a {current}). Atualizar agora?",
    update_whats_new: "Novidades:",
    update_manual: "Esta cópia não foi instalada por um pacote. Baixe a versão nova em:",
    update_downloading: "Baixando e conferindo...",
    update_launching: "O Windows vai pedir autorização de administrador. Depois o programa fecha e o instalador abre.",
    update_command: "Pacote baixado e conferido. O programa fecha e instala com o comando abaixo; o sudo pode pedir sua senha.",
    update_busy: "Há um backup ou uma restauração em andamento. Espere terminar e tente de novo.",
    update_failed: "Não foi possível atualizar:",
    update_keys_ask: "[Enter] Atualizar   [V] Ver novidades   [Esc] Agora não",
    update_keys_manual: "[Enter] Abrir a página   [Esc] Agora não",
    update_keys_cancel: "[Esc] Cancelar",
    update_keys_command: "[Enter] Instalar   [Esc] Agora não",
    update_keys_close: "[Enter] Fechar",
    update_done: "Atualizado. Abra o bahman de novo para usar a versão nova.",
    update_install_failed: "A instalação não terminou. Para tentar de novo, rode:",

    // Boolean and special values
    yes: "Sim",
    no: "Não",
    none: "Nenhum",
    hours: "horas",
    disabled: "Desativado",

    // Job Form
    form_new_job: "Nova Tarefa",
    form_edit_job: "Editar Tarefa",
    form_name: "Nome",
    form_source: "Origem",
    form_destination: "Destino",
    form_format: "Formato",
    form_retention: "Retenção",
    form_interval: "Intervalo (ex: 10s, 30m, 2h)",
    form_send_to_cloud: "Enviar para Nuvem",
    form_cloud_folder: "Subpasta (vazio = raiz)",
    form_upload_mode: "Modo de Envio",
    form_toggle_hint: "ou ESPAÇO para alternar",
    form_footer: "  ↑↓ Navegar  │  Enter editar/alternar  │  Ctrl+O procurar pasta  │  Ctrl+S Salvar  │  ESC Cancelar",

    // Confirm Delete
    confirm_delete_title: " Confirmar Exclusão ",
    confirm_delete_single: "Tem certeza que deseja deletar este Job?",
    confirm_delete_multiple_prefix: "Tem certeza que deseja deletar ",
    confirm_delete_multiple_suffix: " Jobs selecionados?",
    confirm_delete_final: "VOCÊ TEM CERTEZA ABSOLUTA?\nEsta ação não pode ser desfeita!",
    confirm_yes_no: "\n\n(Y/Enter) Confirmar   (N/Esc) Cancelar",
    confirm_final_yes_no: "\n\n(Y/Enter) Sim, deletar   (N/Esc) Cancelar",

    // Keys
    key_space: "ESPAÇO",
    key_enter: "ENTER",
    key_esc: "ESC",

    // Restore
    restore_title: " Restaurar Backup ",
    restore_snapshot: "Ponto de Restauração",
    restore_dest: "Pasta de Destino",
    restore_password: "Senha de Criptografia",
    restore_confirm: ">>> CONFIRMAR RESTAURAÇÃO <<<",
    restore_no_snapshots: "Nenhum backup encontrado para este Job.",
    restore_running: "Restaurando... aguarde.",
    restore_footer: "  ↑↓ Navegar  │  ←→ Trocar snapshot  │  Enter editar/confirmar  │  ESC voltar",


    // Cloud Profiles
    cloud_title: " Perfis de Nuvem ",

    // Help Popup
    help_title: "Atalhos",
    help_nav: "Navegação",
    help_sel: "Seleção",
    help_actions: "Ações do Job",
    help_tools: "Ferramentas",

    // Messages / Toasts
    msg_save_success: "Salvo com sucesso!",
    msg_update_temp: "Atualizado temporariamente.",
    msg_retention_zero: "Não salvo: a retenção precisa ser 1 ou mais (0 apagaria todos os backups).",
    msg_invalid_number: "Não salvo: número inválido ({}).",
    msg_invalid_interval: "Não salvo: use de 10s a 3650d, como 30m, 5h ou 1d.",
    msg_not_saved: "Não foi possível salvar:",
    msg_job_paused: "Tarefa pausada não roda. Retome com Enter e tente de novo.",
    msg_duplicate_job_name: "Não salvo: já existe uma tarefa com esse nome.",
    msg_invalid_cron: "Não salvo: expressão cron inválida. Exemplo: 0 3 * * * (todo dia às 03:00).",
    msg_restore_success: "✓ Restauração finalizada:",
    msg_restore_error: "✗ Erro na restauração:",
    msg_verify_start: "Iniciando verificação de integridade...",
    msg_verify_dedup_only: "Verificação só funciona com o modo Deduplicado (Blocos).",
    msg_key_changed: "Senha trocada. Guarde a antiga: os backups anteriores só abrem com ela.",
    msg_mode_not_encrypted: "(NÃO cifrado: a senha só vale no Deduplicado)",
    msg_global_restored: "Restaurado para o valor Global.",
    msg_dest_global_updated: "Destino global atualizado!",
    msg_empty: "(vazio)",
    msg_not_defined: "(não definido)",
    msg_using_global_pass: "(usando senha global)",
    msg_startup_enabled: "Início automático ativado.",
    msg_startup_disabled: "Início automático desativado.",
    msg_startup_error: "Erro ao configurar o início automático:",
    msg_switch_snapshot: "←→ para trocar snapshot",
    msg_restore_warn: "⚠ AVISO: Os arquivos neste caminho serão SUBSTITUÍDOS.",
    restore_set_notice: "Usa {} backups. Arquivos já apagados da origem podem voltar.",
    full_copy_every: "cópia completa a cada {} backups",
    dry_run_full_now: "↻ Este backup será uma cópia completa.",
    dry_run_full_in: "↻ Backups até a próxima cópia completa:",
    msg_dry_run_start: "Iniciando simulação de backup...",
    msg_daemon_offline: "O serviço de backup não está em execução - o backup não foi iniciado. Ligue \"Iniciar com o Windows\" nas Configurações ou reabra o programa.",

    // Warning popup
    warning_title: " (!) ATENÇÃO: DADOS DO PROGRAMA ",
    warning_heading: "IMPORTANTE!",
    warning_body_1: "Mantenha sempre um backup dos dados\ndeste programa ou altere a pasta de dados\nem: Configurações -> Pasta de Dados\npara outro disco ou pasta sincronizada\n(ex: OneDrive, Dropbox, Google Drive).",
    warning_body_2: "Em caso de formatação ou problemas,\nvocê pode perder configurações e histórico.",
    warning_footer: "[ENTER] Fechar  [N] Não exibir nesta versão",

    // Dry Run popup
    dry_run_title_prefix: "Simulação de Backup",
    dry_run_heading: "📊 Resultado do Dry Run",
    dry_run_new_files: "✦ Arquivos novos:",
    dry_run_modified_files: "✦ Arquivos modificados:",
    dry_run_deleted_files: "✦ Arquivos excluídos:",
    dry_run_files_unit: "arquivos",
    dry_run_total_to_copy: "📦 Total a copiar:",
    dry_run_estimated_time: "⏱ Tempo estimado de cópia:",
    dry_run_seconds_unit: "segundos",
    dry_run_footer: "[ENTER/ESC Fechar]  [R Executar Agora]",

    // Verification
    verify_blocks: "Blocos verificados",
    verify_ok: "Blocos OK",
    verify_corrupt: "Blocos corrompidos",
    verify_missing: "Blocos ausentes",

    // Cloud
    msg_cloud_connecting: "Conectando via {}...",
    msg_cloud_uploading_zip: "Fazendo upload do ZIP: {}.zip",
    msg_cloud_uploading: "Fazendo upload: {}",
    msg_cloud_upload_progress: "Upload em progresso: {}/{} arquivos",
    msg_cloud_upload_success: "Upload concluído com sucesso!",
    msg_cloud_sftp_init: "Inicializando cliente SFTP...",

    cloud_profiles_title: " Perfis de Nuvem ",
    cloud_profiles_col_name: "Nome do Perfil",
    cloud_profiles_col_provider: "Provedor",
    cloud_profiles_col_host_bucket: "Host / Bucket",
    cloud_profiles_shortcut_back: "Voltar",
    cloud_profiles_shortcut_add: "Adicionar",
    cloud_profiles_shortcut_edit: "Editar",
    cloud_profiles_shortcut_delete: "Excluir",
    cloud_profile_form_title_edit: " Editar Perfil ",
    cloud_profile_form_title_new: " Novo Perfil ",
    cloud_profile_form_footer_default: " ESC | F2 para Salvar ",
    cloud_profile_form_footer_gdrive: " ESC | F2 Salvar | Ctrl+G Gerar Token ",
    cloud_profile_field_bucket: "S3 Bucket",
    cloud_profile_field_region: "S3 Region",
    cloud_profile_field_endpoint: "S3 Endpoint",
    cloud_profile_field_host: "Host",
    cloud_profile_field_port: "Porta",
    cloud_profile_field_client_id: "Client ID",
    cloud_profile_field_access_key: "Access Key / Usuário",
    cloud_profile_field_client_secret: "Client Secret",
    cloud_profile_field_secret_key: "Secret Key / Senha",
    cloud_profile_field_refresh_token: "Refresh Token",
    cloud_profile_empty_value: "(vazio)",
    cloud_profile_toast_missing_gdrive_creds: "Erro: Preencha o Client ID e Client Secret primeiro!",
    cloud_profile_toast_awaiting_oauth: "Aguardando login no navegador...",
    cloud_profile_confirm_delete_msg: "Excluir o perfil \"{}\"?",
    cloud_profile_confirm_delete_in_use: "\n⚠ Este perfil está em uso por pelo menos um job — ele deixará de enviar para a nuvem.",
    cloud_profile_toast_deleted: "Perfil excluído.",

    settings_recovery_passphrase: "Senha de Recuperação de Segredos",
    settings_recovery_passphrase_set: "Configurada ✓",
    settings_recovery_passphrase_unset: "Não configurada",
    settings_recovery_passphrase_hint_set: "Enter para trocar, DEL para remover",
    settings_recovery_passphrase_hint_unset: "Enter para configurar",
    unlock_secrets_title: " Desbloquear Segredos ",
    unlock_secrets_heading: "Este computador não reconhece as credenciais salvas (chaves de criptografia, credenciais de nuvem).",
    unlock_secrets_body: "Se você configurou uma senha de recuperação antes, digite-a abaixo para recuperá-las. Caso contrário, pressione ESC para continuar com os campos em branco (você pode reconfigurá-los depois).",
    unlock_secrets_footer: "Enter: Desbloquear │ ESC: Pular",
    set_passphrase_title: " Senha de Recuperação ",
    set_passphrase_heading_step1: "Digite a nova senha de recuperação:",
    set_passphrase_heading_step2: "Confirme a nova senha de recuperação:",
    set_passphrase_body: "Guarde essa senha em um lugar seguro. Ela é a única forma de recuperar suas credenciais numa instalação nova ou outra máquina — sem ela, elas ficam presas a este computador. IMPORTANTE: precisa ser configurada ANTES de reinstalar/trocar de máquina.",
    set_passphrase_footer: "Enter: Confirmar │ ESC: Cancelar",
    confirm_remove_recovery_passphrase_msg: "Remover a senha de recuperação? Suas credenciais continuarão protegidas neste computador, mas você perde a opção de recuperá-las numa instalação nova.",

    // TUI: textos antes fixos nas telas
    col_history: "Histórico",
    footer_jobs: "Jobs",
    footer_runs: "Execuções",
    msg_error: "Erro",
    form_compression: "Compactação (ZSTD)",
    form_exclude_rules: "Ignorar Padrões (separados por vírgula)",
    form_use_vss: "Usar VSS (Volume Shadow Copy)",
    form_schedule_mode: "Tipo de Agendamento",
    form_cron_expression: "Expressão Cron",
    form_encryption_key: "Chave de Criptografia",
    form_enable_notifications: "Ativar Notificações",
    form_gfs_daily: "GFS: Dias a manter",
    form_gfs_weekly: "GFS: Semanas a manter",
    form_gfs_monthly: "GFS: Meses a manter",
    msg_logs_exported: "Logs exportados com sucesso!",
    msg_dialog_open: " Seletor aberto em outra janela. Esc desiste. ",
    msg_logs_export_error: "Erro ao exportar:",
    verify_status: "Status",
    verify_time: "Tempo",
    msg_secrets_unlocked: "Segredos desbloqueados com sucesso.",
    msg_secrets_wrong_password: "Senha incorreta ou dados corrompidos.",
    msg_passphrase_empty: "A senha não pode ficar vazia.",
    msg_passphrase_mismatch: "As senhas digitadas não coincidem — tente de novo.",
    msg_passphrase_set: "Senha de recuperação definida.",
    msg_passphrase_save_failed: "Falha ao salvar:",
    msg_passphrase_removed: "Senha de recuperação removida.",
    msg_passphrase_remove_failed: "Falha ao remover:",
    msg_key_derive_error: "Erro ao derivar chave:",
    restore_granular_hint: "  F5 Restauração Granular (Navegador de Arquivos)",
    browser_title: "Restauração Granular",
    browser_folder: "Pasta",
    browser_col_name: "Nome",
    browser_col_size: "Tamanho",
    browser_selected: "Selecionados",
    browser_items: "itens",
    browser_no_selection: "Nenhum arquivo selecionado",
    browser_done: "✓ Restauração granular concluída",
    browser_bytes_from: "bytes restaurados de",
    browser_footer: "↑↓ Navegar │ ESPAÇO Marcar │ ENTER Abrir │ BACKSPACE Voltar │ r Restaurar │ x Tudo │ ESC Sair",
    settings_profile_prefix: "Perfil",
};

pub const EN: Locale = Locale {
    // Dashboard
    title: " Bahckup Manager TUI ",
    shortcuts_title: " Shortcuts ",

    // Table headers
    col_name: "Name",
    col_source: "Source",
    col_destination: "Destination",
    col_mode: "Mode",
    col_format: "Format",
    col_retention: "Retention",
    col_interval: "Interval",
    col_status: "Status",

    // Status values
    status_active: "● Active",
    status_paused: "○ Paused",
    status_healthy: "HEALTHY (OK)",
    status_corrupt: "ISSUES FOUND (!)",

    // Categories
    cat_general: "General",
    cat_strategy: "Strategy & Format",
    cat_schedule_retention: "Schedule & Retention",
    cat_security_cloud: "Security & Cloud",
    cat_notifications: "Notifications",
    cat_verify: "Verification",

    // Footer shortcuts
    shortcut_quit: "Quit",
    shortcut_nav: "Nav",
    shortcut_sel: "Sel",
    shortcut_sel_all: "Sel All",
    shortcut_play_pause: "Play/Pause",
    shortcut_run: "Run",
    shortcut_delete: "Delete",
    shortcut_add: "Add",
    shortcut_edit: "Edit",
    shortcut_destination: "Dest",
    shortcut_source: "Source",
    shortcut_search: "Search",
    shortcut_config: "Global Settings",
    shortcut_logs: "Logs",
    shortcut_sel_count: "Sel",
    shortcut_help: "Help",
    shortcut_restore: "Restore",
    shortcut_dry_run: "Dry Run",
    shortcut_close: "Close",
    shortcut_save: "Save",

    // Search
    search_label: "Search",
    search_title: " Search (ESC clear) ",

    // Logs
    logs_title: " Logs - ESC to go back ",
    logs_search: "Search",
    editing: "Editing",
    logs_col_id: "ID",
    logs_col_date: "Date",
    logs_col_duration: "Duration",
    logs_col_size: "Size",
    logs_col_error: "Error",
    logs_shortcut_delete_one: "Delete",
    logs_shortcut_delete_all: "Clear All",
    logs_shortcut_export: "Export (CSV/JSON)",

    // Settings
    settings_title: " Global Settings - ESC to go back ",
    settings_global_dest: "Global Destination",
    settings_interval: "Interval (e.g. 10s, 30m, 2h)",
    settings_retention: "Retention Limit",
    settings_delayed: "Delayed Backups",
    settings_startup: "Start with the system",
    settings_language: "Language",
    settings_timezone: "TZ Timezone",
    settings_data_dir: "Data Directory",
    settings_compression: "Global Compression (Zstd)",
    settings_vss: "Use Global VSS",
    settings_low_priority: "Low-priority backups (won't slow down games)",
    settings_verify_integrity: "Integrity Verification (hours)",
    settings_encryption_key: "Encryption Key (Deduplicated only)",
    settings_global_cloud: "Global Cloud Profile",
    settings_cloud_folder: "Subfolder (Folder inside Destination/Bucket)",
    settings_upload_mode: "Upload Mode",
    settings_notif_provider: "Notification Provider",
    settings_notif_success: "Notify on Success",
    settings_notif_error: "Notify on Error",
    settings_notif_webhook: "Webhook URL",
    settings_notif_telegram_token: "Telegram Bot Token",
    settings_notif_telegram_chat: "Telegram Chat ID",
    settings_footer: "  ↑↓ Navigate  │  Enter edit/toggle  │  Ctrl+O browse folder  │  ESC back",
    settings_ipc_port: "IPC Port (Status/TCP)",
    settings_max_concurrent: "Concurrent Backups (Max)",
    settings_retention_mode: "Retention Mode",
    settings_gfs_daily: "GFS: Days",
    settings_gfs_weekly: "GFS: Weeks",
    settings_gfs_monthly: "GFS: Months",
    settings_debug_log: "Debug Log (File)",
    settings_check_updates: "Notify of New Version",
    msg_update_available: " Version {} available: [U] Update ",
    update_title: " Update ",
    update_question: "Version {new} is available (you have {current}). Update now?",
    update_whats_new: "What's new:",
    update_manual: "This copy was not installed from a package. Download the new version at:",
    update_downloading: "Downloading and checking...",
    update_launching: "Windows will ask for administrator permission. Then the program closes and the installer opens.",
    update_command: "Package downloaded and checked. The program closes and installs it with the command below; sudo may ask for your password.",
    update_busy: "A backup or restore is in progress. Wait for it to finish and try again.",
    update_failed: "Could not update:",
    update_keys_ask: "[Enter] Update   [V] What's new   [Esc] Not now",
    update_keys_manual: "[Enter] Open the page   [Esc] Not now",
    update_keys_cancel: "[Esc] Cancel",
    update_keys_command: "[Enter] Install   [Esc] Not now",
    update_keys_close: "[Enter] Close",
    update_done: "Updated. Open bahman again to use the new version.",
    update_install_failed: "The installation did not finish. To try again, run:",

    // Boolean and special values
    yes: "Yes",
    no: "No",
    none: "None",
    hours: "hours",
    disabled: "Disabled",

    // Job Form
    form_new_job: "New Job",
    form_edit_job: "Edit Job",
    form_name: "Name",
    form_source: "Source",
    form_destination: "Destination",
    form_format: "Format",
    form_retention: "Retention",
    form_interval: "Interval (e.g. 10s, 30m, 2h)",
    form_send_to_cloud: "Send to Cloud",
    form_cloud_folder: "Subfolder (empty = root)",
    form_upload_mode: "Upload Mode",
    form_toggle_hint: "or SPACE to toggle",
    form_footer: "  ↑↓ Navigate  │  Enter edit/toggle  │  Ctrl+O browse folder  │  Ctrl+S Save  │  ESC Cancel",

    // Confirm Delete
    confirm_delete_title: " Confirm Deletion ",
    confirm_delete_single: "Are you sure you want to delete this Job?",
    confirm_delete_multiple_prefix: "Are you sure you want to delete ",
    confirm_delete_multiple_suffix: " selected Jobs?",
    confirm_delete_final: "ARE YOU ABSOLUTELY SURE?\nThis action cannot be undone!",
    confirm_yes_no: "\n\n(Y/Enter) Confirm   (N/Esc) Cancel",
    confirm_final_yes_no: "\n\n(Y/Enter) Yes, delete   (N/Esc) Cancel  ",

    // Keys
    key_space: "SPACE",
    key_enter: "ENTER",
    key_esc: "ESC",

    // Restore
    restore_title: " Restore Backup ",
    restore_snapshot: "Restore Point",
    restore_dest: "Destination Folder",
    restore_password: "Encryption Password",
    restore_confirm: ">>> CONFIRM RESTORE <<<",
    restore_no_snapshots: "No backups found for this Job.",
    restore_running: "Restoring... please wait.",
    restore_footer: "  ↑↓ Navigate  │  ←→ Change snapshot  │  Enter edit/confirm  │  ESC back",


    // Cloud Profiles
    cloud_title: " Cloud Profiles ",

    // Help Popup
    help_title: "Shortcuts",
    help_nav: "Navigation",
    help_sel: "Selection",
    help_actions: "Job Actions",
    help_tools: "Tools",

    // Messages / Toasts
    msg_save_success: "Saved successfully!",
    msg_update_temp: "Temporarily updated.",
    msg_retention_zero: "Not saved: retention must be 1 or more (0 would delete every backup).",
    msg_invalid_number: "Not saved: invalid number ({}).",
    msg_invalid_interval: "Not saved: use 10s to 3650d, such as 30m, 5h or 1d.",
    msg_not_saved: "Could not save:",
    msg_job_paused: "A paused job does not run. Resume it with Enter and try again.",
    msg_duplicate_job_name: "Not saved: another job already has this name.",
    msg_invalid_cron: "Not saved: invalid cron expression. Example: 0 3 * * * (every day at 03:00).",
    msg_restore_success: "✓ Restore finished:",
    msg_restore_error: "✗ Restore error:",
    msg_verify_start: "Starting integrity check...",
    msg_verify_dedup_only: "Verification only works with Deduplicated (Block) mode.",
    msg_key_changed: "Password changed. Keep the old one: earlier backups only open with it.",
    msg_mode_not_encrypted: "(NOT encrypted: the password only applies to Deduplicated)",
    msg_global_restored: "Restored to Global value.",
    msg_dest_global_updated: "Global destination updated!",
    msg_empty: "(empty)",
    msg_not_defined: "(not defined)",
    msg_using_global_pass: "(using global password)",
    msg_startup_enabled: "Automatic start enabled.",
    msg_startup_disabled: "Automatic start disabled.",
    msg_startup_error: "Error configuring automatic start:",
    msg_switch_snapshot: "←→ to switch snapshot",
    msg_restore_warn: "⚠ WARNING: Files in this path will be OVERWRITTEN.",
    restore_set_notice: "Uses {} backups. Files already deleted from the source may come back.",
    full_copy_every: "complete copy every {} backups",
    dry_run_full_now: "↻ This backup will be a complete copy.",
    dry_run_full_in: "↻ Backups until the next complete copy:",
    msg_dry_run_start: "Starting backup simulation...",
    msg_daemon_offline: "The backup service is not running - the backup was not started. Turn on \"Start with Windows\" in Settings or reopen the program.",

    // Warning popup
    warning_title: " (!) WARNING: PROGRAM DATA ",
    warning_heading: "IMPORTANT!",
    warning_body_1: "Always keep a backup of this program's\ndata, or change the data folder in:\nSettings -> Data Folder\nto another disk or a synced folder\n(e.g. OneDrive, Dropbox, Google Drive).",
    warning_body_2: "In case of a format or other problems,\nyou may lose settings and history.",
    warning_footer: "[ENTER] Close  [N] Don't show in this version",

    // Dry Run popup
    dry_run_title_prefix: "Backup Simulation",
    dry_run_heading: "📊 Dry Run Result",
    dry_run_new_files: "✦ New files:",
    dry_run_modified_files: "✦ Modified files:",
    dry_run_deleted_files: "✦ Deleted files:",
    dry_run_files_unit: "files",
    dry_run_total_to_copy: "📦 Total to copy:",
    dry_run_estimated_time: "⏱ Estimated copy time:",
    dry_run_seconds_unit: "seconds",
    dry_run_footer: "[ENTER/ESC Close]  [R Run Now]",

    // Verification
    verify_blocks: "Verified blocks",
    verify_ok: "Blocks OK",
    verify_corrupt: "Corrupted blocks",
    verify_missing: "Missing blocks",

    // Cloud
    msg_cloud_connecting: "Connecting via {}...",
    msg_cloud_uploading_zip: "Uploading ZIP: {}.zip",
    msg_cloud_uploading: "Uploading: {}",
    msg_cloud_upload_progress: "Upload in progress: {}/{} files",
    msg_cloud_upload_success: "Upload completed successfully!",
    msg_cloud_sftp_init: "Initializing SFTP client...",

    cloud_profiles_title: " Cloud Profiles ",
    cloud_profiles_col_name: "Profile Name",
    cloud_profiles_col_provider: "Provider",
    cloud_profiles_col_host_bucket: "Host / Bucket",
    cloud_profiles_shortcut_back: "Back",
    cloud_profiles_shortcut_add: "Add",
    cloud_profiles_shortcut_edit: "Edit",
    cloud_profiles_shortcut_delete: "Delete",
    cloud_profile_form_title_edit: " Edit Profile ",
    cloud_profile_form_title_new: " New Profile ",
    cloud_profile_form_footer_default: " ESC | F2 to Save ",
    cloud_profile_form_footer_gdrive: " ESC | F2 Save | Ctrl+G Generate Token ",
    cloud_profile_field_bucket: "S3 Bucket",
    cloud_profile_field_region: "S3 Region",
    cloud_profile_field_endpoint: "S3 Endpoint",
    cloud_profile_field_host: "Host",
    cloud_profile_field_port: "Port",
    cloud_profile_field_client_id: "Client ID",
    cloud_profile_field_access_key: "Access Key / User",
    cloud_profile_field_client_secret: "Client Secret",
    cloud_profile_field_secret_key: "Secret Key / Password",
    cloud_profile_field_refresh_token: "Refresh Token",
    cloud_profile_empty_value: "(empty)",
    cloud_profile_toast_missing_gdrive_creds: "Error: Fill in the Client ID and Client Secret first!",
    cloud_profile_toast_awaiting_oauth: "Waiting for browser login...",
    cloud_profile_confirm_delete_msg: "Delete profile \"{}\"?",
    cloud_profile_confirm_delete_in_use: "\n⚠ This profile is used by at least one job — it will stop uploading to the cloud.",
    cloud_profile_toast_deleted: "Profile deleted.",

    settings_recovery_passphrase: "Secrets Recovery Passphrase",
    settings_recovery_passphrase_set: "Configured ✓",
    settings_recovery_passphrase_unset: "Not configured",
    settings_recovery_passphrase_hint_set: "Enter to change, DEL to remove",
    settings_recovery_passphrase_hint_unset: "Enter to configure",
    unlock_secrets_title: " Unlock Secrets ",
    unlock_secrets_heading: "This computer doesn't recognize the saved credentials (encryption keys, cloud credentials).",
    unlock_secrets_body: "If you set up a recovery passphrase before, type it below to recover them. Otherwise, press ESC to continue with blank fields (you can reconfigure them later).",
    unlock_secrets_footer: "Enter: Unlock │ ESC: Skip",
    set_passphrase_title: " Recovery Passphrase ",
    set_passphrase_heading_step1: "Enter the new recovery passphrase:",
    set_passphrase_heading_step2: "Confirm the new recovery passphrase:",
    set_passphrase_body: "Keep this passphrase somewhere safe. It's the only way to recover your credentials on a new install or a different machine — without it, they stay locked to this computer. IMPORTANT: it must be set up BEFORE reinstalling/switching machines.",
    set_passphrase_footer: "Enter: Confirm │ ESC: Cancel",
    confirm_remove_recovery_passphrase_msg: "Remove the recovery passphrase? Your credentials stay protected on this computer, but you lose the ability to recover them on a new install.",

    // TUI: textos antes fixos nas telas
    col_history: "History",
    footer_jobs: "Jobs",
    footer_runs: "Runs",
    msg_error: "Error",
    form_compression: "Compression (ZSTD)",
    form_exclude_rules: "Exclude Patterns (comma-separated)",
    form_use_vss: "Use VSS (Volume Shadow Copy)",
    form_schedule_mode: "Schedule Type",
    form_cron_expression: "Cron Expression",
    form_encryption_key: "Encryption Key",
    form_enable_notifications: "Enable Notifications",
    form_gfs_daily: "GFS: Days to keep",
    form_gfs_weekly: "GFS: Weeks to keep",
    form_gfs_monthly: "GFS: Months to keep",
    msg_logs_exported: "Logs exported successfully!",
    msg_dialog_open: " Picker open in another window. Esc gives up. ",
    msg_logs_export_error: "Export failed:",
    verify_status: "Status",
    verify_time: "Time",
    msg_secrets_unlocked: "Secrets unlocked successfully.",
    msg_secrets_wrong_password: "Wrong password or corrupted data.",
    msg_passphrase_empty: "The passphrase cannot be empty.",
    msg_passphrase_mismatch: "The passphrases don't match — try again.",
    msg_passphrase_set: "Recovery passphrase set.",
    msg_passphrase_save_failed: "Failed to save:",
    msg_passphrase_removed: "Recovery passphrase removed.",
    msg_passphrase_remove_failed: "Failed to remove:",
    msg_key_derive_error: "Failed to derive key:",
    restore_granular_hint: "  F5 Granular Restore (File Browser)",
    browser_title: "Granular Restore",
    browser_folder: "Folder",
    browser_col_name: "Name",
    browser_col_size: "Size",
    browser_selected: "Selected",
    browser_items: "items",
    browser_no_selection: "No files selected",
    browser_done: "✓ Granular restore completed",
    browser_bytes_from: "bytes restored from",
    browser_footer: "↑↓ Navigate │ SPACE Select │ ENTER Open │ BACKSPACE Back │ r Restore │ x All │ ESC Exit",
    settings_profile_prefix: "Profile",
};

pub fn get_locale(lang: &Language) -> &'static Locale {
    match lang {
        Language::PtBr => &PT_BR,
        Language::En => &EN,
    }
}

#[cfg(test)]
mod testes {
    /// O próprio arquivo, lido em tempo de compilação: `Locale` é um struct de `&str`,
    /// sem como percorrer os campos em tempo de execução sem reflexão.
    const FONTE: &str = include_str!("i18n.rs");

    fn bloco(nome: &str) -> &'static str {
        let inicio = FONTE
            .find(&format!("pub const {}: Locale = Locale {{", nome))
            .unwrap_or_else(|| panic!("bloco {} não encontrado", nome));
        let resto = &FONTE[inicio..];
        let fim = resto.find("\n};").unwrap_or_else(|| panic!("fim do bloco {} não encontrado", nome));
        &resto[..fim]
    }

    /// O compilador garante que os dois blocos tenham os mesmos campos (literal de
    /// struct tem de ser completo), mas não que o texto tenha sido traduzido: copiar a
    /// linha do português e esquecer de trocar passa batido.
    #[test]
    fn a_traducao_em_ingles_nao_tem_texto_em_portugues() {
        let en = bloco("EN");
        let suspeitas: Vec<&str> = en
            .lines()
            .filter(|l| l.contains(|c| "ãõçáéíóúâêôà".contains(c)))
            .collect();
        assert!(
            suspeitas.is_empty(),
            "estas linhas da tradução em inglês ainda têm acento (texto não traduzido):\n{}",
            suspeitas.join("\n")
        );
    }

    #[test]
    fn nenhum_texto_de_tela_esta_vazio() {
        for nome in ["PT_BR", "EN"] {
            let vazios: Vec<&str> = bloco(nome)
                .lines()
                .filter(|l| l.trim_end().ends_with(": \"\","))
                .collect();
            assert!(vazios.is_empty(), "campos vazios em {}:\n{}", nome, vazios.join("\n"));
        }
    }

    #[test]
    fn get_locale_devolve_o_idioma_pedido() {
        use super::*;
        assert_eq!(get_locale(&Language::PtBr).yes, PT_BR.yes);
        assert_eq!(get_locale(&Language::En).yes, EN.yes);
        assert_ne!(PT_BR.yes, EN.yes, "os dois idiomas não podem ter o mesmo 'sim'");
    }
}
