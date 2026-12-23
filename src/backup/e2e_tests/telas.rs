//! As demais telas da TUI dirigidas pelas teclas de verdade: painel, logs, perfis de
//! nuvem e o navegador de restauração seletiva. Os handlers aqui exercitados são os
//! mesmos que o laço da TUI chama a cada tecla.
//!
//! Os testes que **gravam `config.json`** (pausar/retomar, excluir job, salvar perfil de
//! nuvem) são `#[ignore]` pelo mesmo motivo de `settings.rs`: escrevem na pasta de dados,
//! então só rodam numa instalação isolada (`BAHMAN_E2E_ISOLATED=1`), e o `config.json`
//! original é restaurado ao fim. Os demais não tocam no disco e rodam no `cargo test`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::settings::ConfigSnapshot;
use super::*;
use crate::models::{AppConfig, CloudProvider};
use crate::tui::app::state::{CloudProfileField, DeleteMode, LogDeleteMode, Screen};
use crate::tui::app::App;
use crate::tui::screens::cloud_profiles::{handle_cloud_profile_form_keys, handle_cloud_profiles_keys};
use crate::tui::screens::dashboard::handle_dashboard_keys;
use crate::tui::screens::logs::handle_logs_keys;
use crate::tui::screens::popups::{
    handle_confirm_delete_cloud_profile_keys, handle_confirm_delete_keys,
    handle_confirm_delete_logs_keys,
};
use crate::tui::screens::restore_browser::{handle_restore_browser_keys, init_browser};

fn locale() -> &'static crate::i18n::Locale {
    crate::i18n::get_locale(&crate::i18n::Language::PtBr)
}

fn painel(app: &mut App, code: KeyCode) {
    handle_dashboard_keys(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn painel_com(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    handle_dashboard_keys(app, KeyEvent::new(code, mods));
}

fn digitar_painel(app: &mut App, texto: &str) {
    for c in texto.chars() {
        painel(app, KeyCode::Char(c));
    }
}

fn app_com(jobs: Vec<crate::models::JobConfig>, gs: &crate::models::GlobalSettings) -> App {
    let mut app = App::new(AppConfig {
        global_settings: gs.clone(),
        cloud_profiles: vec![],
        jobs,
        secrets_needs_unlock: false,
    });
    // `App::new` pode abrir no aviso de versão nova/primeira execução; aqui o assunto é
    // o painel.
    app.screen = Screen::Dashboard;
    app
}

/// Três jobs com nomes distintos, sem rodar backup nenhum.
fn tres_jobs(w: &std::path::Path, gs: &crate::models::GlobalSettings) -> Vec<crate::models::JobConfig> {
    ["Documentos", "Fotos", "Contratos"]
        .iter()
        .map(|nome| {
            let src = w.join(nome);
            fs::create_dir_all(&src).unwrap();
            fs::write(src.join("x.txt"), nome.as_bytes()).unwrap();
            job(nome, &src, std::path::Path::new(&gs.destination), BackupMode::Full, BackupFormat::Folder)
        })
        .collect()
}

// ===================== Painel: navegação, seleção e busca =====================

#[test]
fn painel_navega_com_as_setas_e_da_a_volta() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    assert_eq!(app.table_state.selected(), Some(0), "abre no primeiro job");
    painel(&mut app, KeyCode::Down);
    painel(&mut app, KeyCode::Down);
    assert_eq!(app.table_state.selected(), Some(2));
    painel(&mut app, KeyCode::Down);
    assert_eq!(app.table_state.selected(), Some(0), "do último volta para o primeiro");
    painel(&mut app, KeyCode::Up);
    assert_eq!(app.table_state.selected(), Some(2), "do primeiro volta para o último");
}

#[test]
fn painel_marca_desmarca_e_limpa_a_selecao() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char(' '));
    assert_eq!(app.selected_jobs, vec![true, false, false]);
    painel(&mut app, KeyCode::Char(' '));
    assert_eq!(app.selected_jobs, vec![false, false, false], "espaço de novo desmarca");

    painel(&mut app, KeyCode::Char('x'));
    assert_eq!(app.selected_jobs, vec![true, true, true], "x marca todos");
    painel(&mut app, KeyCode::Char('x'));
    assert_eq!(app.selected_jobs, vec![false, false, false], "x de novo desmarca todos");

    painel(&mut app, KeyCode::Char(' '));
    painel(&mut app, KeyCode::Esc);
    assert_eq!(app.selected_jobs, vec![false, false, false], "Esc limpa a seleção");
}

#[test]
fn painel_busca_filtra_a_lista_e_esc_devolve_tudo() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char('/'));
    assert!(app.searching);
    digitar_painel(&mut app, "cont");
    assert_eq!(app.filtered_indices(), vec![2], "só 'Contratos' casa com 'cont'");

    painel(&mut app, KeyCode::Enter);
    assert!(!app.searching, "Enter sai da edição mas mantém o filtro");
    assert_eq!(app.filtered_indices(), vec![2]);

    painel(&mut app, KeyCode::Char('/'));
    painel(&mut app, KeyCode::Esc);
    assert!(app.search_query.is_empty());
    assert_eq!(app.filtered_indices(), vec![0, 1, 2], "Esc devolve a lista inteira");
}

/// Com a lista filtrada, as teclas têm de agir sobre o job que está na tela — não sobre o
/// de mesmo índice na lista completa.
#[test]
fn painel_com_filtro_edita_o_job_certo() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char('/'));
    digitar_painel(&mut app, "fotos");
    painel(&mut app, KeyCode::Enter);
    assert_eq!(app.filtered_indices(), vec![1]);
    app.table_state.select(Some(0)); // primeira (e única) linha visível

    painel(&mut app, KeyCode::Char('e'));

    assert_eq!(app.screen, Screen::EditJob(1), "o índice tem de ser o real, não o da tela");
    assert_eq!(app.job.data.name, "Fotos");
}

#[test]
fn painel_atalhos_abrem_as_telas() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char('a'));
    assert_eq!(app.screen, Screen::AddJob);
    assert!(app.job.data.name.is_empty(), "o formulário de novo job tem de vir limpo");

    app.screen = Screen::Dashboard;
    painel(&mut app, KeyCode::Char('l'));
    assert_eq!(app.screen, Screen::Logs);

    app.screen = Screen::Dashboard;
    painel(&mut app, KeyCode::Char('c'));
    assert_eq!(app.screen, Screen::Settings);
    assert_eq!(app.settings.field, 0);

    app.screen = Screen::Dashboard;
    painel_com(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert_eq!(app.screen, Screen::CloudProfiles);

    app.screen = Screen::Dashboard;
    painel(&mut app, KeyCode::Char('t'));
    assert_eq!(app.screen, Screen::Restore(0));
}

#[test]
fn painel_ajuda_abre_e_fecha_sem_engolir_o_resto() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char('h'));
    assert!(app.show_help);

    // Com a ajuda aberta, as outras teclas não podem agir por trás do popup.
    painel(&mut app, KeyCode::Down);
    assert_eq!(app.table_state.selected(), Some(0));
    painel(&mut app, KeyCode::Char('a'));
    assert_eq!(app.screen, Screen::Dashboard, "'a' não pode abrir o formulário com a ajuda aberta");

    painel(&mut app, KeyCode::Esc);
    assert!(!app.show_help);
    painel(&mut app, KeyCode::Down);
    assert_eq!(app.table_state.selected(), Some(1), "fechada a ajuda, as setas voltam a andar");
}

#[test]
fn painel_q_encerra_a_tui() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    assert!(!app.should_quit);
    painel(&mut app, KeyCode::Char('q'));
    assert!(app.should_quit);
}

/// Shift+R roda o "ensaio": lê a origem e diz o que seria copiado, sem escrever nada.
#[tokio::test(flavor = "multi_thread")]
async fn painel_shift_r_faz_o_ensaio_e_enter_fecha_o_relatorio() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("Ensaio", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let mut app = app_com(vec![j], &gs);

    painel_com(&mut app, KeyCode::Char('R'), KeyModifiers::SHIFT);
    assert!(app.is_dry_running);

    let relatorio = app
        .dry_run_rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("o ensaio não terminou em 1 min")
        .expect("o ensaio não deveria falhar");
    assert!(!relatorio.new_files.is_empty(), "o ensaio tem de achar os arquivos da origem");
    app.dry_run_report = Some(relatorio);
    app.is_dry_running = false;

    painel(&mut app, KeyCode::Enter);
    assert!(app.dry_run_report.is_none(), "Enter fecha o relatório");
    assert!(
        fs::read_dir(&dest).unwrap().next().is_none(),
        "o ensaio não pode ter escrito nada no destino"
    );
}

/// "Mark all" and Delete act on what the search shows. A job hidden by it stays untouched.
#[test]
fn mark_all_and_delete_ignore_the_jobs_hidden_by_the_search() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    for (key, mods) in [(KeyCode::Char('x'), KeyModifiers::NONE), (KeyCode::Char('a'), KeyModifiers::CONTROL)] {
        let mut app = app_com(tres_jobs(w.path(), &gs), &gs);
        painel(&mut app, KeyCode::Char(' ')); // marks Documentos, hidden by the search below
        painel(&mut app, KeyCode::Char('/'));
        digitar_painel(&mut app, "cont");
        painel(&mut app, KeyCode::Enter);
        painel_com(&mut app, key, mods);
        assert_eq!(app.selected_jobs, vec![true, false, true]);
        painel(&mut app, KeyCode::Delete);
        assert_eq!(app.screen, Screen::ConfirmDelete(DeleteMode::Multiple(vec![2]), 1));
        app.screen = Screen::Dashboard;
        painel_com(&mut app, key, mods);
        assert_eq!(app.selected_jobs, vec![true, false, false], "the second time unmarks only the visible ones");
        painel(&mut app, KeyCode::Delete);
        assert_eq!(app.screen, Screen::ConfirmDelete(DeleteMode::Single(2), 1));
    }
}

/// The daemon ignores a paused job; asking for it must say so instead of doing nothing.
#[test]
fn running_a_paused_job_explains_why_it_does_not_run() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut jobs = tres_jobs(w.path(), &gs);
    jobs[0].is_enabled = false;
    let mut app = app_com(jobs, &gs);
    assert!(!app.run_now(&[0]));
    assert_eq!(app.toast.clone().unwrap().0, locale().msg_job_paused);
}

#[test]
fn painel_delete_pergunta_antes_e_n_cancela() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Down); // foca "Fotos"
    painel(&mut app, KeyCode::Delete);
    assert_eq!(app.screen, Screen::ConfirmDelete(DeleteMode::Single(1), 1));

    handle_confirm_delete_keys(&mut app, KeyCode::Char('n'), DeleteMode::Single(1), 1);
    assert_eq!(app.screen, Screen::Dashboard);
    assert_eq!(app.config.jobs.len(), 3, "'n' não pode apagar nada");
}

/// Excluir vários pede confirmação **duas** vezes: o primeiro Enter só leva ao segundo
/// aviso, e um Esc no meio cancela tudo.
#[test]
fn painel_excluir_varios_exige_duas_confirmacoes() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char(' ')); // marca Documentos
    painel(&mut app, KeyCode::Down);
    painel(&mut app, KeyCode::Char(' ')); // marca Fotos
    painel(&mut app, KeyCode::Delete);
    assert_eq!(app.screen, Screen::ConfirmDelete(DeleteMode::Multiple(vec![0, 1]), 1));

    handle_confirm_delete_keys(&mut app, KeyCode::Enter, DeleteMode::Multiple(vec![0, 1]), 1);
    assert_eq!(
        app.screen,
        Screen::ConfirmDelete(DeleteMode::Multiple(vec![0, 1]), 2),
        "o primeiro Enter só leva ao segundo aviso"
    );
    assert_eq!(app.config.jobs.len(), 3, "nada pode ter sido apagado ainda");

    handle_confirm_delete_keys(&mut app, KeyCode::Esc, DeleteMode::Multiple(vec![0, 1]), 2);
    assert_eq!(app.screen, Screen::Dashboard);
    assert_eq!(app.config.jobs.len(), 3, "Esc no segundo aviso cancela");
}

// ===================== Tela de logs =====================

/// Registra `n` execuções do job no histórico e devolve o App já na tela de logs.
fn app_com_logs(gs: &crate::models::GlobalSettings, job_id: &str) -> App {
    // Every test in this process shares one in-memory history, and the screen shows at most 100
    // rows: past that, deleting one brings in another and the count does not change.
    crate::database::clear_all_logs().unwrap();
    crate::database::log_execution(job_id, "SUCCESS", Some(&format!("ok-{}", job_id))).unwrap();
    crate::database::log_execution(job_id, "ERROR", Some(&format!("disco-cheio-{}", job_id))).unwrap();
    crate::database::log_execution(job_id, "SUCCESS", Some(&format!("ok2-{}", job_id))).unwrap();
    let mut app = app_com(vec![], gs);
    app.screen = Screen::Logs;
    app.reload_logs();
    app.db_logs_state.select(Some(0));
    app
}

#[test]
fn logs_navegam_filtram_e_esc_volta_ao_painel() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let job_id = uuid::Uuid::new_v4().to_string();
    let mut app = app_com_logs(&gs, &job_id);
    let total = app.db_logs.len();
    assert!(total >= 3);

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(app.db_logs_state.selected(), Some(1));
    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    assert_eq!(app.db_logs_state.selected(), Some(total - 1), "do primeiro vai para o último");

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL));
    assert!(app.log_searching);
    for c in format!("disco-cheio-{}", job_id).chars() {
        handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(app.db_logs.len(), 1, "o filtro tem de sobrar só o registro de erro");
    assert_eq!(app.db_logs[0].status, "ERROR");

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.log_search_query.is_empty());
    assert_eq!(app.db_logs.len(), total, "Esc na busca devolve a lista inteira");

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Dashboard);
}

#[test]
fn logs_delete_pergunta_antes_e_apaga_so_o_registro_focado() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let job_id = uuid::Uuid::new_v4().to_string();
    let mut app = app_com_logs(&gs, &job_id);
    let total = app.db_logs.len();
    let alvo = app.db_logs[0].id;

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::ConfirmDeleteLogs(LogDeleteMode::Single(alvo)));

    handle_confirm_delete_logs_keys(&mut app, KeyCode::Char('n'), LogDeleteMode::Single(alvo));
    assert_eq!(app.db_logs.len(), total, "'n' não pode apagar nada");

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
    handle_confirm_delete_logs_keys(&mut app, KeyCode::Char('y'), LogDeleteMode::Single(alvo));
    assert_eq!(app.screen, Screen::Logs);
    assert_eq!(app.db_logs.len(), total - 1);
    assert!(!app.db_logs.iter().any(|l| l.id == alvo), "o registro escolhido tem de ter sumido");
}

/// Ctrl+Delete com um filtro ativo apaga **os filtrados**, não o histórico inteiro.
#[test]
fn logs_ctrl_delete_com_filtro_apaga_so_os_filtrados() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let job_id = uuid::Uuid::new_v4().to_string();
    let mut app = app_com_logs(&gs, &job_id);
    let total = app.db_logs.len();

    app.log_search_query = format!("disco-cheio-{}", job_id);
    app.reload_logs();
    let filtrados: Vec<i64> = app.get_filtered_logs().iter().map(|l| l.id).collect();
    assert_eq!(filtrados.len(), 1);

    handle_logs_keys(&mut app, KeyEvent::new(KeyCode::Delete, KeyModifiers::CONTROL));
    assert_eq!(app.screen, Screen::ConfirmDeleteLogs(LogDeleteMode::Filtered(filtrados.clone())));

    handle_confirm_delete_logs_keys(&mut app, KeyCode::Enter, LogDeleteMode::Filtered(filtrados));
    app.log_search_query.clear();
    app.reload_logs();
    assert_eq!(app.db_logs.len(), total - 1, "só o registro filtrado podia sair");
}

// ===================== Perfis de nuvem =====================

fn perfil(app: &mut App, code: KeyCode) {
    handle_cloud_profiles_keys(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn form(app: &mut App, code: KeyCode, edit: Option<usize>) {
    handle_cloud_profile_form_keys(app, KeyEvent::new(code, KeyModifiers::NONE), edit, locale());
}

/// Vai até o campo pedido com as setas e digita o valor, como o usuário faria.
fn preencher(app: &mut App, campo: CloudProfileField, valor: &str, edit: Option<usize>) {
    for _ in 0..12 {
        form(app, KeyCode::Up, edit);
    }
    for _ in 0..12 {
        if crate::tui::screens::cloud_profiles::get_visible_profile_fields(&app.profile_form)
            .get(app.profile_field)
            == Some(&campo)
        {
            form(app, KeyCode::Enter, edit); // entra em edição
            assert!(app.profile_editing, "Enter devia abrir a edição de {:?}", campo);
            for _ in 0..app.profile_input.chars().count() {
                form(app, KeyCode::Backspace, edit);
            }
            for c in valor.chars() {
                form(app, KeyCode::Char(c), edit);
            }
            form(app, KeyCode::Enter, edit); // aplica
            assert!(!app.profile_editing);
            return;
        }
        form(app, KeyCode::Down, edit);
    }
    panic!("campo {:?} não apareceu no formulário", campo);
}

#[test]
fn perfil_de_nuvem_mostra_os_campos_do_provedor_escolhido() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);

    perfil(&mut app, KeyCode::Char('a'));
    assert_eq!(app.screen, Screen::CloudProfileForm(None));

    // O provedor é o segundo campo; as setas trocam entre os quatro.
    form(&mut app, KeyCode::Down, None);
    let inicial = app.profile_form.provider.clone();
    form(&mut app, KeyCode::Right, None);
    assert_ne!(app.profile_form.provider, inicial, "→ tem de trocar o provedor");
    form(&mut app, KeyCode::Left, None);
    assert_eq!(app.profile_form.provider, inicial, "← tem de voltar");

    app.profile_form.provider = CloudProvider::S3;
    let campos = crate::tui::screens::cloud_profiles::get_visible_profile_fields(&app.profile_form);
    assert!(campos.contains(&CloudProfileField::Bucket), "S3 mostra bucket");
    assert!(!campos.contains(&CloudProfileField::Host), "S3 não mostra host");

    app.profile_form.provider = CloudProvider::Sftp;
    let campos = crate::tui::screens::cloud_profiles::get_visible_profile_fields(&app.profile_form);
    assert!(campos.contains(&CloudProfileField::Host), "SFTP mostra host");
    assert!(!campos.contains(&CloudProfileField::Bucket), "SFTP não mostra bucket");

    form(&mut app, KeyCode::Esc, None);
    assert_eq!(app.screen, Screen::CloudProfiles, "Esc sai sem salvar");
    assert!(app.config.cloud_profiles.is_empty());
}

#[test]
fn perfil_de_nuvem_esc_na_edicao_descarta_o_que_foi_digitado() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);

    perfil(&mut app, KeyCode::Char('a'));
    preencher(&mut app, CloudProfileField::Name, "Servidor da firma", None);
    assert_eq!(app.profile_form.name, "Servidor da firma");

    // Entra de novo no campo, digita e desiste com Esc.
    form(&mut app, KeyCode::Enter, None);
    for c in "LIXO".chars() {
        form(&mut app, KeyCode::Char(c), None);
    }
    form(&mut app, KeyCode::Esc, None);
    assert!(!app.profile_editing);
    assert_eq!(app.profile_form.name, "Servidor da firma", "Esc na edição não pode gravar");
    assert_eq!(app.screen, Screen::CloudProfileForm(None), "o primeiro Esc fecha só a edição");
}

// ===================== Navegador de restauração seletiva =====================

fn navegador(app: &mut App, code: KeyCode) {
    handle_restore_browser_keys(app, KeyEvent::new(code, KeyModifiers::NONE), 0);
}

/// App já com o backup feito, na tela do navegador de arquivos.
fn app_no_navegador(j: &crate::models::JobConfig, gs: &crate::models::GlobalSettings) -> App {
    let mut app = app_com(vec![j.clone()], gs);
    app.init_restore(0);
    assert!(!app.restore.snapshots.is_empty(), "a tela tem de achar o snapshot");
    init_browser(&mut app, 0);
    app.screen = Screen::RestoreBrowser(0);
    app
}

fn linha(app: &App) -> &crate::tui::app::BrowserEntry {
    let i = app.browser.table_state.selected().expect("nenhuma linha focada");
    &app.browser.entries[i]
}

/// Desce até a linha de nome `nome` no nível atual.
fn ir_para(app: &mut App, nome: &str) {
    for _ in 0..app.browser.entries.len() {
        navegador(app, KeyCode::Up);
    }
    for _ in 0..app.browser.entries.len() {
        if linha(app).name == nome {
            return;
        }
        navegador(app, KeyCode::Down);
    }
    panic!("'{}' não apareceu entre {:?}", nome, app.browser.entries.iter().map(|e| &e.name).collect::<Vec<_>>());
}

#[tokio::test(flavor = "multi_thread")]
async fn navegador_entra_e_sai_das_pastas_com_as_teclas() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("NavPastas", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");

    let mut app = app_no_navegador(&j, &gs);
    assert!(app.browser.path.is_empty(), "começa na raiz do snapshot");

    ir_para(&mut app, "sub");
    assert!(linha(&app).is_dir);
    navegador(&mut app, KeyCode::Enter);
    assert_eq!(app.browser.path, "sub");
    assert!(
        app.browser.entries.iter().any(|e| e.name == "deep"),
        "dentro de 'sub' tem de aparecer 'deep'"
    );

    ir_para(&mut app, "deep");
    navegador(&mut app, KeyCode::Enter);
    assert_eq!(app.browser.path, "sub/deep");

    navegador(&mut app, KeyCode::Backspace);
    assert_eq!(app.browser.path, "sub", "Backspace sobe um nível");
    navegador(&mut app, KeyCode::Backspace);
    assert_eq!(app.browser.path, "", "e volta para a raiz");

    navegador(&mut app, KeyCode::Backspace);
    assert_eq!(app.screen, Screen::Restore(0), "na raiz, Backspace volta para a tela de restauração");
}

#[tokio::test(flavor = "multi_thread")]
async fn navegador_sem_nada_marcado_avisa_e_nao_restaura() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("NavVazio", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");

    let saida = w.path().join("saida");
    let mut app = app_no_navegador(&j, &gs);
    app.restore.dest = saida.to_string_lossy().to_string();

    navegador(&mut app, KeyCode::F(2));

    assert!(!app.restore.running, "não pode ter começado restauração nenhuma");
    assert!(app.toast.is_some(), "o usuário tem de ser avisado de que não marcou nada");
    assert!(!saida.exists(), "nada podia ter sido escrito no destino");
}

/// O que a restauração seletiva promete: marcar dois arquivos e receber só esses dois,
/// com o conteúdo certo e sem o resto do backup junto.
#[tokio::test(flavor = "multi_thread")]
async fn navegador_restaura_so_o_que_foi_marcado() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("NavSeletivo", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");

    let saida = w.path().join("restaurado-seletivo");
    let mut app = app_no_navegador(&j, &gs);
    app.restore.dest = saida.to_string_lossy().to_string();

    // Um arquivo na raiz...
    ir_para(&mut app, "a.txt");
    navegador(&mut app, KeyCode::Char(' '));
    assert!(app.browser.selected.contains("a.txt"));

    // ...e outro dentro de uma subpasta, com acento e espaço no nome.
    ir_para(&mut app, "sub");
    navegador(&mut app, KeyCode::Enter);
    ir_para(&mut app, "ação e espaço.txt");
    navegador(&mut app, KeyCode::Char(' '));
    assert_eq!(app.browser.selected.len(), 2);

    // Marcar e desmarcar não pode deixar resto.
    navegador(&mut app, KeyCode::Char(' '));
    assert_eq!(app.browser.selected.len(), 1);
    navegador(&mut app, KeyCode::Char(' '));
    assert_eq!(app.browser.selected.len(), 2);

    navegador(&mut app, KeyCode::F(2));
    assert!(app.restore.running, "a tela deveria entrar em 'restaurando...'");
    let done = app
        .restore_done_rx
        .recv_timeout(std::time::Duration::from_secs(120))
        .expect("a restauração seletiva não terminou em 2 min");
    done.result.expect("a restauração seletiva deveria ter dado certo");

    let restaurado = tree_hashes(&saida);
    let completo = tree_hashes(&src);
    let esperado: std::collections::BTreeMap<String, String> = completo
        .iter()
        .filter(|(k, _)| *k == "a.txt" || *k == "sub/ação e espaço.txt")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    assert_eq!(esperado.len(), 2, "os dois arquivos têm de existir na origem");
    assert_eq!(restaurado, esperado, "só os dois arquivos marcados, byte a byte");
}

// ===================== Gravam config.json: só em instalação isolada =====================

/// Config em disco é obrigatório: o painel recarrega o `config.json` antes de pausar,
/// retomar ou excluir, para não sobrescrever o que outra janela tenha salvado.
fn app_salvo(jobs: Vec<crate::models::JobConfig>, gs: &crate::models::GlobalSettings) -> App {
    let config = AppConfig {
        global_settings: gs.clone(),
        cloud_profiles: vec![],
        jobs,
        secrets_needs_unlock: false,
    };
    config.save_merged().unwrap();
    let mut app = App::new(config);
    app.screen = Screen::Dashboard;
    app
}

fn do_disco() -> AppConfig {
    AppConfig::load().unwrap()
}

#[test]
#[ignore]
fn painel_enter_pausa_e_retoma_o_job_no_disco() {
    let Some(dir) = isolated_data_dir_or_skip("painel_enter_pausa_e_retoma") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Down); // foca "Fotos"
    painel(&mut app, KeyCode::Enter);

    let disco = do_disco();
    assert!(!disco.jobs[1].is_enabled, "o job focado tem de ficar pausado no disco");
    assert!(disco.jobs[0].is_enabled && disco.jobs[2].is_enabled, "os outros não podem ser tocados");

    painel(&mut app, KeyCode::Enter);
    assert!(do_disco().jobs[1].is_enabled, "o segundo Enter tem de retomar");
}

/// Retomar um job cujo horário já passou não pode dispará-lo na hora: reagenda para a
/// frente.
#[test]
#[ignore]
fn painel_retomar_job_atrasado_reagenda_para_o_futuro() {
    let Some(dir) = isolated_data_dir_or_skip("painel_retomar_job_atrasado") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut jobs = tres_jobs(w.path(), &gs);
    jobs[0].is_enabled = false;
    jobs[0].next_backup_time = Some(chrono::Utc::now() - chrono::Duration::hours(5));
    let mut app = app_salvo(jobs, &gs);

    painel(&mut app, KeyCode::Enter); // retoma o primeiro

    let disco = do_disco();
    assert!(disco.jobs[0].is_enabled);
    assert!(
        disco.jobs[0].next_backup_time.unwrap() > chrono::Utc::now(),
        "o horário tem de ir para a frente, senão o backup dispara no mesmo segundo"
    );
}

/// Regressão: a lista de jobs pode encolher (outra janela da TUI, edição externa) entre
/// marcar e confirmar. Indexar direto derrubava a TUI numa tecla normal.
#[test]
#[ignore]
fn painel_enter_com_indice_fora_da_lista_nao_derruba() {
    let Some(dir) = isolated_data_dir_or_skip("painel_indice_fora_da_lista") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(tres_jobs(w.path(), &gs), &gs);

    // Marca os três e, pelas costas, grava um config com um job só.
    painel(&mut app, KeyCode::Char('x'));
    let mut encolhido = do_disco();
    encolhido.jobs.truncate(1);
    encolhido.save_merged().unwrap();

    painel(&mut app, KeyCode::Enter); // recarrega do disco e aplica nos índices marcados

    assert_eq!(do_disco().jobs.len(), 1, "não pode ressuscitar os jobs apagados");
}

#[test]
#[ignore]
fn painel_delete_confirmado_exclui_o_job_do_disco() {
    let Some(dir) = isolated_data_dir_or_skip("painel_delete_confirmado") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Down); // "Fotos"
    painel(&mut app, KeyCode::Delete);
    handle_confirm_delete_keys(&mut app, KeyCode::Char('y'), DeleteMode::Single(1), 1);

    let disco = do_disco();
    assert_eq!(disco.jobs.len(), 2);
    assert!(!disco.jobs.iter().any(|j| j.name == "Fotos"), "o job escolhido tem de sumir");
    assert_eq!(app.selected_jobs.len(), 2, "a lista de marcados acompanha o tamanho novo");
}

#[test]
#[ignore]
fn painel_excluir_varios_confirmado_exclui_todos_os_marcados() {
    let Some(dir) = isolated_data_dir_or_skip("painel_excluir_varios") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(tres_jobs(w.path(), &gs), &gs);

    painel(&mut app, KeyCode::Char(' '));
    painel(&mut app, KeyCode::Down);
    painel(&mut app, KeyCode::Char(' '));
    painel(&mut app, KeyCode::Delete);
    handle_confirm_delete_keys(&mut app, KeyCode::Enter, DeleteMode::Multiple(vec![0, 1]), 1);
    handle_confirm_delete_keys(&mut app, KeyCode::Enter, DeleteMode::Multiple(vec![0, 1]), 2);

    let disco = do_disco();
    assert_eq!(disco.jobs.len(), 1);
    assert_eq!(disco.jobs[0].name, "Contratos", "só o não-marcado pode sobrar");
    assert!(app.marked_jobs().is_empty(), "a seleção tem de ser limpa depois de excluir");
}

#[test]
#[ignore]
fn perfil_de_nuvem_criado_editado_e_excluido_pelas_teclas() {
    let Some(dir) = isolated_data_dir_or_skip("perfil_de_nuvem_crud") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(vec![], &gs);
    let antes = do_disco().cloud_profiles.len();

    // Criar
    perfil(&mut app, KeyCode::Char('a'));
    app.profile_form.provider = CloudProvider::Sftp;
    preencher(&mut app, CloudProfileField::Name, "Servidor da firma", None);
    preencher(&mut app, CloudProfileField::Host, "backup.exemplo.com", None);
    preencher(&mut app, CloudProfileField::Port, "2222", None);
    preencher(&mut app, CloudProfileField::AccessKey, "bruno", None);
    preencher(&mut app, CloudProfileField::SecretKey, "senha-secreta", None);
    form(&mut app, KeyCode::F(2), None);
    assert_eq!(app.screen, Screen::CloudProfiles);

    let disco = do_disco();
    assert_eq!(disco.cloud_profiles.len(), antes + 1);
    let novo = disco.cloud_profiles.last().unwrap();
    assert_eq!(novo.name, "Servidor da firma");
    assert_eq!(novo.settings.host, "backup.exemplo.com");
    assert_eq!(novo.settings.port, 2222, "a porta digitada tem de virar número");
    assert_eq!(novo.settings.secret_key, "senha-secreta");
    let id = novo.id.clone();

    // Editar: o id tem de ser preservado, senão os jobs que apontam para ele quebram.
    let i = disco.cloud_profiles.len() - 1;
    app.config = disco;
    app.profile_table_state.select(Some(i));
    perfil(&mut app, KeyCode::Char('e'));
    assert_eq!(app.screen, Screen::CloudProfileForm(Some(i)));
    assert_eq!(app.profile_form.host, "backup.exemplo.com", "o formulário abre preenchido");
    preencher(&mut app, CloudProfileField::Host, "outro.exemplo.com", Some(i));
    form(&mut app, KeyCode::Enter, Some(i));
    assert!(app.profile_editing);
    handle_cloud_profile_form_keys(&mut app, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL), Some(i), locale());

    let disco = do_disco();
    assert_eq!(disco.cloud_profiles.len(), antes + 1, "editar não pode criar um segundo perfil");
    assert_eq!(disco.cloud_profiles[i].settings.host, "outro.exemplo.com");
    assert_eq!(disco.cloud_profiles[i].id, id, "o id tem de ser o mesmo");

    // Excluir
    app.config = disco;
    app.profile_table_state.select(Some(i));
    perfil(&mut app, KeyCode::Delete);
    assert_eq!(app.screen, Screen::ConfirmDeleteCloudProfile(i));
    handle_confirm_delete_cloud_profile_keys(&mut app, KeyCode::Char('n'), i, locale());
    assert_eq!(do_disco().cloud_profiles.len(), antes + 1, "'n' não pode apagar");

    perfil(&mut app, KeyCode::Delete);
    handle_confirm_delete_cloud_profile_keys(&mut app, KeyCode::Char('y'), i, locale());
    assert_eq!(do_disco().cloud_profiles.len(), antes, "o perfil tem de sair do disco");
}

// ===================== Teclas das Configurações e do formulário de job =====================

fn config_tecla(app: &mut App, code: KeyCode) {
    crate::tui::screens::settings::handle_settings_keys(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn form_job(app: &mut App, code: KeyCode, edit: Option<usize>) {
    crate::tui::screens::job_form::handle_job_form_keys(app, KeyEvent::new(code, KeyModifiers::NONE), edit);
}

/// Leva o foco das Configurações até o campo pedido, subindo tudo antes (a lista não dá
/// a volta). Devolve `false` se o campo não estiver visível neste estado.
fn ir_ate_config(app: &mut App, alvo: crate::tui::app::state::SettingsField) -> bool {
    for _ in 0..app.settings_field_count() {
        config_tecla(app, KeyCode::Up);
    }
    for _ in 0..app.settings_field_count() {
        if app.current_settings_field() == alvo {
            return true;
        }
        config_tecla(app, KeyCode::Down);
    }
    false
}

#[test]
fn configuracoes_navegam_com_as_setas_e_param_nas_bordas() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);
    app.screen = Screen::Settings;

    assert_eq!(app.settings.field, 0);
    config_tecla(&mut app, KeyCode::Up);
    assert_eq!(app.settings.field, 0, "no primeiro campo, ↑ não pode sair da lista");

    config_tecla(&mut app, KeyCode::Down);
    assert_eq!(app.settings.field, 1);

    let ultimo = app.settings_field_count() - 1;
    for _ in 0..app.settings_field_count() + 5 {
        config_tecla(&mut app, KeyCode::Down);
    }
    assert_eq!(app.settings.field, ultimo, "no último campo, ↓ não pode passar do fim");
}

#[test]
fn configuracoes_enter_abre_a_edicao_e_esc_descarta_o_que_foi_digitado() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);
    app.screen = Screen::Settings;
    assert!(ir_ate_config(&mut app, crate::tui::app::state::SettingsField::Timezone));
    let antes = app.config.global_settings.timezone.clone();

    config_tecla(&mut app, KeyCode::Enter);
    assert!(app.settings.editing, "Enter tem de abrir a edição");
    assert_eq!(app.settings.input, antes, "o campo abre com o valor atual");

    for c in "America/Sao_Paulo".chars() {
        config_tecla(&mut app, KeyCode::Char(c));
    }
    config_tecla(&mut app, KeyCode::Esc);
    assert!(!app.settings.editing);
    assert_eq!(app.config.global_settings.timezone, antes, "Esc na edição não pode gravar");
}

#[test]
fn configuracoes_esc_e_q_voltam_para_o_painel() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);

    app.screen = Screen::Settings;
    config_tecla(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Dashboard);

    app.screen = Screen::Settings;
    config_tecla(&mut app, KeyCode::Char('q'));
    assert_eq!(app.screen, Screen::Dashboard);
}

/// A senha de recuperação é a única saída se a máquina trocar: a tela tem de abrir pelo
/// teclado, e o pedido de remoção só pode aparecer se existir senha para remover.
#[test]
fn configuracoes_enter_na_senha_de_recuperacao_abre_a_tela() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);
    app.screen = Screen::Settings;
    assert!(ir_ate_config(&mut app, crate::tui::app::state::SettingsField::RecoveryPassphrase));

    config_tecla(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::SetRecoveryPassphrase);
    assert_eq!(app.set_passphrase.step, 0, "tem de começar no primeiro passo, limpa");
    assert!(app.set_passphrase.input.is_empty());
}

#[test]
fn formulario_de_job_navega_e_esc_volta_sem_salvar() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(tres_jobs(w.path(), &gs), &gs);
    app.screen = Screen::AddJob;

    form_job(&mut app, KeyCode::Up, None);
    assert_eq!(app.job.field, 0, "no primeiro campo, ↑ não sai da lista");
    form_job(&mut app, KeyCode::Down, None);
    assert_eq!(app.job.field, 1);
    for _ in 0..app.job_field_count() + 5 {
        form_job(&mut app, KeyCode::Down, None);
    }
    assert_eq!(app.job.field, app.job_field_count() - 1, "↓ não passa do último campo");

    form_job(&mut app, KeyCode::Esc, None);
    assert_eq!(app.screen, Screen::Dashboard);
    assert_eq!(app.config.jobs.len(), 3, "sair com Esc não pode criar job");
}

#[test]
fn formulario_de_job_setas_trocam_o_formato_sem_gravar() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);
    app.screen = Screen::AddJob;
    assert!(ir_ate_job(&mut app, crate::tui::app::state::JobField::Format));

    let inicial = app.job.data.backup_format.clone();
    form_job(&mut app, KeyCode::Right, None);
    assert_ne!(app.job.data.backup_format, inicial, "→ tem de trocar o formato");
    form_job(&mut app, KeyCode::Left, None);
    assert_eq!(app.job.data.backup_format, inicial, "← tem de voltar");
    assert!(app.config.jobs.is_empty(), "mexer no formulário não grava nada");
}

/// Ctrl+G dentro da edição devolve o campo ao valor global.
#[test]
fn formulario_de_job_ctrl_g_devolve_o_campo_ao_global() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_com(vec![], &gs);
    app.screen = Screen::AddJob;
    assert!(ir_ate_job(&mut app, crate::tui::app::state::JobField::DestinationPath));

    form_job(&mut app, KeyCode::Enter, None);
    assert!(app.job.editing);
    for c in "D:\\caminho\\proprio".chars() {
        form_job(&mut app, KeyCode::Char(c), None);
    }
    crate::tui::screens::job_form::handle_job_form_keys(
        &mut app,
        KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
        None,
    );

    assert!(!app.job.editing);
    assert!(app.job.data.use_global_dest, "o campo tem de voltar a seguir o global");
}

/// What would silently break a job is refused on save, and the form stays open.
#[test]
fn the_job_form_refuses_what_would_break_the_job() {
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let jobs = tres_jobs(w.path(), &gs);
    let taken = jobs[0].name.to_uppercase();
    let locale = crate::i18n::get_locale(&gs.language);

    let attempt = |edit: &dyn Fn(&mut crate::tui::app::state::JobFormData)| {
        let mut app = app_com(jobs.clone(), &gs);
        app.screen = Screen::AddJob;
        app.job.data = crate::tui::app::JobFormData::from_job(&jobs[1]);
        app.job.data.name = "Livre".into();
        edit(&mut app.job.data);
        form_job(&mut app, KeyCode::F(2), None);
        assert_eq!(app.screen, Screen::AddJob, "the form must stay open");
        assert_eq!(app.config.jobs.len(), jobs.len());
        app.toast.clone().expect("the reason must be shown").0
    };
    assert_eq!(attempt(&|d| d.name = taken.clone()), locale.msg_duplicate_job_name);
    assert_eq!(attempt(&|d| {
        d.schedule_mode = crate::models::ScheduleMode::Cron;
        d.cron_expression = "0 3 * *".into();
    }), locale.msg_invalid_cron);
    assert_eq!(attempt(&|d| {
        d.use_global_limit = false;
        d.retention_limit = "0".into();
    }), locale.msg_retention_zero);
    assert_eq!(attempt(&|d| {
        d.use_global_limit = false;
        d.retention_limit = "1O".into();
    }), locale.msg_invalid_number.replace("{}", locale.form_retention));

    // Typed and confirmed in the field itself: the reason shows and the field stays open.
    let mut app = app_com(jobs.clone(), &gs);
    app.screen = Screen::AddJob;
    app.job.data = crate::tui::app::JobFormData::from_job(&jobs[1]);
    app.job.data.schedule_mode = crate::models::ScheduleMode::Interval;
    assert!(ir_ate_job(&mut app, crate::tui::app::state::JobField::Interval));
    for key in [KeyCode::Enter, KeyCode::F(2)] {
        app.job.editing = true;
        app.job.input = "0".into();
        form_job(&mut app, key, None);
        assert_eq!(app.toast.clone().unwrap().0, locale.msg_invalid_interval);
        assert!(app.job.editing && app.screen == Screen::AddJob);
    }
}

/// When config.json cannot be written the form stays open and says why. It used to say "saved".
#[test]
#[ignore]
fn a_config_that_cannot_be_written_is_not_reported_as_saved() {
    let Some(dir) = isolated_data_dir_or_skip("config_cannot_be_written") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(tres_jobs(w.path(), &gs), &gs);
    let path = AppConfig::get_config_path();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap(); // a folder in its place refuses the write

    app.screen = Screen::AddJob;
    app.job.data = crate::tui::app::JobFormData::from_job(&app.config.jobs[1]);
    app.job.data.name = "Nova".into();
    form_job(&mut app, KeyCode::F(2), None);
    let form = (app.screen.clone(), app.config.jobs.len(), app.toast.clone().unwrap().0);
    app.settings.input = "7".into();
    ir_ate_config(&mut app, crate::tui::app::state::SettingsField::Retention);
    let setting = app.apply_settings_input();
    std::fs::remove_dir(&path).unwrap();

    assert_eq!((form.0, form.1), (Screen::AddJob, 3));
    assert!(form.2.starts_with(locale().msg_not_saved), "{}", form.2);
    assert!(!setting);
}

/// A config.json that cannot be read holds every job of the user: it must never be replaced by
/// the default one.
#[test]
#[ignore]
fn an_unreadable_config_is_not_replaced_by_the_default() {
    let Some(dir) = isolated_data_dir_or_skip("unreadable_config") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let w = workdir();
    let default = || AppConfig {
        global_settings: global_settings(&w.path().join("destino")),
        cloud_profiles: vec![],
        jobs: vec![],
        secrets_needs_unlock: false,
    };
    let path = AppConfig::get_config_path();
    std::fs::write(&path, b"{ \"jobs\": [ cortado").unwrap();
    assert!(AppConfig::load_or_create(default).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"{ \"jobs\": [ cortado");

    std::fs::remove_file(&path).unwrap();
    AppConfig::load_or_create(default).unwrap();
    // Asked again: on Linux, with no config.json beside the executable, the data folder changes.
    assert!(AppConfig::get_config_path().exists(), "the first run still creates the file");
}

/// Mesma ideia de `ir_ate_config`, para o formulário de job.
fn ir_ate_job(app: &mut App, alvo: crate::tui::app::state::JobField) -> bool {
    for _ in 0..app.job_field_count() {
        form_job(app, KeyCode::Up, None);
    }
    for _ in 0..app.job_field_count() {
        if app.current_job_field() == alvo {
            return true;
        }
        form_job(app, KeyCode::Down, None);
    }
    false
}

// ===================== Senha de recuperação (mexe em secrets.key) =====================

fn popup_senha(app: &mut App, code: KeyCode) {
    crate::tui::screens::popups::handle_set_recovery_passphrase_keys(
        app,
        KeyEvent::new(code, KeyModifiers::NONE),
    );
}

fn popup_destravar(app: &mut App, code: KeyCode) {
    crate::tui::screens::popups::handle_unlock_secrets_keys(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn digitar_senha(app: &mut App, texto: &str, popup: fn(&mut App, KeyCode)) {
    for c in texto.chars() {
        popup(app, KeyCode::Char(c));
    }
}

#[test]
#[ignore]
fn senha_de_recuperacao_pede_duas_vezes_e_recusa_as_diferentes() {
    let Some(dir) = isolated_data_dir_or_skip("senha_de_recuperacao_duas_vezes") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(vec![], &gs);
    app.screen = Screen::SetRecoveryPassphrase;
    let tinha_senha = crate::secrets::has_recovery_passphrase(&dir);

    // Enter com o campo vazio não passa de passo.
    popup_senha(&mut app, KeyCode::Enter);
    assert_eq!(app.set_passphrase.step, 0);
    assert!(app.set_passphrase.error.is_some(), "senha vazia tem de reclamar");

    digitar_senha(&mut app, "senha-boa-1", popup_senha);
    popup_senha(&mut app, KeyCode::Enter);
    assert_eq!(app.set_passphrase.step, 1, "tem de pedir a confirmação");
    assert!(app.set_passphrase.input.is_empty(), "o campo tem de vir limpo para a 2ª vez");

    digitar_senha(&mut app, "senha-DIFERENTE", popup_senha);
    popup_senha(&mut app, KeyCode::Enter);
    assert_eq!(app.set_passphrase.step, 0, "divergente volta ao começo");
    assert!(app.set_passphrase.error.is_some());
    assert!(app.set_passphrase.first_entry.is_empty(), "a primeira digitação não pode ficar guardada");
    assert_eq!(app.screen, Screen::SetRecoveryPassphrase, "não pode ter saído da tela");
    assert_eq!(
        crate::secrets::has_recovery_passphrase(&dir),
        tinha_senha,
        "nada podia ter sido gravado"
    );
}

/// O caminho que salva de verdade: define a senha, confere que ela destrava os segredos
/// e que a senha errada é recusada sem estragar nada.
#[test]
#[ignore]
fn senha_de_recuperacao_definida_destrava_os_segredos() {
    let Some(dir) = isolated_data_dir_or_skip("senha_de_recuperacao_destrava") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(vec![], &gs);
    app.screen = Screen::SetRecoveryPassphrase;

    digitar_senha(&mut app, "frase-de-recuperacao-123", popup_senha);
    popup_senha(&mut app, KeyCode::Enter);
    digitar_senha(&mut app, "frase-de-recuperacao-123", popup_senha);
    popup_senha(&mut app, KeyCode::Enter);

    assert_eq!(app.screen, Screen::Settings, "ao salvar tem de voltar para as Configurações");
    assert!(app.toast.is_some(), "o usuário tem de ver a confirmação");
    assert!(crate::secrets::has_recovery_passphrase(&dir), "secrets.key tem de ganhar o envelope da senha");

    // Agora a tela de destravar: senha errada primeiro.
    app.screen = Screen::UnlockSecrets;
    app.cursor_pos = 0;
    digitar_senha(&mut app, "chute-errado", popup_destravar);
    popup_destravar(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::UnlockSecrets, "senha errada não pode destravar");
    assert!(app.unlock_secrets.error.is_some());
    assert!(app.unlock_secrets.input.is_empty(), "o campo tem de ser limpo para a nova tentativa");
    assert!(crate::secrets::has_recovery_passphrase(&dir), "a tentativa errada não pode estragar o arquivo");

    // E a certa.
    digitar_senha(&mut app, "frase-de-recuperacao-123", popup_destravar);
    popup_destravar(&mut app, KeyCode::Enter);
    assert_ne!(app.screen, Screen::UnlockSecrets, "a senha certa tem de passar da tela");
    assert!(app.unlock_secrets.error.is_none());
}

/// Setting the passphrase changes the key. A process that starts later must still open the
/// secrets, with the saved key and with the passphrase.
#[test]
#[ignore]
fn secrets_survive_a_new_recovery_passphrase_and_a_restart() {
    let Some(dir) = isolated_data_dir_or_skip("secrets_survive_new_passphrase") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let mut gs = global_settings(&w.path().join("destino"));
    gs.encryption_key = "chave-de-backup".into();
    let mut app = app_salvo(vec![], &gs);
    // The process already uses the old key, as in a session that just loaded the config.
    assert_eq!(do_disco().global_settings.encryption_key, "chave-de-backup");

    app.screen = Screen::SetRecoveryPassphrase;
    for _ in 0..2 {
        digitar_senha(&mut app, "frase-nova-123", popup_senha);
        popup_senha(&mut app, KeyCode::Enter);
    }
    assert_eq!(app.screen, Screen::Settings);

    let mut restarted = crate::secrets::strip_for_write(&app.config);
    crate::secrets::inject(&mut restarted, &dir, &crate::secrets::DekCache::new());
    assert_eq!(restarted.global_settings.encryption_key, "chave-de-backup");

    let mut other_pc = crate::secrets::strip_for_write(&app.config);
    crate::secrets::unlock_with_passphrase(&mut other_pc, &dir, &crate::secrets::DekCache::new(), "frase-nova-123").unwrap();
    assert_eq!(other_pc.global_settings.encryption_key, "chave-de-backup");
}

/// Enter, Enter on a text field opens the editor and confirms it untouched: nothing changes.
#[test]
#[ignore]
fn opening_and_confirming_a_settings_field_changes_nothing() {
    let Some(dir) = isolated_data_dir_or_skip("settings_enter_enter") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let empty = global_settings(&w.path().join("destino"));
    let mut filled = empty.clone();
    filled.encryption_key = "uma-chave-com-mais-de-16-letras".into();
    filled.verify_interval_hours = 24;
    filled.notifications.webhook_url = "https://example.com/hook".into();
    filled.notifications.telegram_bot_token = "123456789:token-bem-longo".into();
    filled.notifications.telegram_chat_id = "987".into();

    let mut edited = 0;
    for base in [empty, filled] {
        for provider in [
            crate::models::NotificationProvider::Webhook,
            crate::models::NotificationProvider::Telegram,
        ] {
            let mut gs = base.clone();
            gs.notifications.provider = provider;
            let mut app = app_salvo(vec![], &gs);
            app.screen = Screen::Settings;
            let before = serde_json::to_string(&app.config.global_settings).unwrap();
            for field in 0..app.settings_field_count() {
                // Toggles act on the first Enter; only text fields open the editor.
                let mut probe = app_com(vec![], &gs);
                probe.settings.field = field;
                if !abre_editor(&probe.current_settings_field()) { continue; }
                app.settings.field = field;
                config_tecla(&mut app, KeyCode::Enter);
                assert!(app.settings.editing, "{:?}", app.current_settings_field());
                config_tecla(&mut app, KeyCode::Enter);
                edited += 1;
                assert_eq!(serde_json::to_string(&app.config.global_settings).unwrap(), before, "{:?}", app.current_settings_field());
            }
        }
    }
    assert!(edited > 30, "only {} fields were exercised", edited);
}

fn abre_editor(f: &crate::tui::app::state::SettingsField) -> bool {
    use crate::tui::app::state::SettingsField::*;
    matches!(f, Destination | Interval | Retention | MaxConcurrentBackups | Timezone | CloudFolderName | EncryptionKey
        | NotifWebhookUrl | NotifTelegramToken | NotifTelegramChatId | VerifyIntervalHours | SystemDataDir | IpcPort
        | GFSDaily | GFSWeekly | GFSMonthly)
}

#[test]
#[ignore]
fn remover_a_senha_de_recuperacao_pergunta_antes() {
    let Some(dir) = isolated_data_dir_or_skip("remover_senha_de_recuperacao") else { return };
    let _lock = config_lock();
    let _snap = ConfigSnapshot::take(&dir);
    let _db = db_lock();
    let w = workdir();
    let gs = global_settings(&w.path().join("destino"));
    let mut app = app_salvo(vec![], &gs);
    app.screen = Screen::SetRecoveryPassphrase;
    digitar_senha(&mut app, "senha-para-remover", popup_senha);
    popup_senha(&mut app, KeyCode::Enter);
    digitar_senha(&mut app, "senha-para-remover", popup_senha);
    popup_senha(&mut app, KeyCode::Enter);
    assert!(crate::secrets::has_recovery_passphrase(&dir));

    // Delete no campo das Configurações pede confirmação.
    app.screen = Screen::Settings;
    assert!(ir_ate_config(&mut app, crate::tui::app::state::SettingsField::RecoveryPassphrase));
    config_tecla(&mut app, KeyCode::Delete);
    assert_eq!(app.screen, Screen::ConfirmRemoveRecoveryPassphrase);

    crate::tui::screens::popups::handle_confirm_remove_recovery_passphrase_keys(&mut app, KeyCode::Char('n'));
    assert_eq!(app.screen, Screen::Settings);
    assert!(crate::secrets::has_recovery_passphrase(&dir), "'n' não pode remover a senha");

    app.screen = Screen::ConfirmRemoveRecoveryPassphrase;
    crate::tui::screens::popups::handle_confirm_remove_recovery_passphrase_keys(&mut app, KeyCode::Char('y'));
    assert_eq!(app.screen, Screen::Settings);
    assert!(!crate::secrets::has_recovery_passphrase(&dir), "confirmado, a senha tem de sair do secrets.key");
}
