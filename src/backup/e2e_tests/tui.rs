//! A tela de restauração dirigida pelas teclas de verdade: `handle_restore_keys` é o
//! mesmo código que o laço da TUI chama a cada tecla.
//!
//! Isto automatiza o que antes só tinha sido feito à mão: backup real → navegar pela
//! tela → confirmar → conferir os arquivos restaurados byte a byte.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::models::{BackupFormat, BackupMode};
use crate::tui::app::state::{RestoreField, Screen};
use crate::tui::app::App;
use crate::tui::screens::restore::handle_restore_keys;

fn tecla(app: &mut App, code: KeyCode) {
    handle_restore_keys(app, KeyEvent::new(code, KeyModifiers::NONE), 0);
}

fn digitar(app: &mut App, texto: &str) {
    for c in texto.chars() {
        tecla(app, KeyCode::Char(c));
    }
}

/// Monta o App com um job só, já na tela de restauração.
fn app_na_restauracao(job: &crate::models::JobConfig, gs: &crate::models::GlobalSettings) -> App {
    let config = crate::models::AppConfig {
        global_settings: gs.clone(),
        cloud_profiles: vec![],
        jobs: vec![job.clone()],
        secrets_needs_unlock: false,
    };
    let mut app = App::new(config);
    app.init_restore(0);
    app.screen = Screen::Restore(0);
    app
}

/// Vai até o campo pedido do mesmo jeito que o usuário iria: sobe tudo e depois desce.
fn ir_ate(app: &mut App, alvo: RestoreField) {
    for _ in 0..=app.restore_field_count() {
        tecla(app, KeyCode::Up);
    }
    for _ in 0..=app.restore_field_count() {
        if app.current_restore_field() == alvo {
            return;
        }
        tecla(app, KeyCode::Down);
    }
    panic!("campo {:?} não foi alcançado com as setas", alvo);
}

/// Onde os arquivos restaurados ficam: um snapshot em pasta cria uma subpasta com o nome
/// do snapshot dentro do destino; Zip e Dedup extraem direto nele.
fn raiz_restaurada(saida: &std::path::Path, snapshot: &crate::backup::RestoreSnapshot) -> std::path::PathBuf {
    let aninhada = saida.join(&snapshot.display_name);
    if aninhada.is_dir() { aninhada } else { saida.to_path_buf() }
}

/// Apaga o que está no campo em edição.
fn limpar(app: &mut App) {
    for _ in 0..app.restore.input.chars().count() {
        tecla(app, KeyCode::Backspace);
    }
}

/// Confirma e espera a thread de restauração terminar.
fn confirmar_e_esperar(app: &mut App) -> Result<Option<u64>, String> {
    ir_ate(app, RestoreField::Confirm);
    tecla(app, KeyCode::Enter);
    assert!(app.restore.running, "a tela deveria entrar em 'restaurando...'");
    let done = app
        .restore_done_rx
        .recv_timeout(Duration::from_secs(120))
        .expect("a restauração não terminou em 2 min");
    app.restore.running = false;
    done.result
}

#[tokio::test(flavor = "multi_thread")]
async fn tui_restaura_um_backup_inteiro_pelas_teclas() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("TuiFull", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");

    let mut app = app_na_restauracao(&j, &gs);
    assert_eq!(app.restore.snapshots.len(), 1, "a tela tem de achar o snapshot");
    // O campo de destino vem pré-preenchido com a origem; o usuário troca.
    assert_eq!(app.restore.dest, j.source_path);

    let saida = w.path().join("restaurado-pela-tui");
    ir_ate(&mut app, RestoreField::RestorePath);
    tecla(&mut app, KeyCode::Enter); // entra em edição
    assert!(app.restore.editing);
    limpar(&mut app);
    digitar(&mut app, &saida.to_string_lossy());
    tecla(&mut app, KeyCode::Enter); // aplica
    assert!(!app.restore.editing);
    assert_eq!(app.restore.dest, saida.to_string_lossy());

    confirmar_e_esperar(&mut app).expect("restauração deveria ter dado certo");

    let raiz = raiz_restaurada(&saida, &app.restore.snapshots[0]);
    let restaurado = tree_hashes(&raiz);
    assert!(!restaurado.is_empty(), "nada foi restaurado em {:?}", saida);
    assert_eq!(restaurado, tree_hashes(&src), "a árvore restaurada tem de bater byte a byte");
}

#[tokio::test(flavor = "multi_thread")]
async fn as_setas_escolhem_qual_snapshot_restaurar() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("TuiSnaps", &src, &dest, BackupMode::Full, BackupFormat::Folder);
    let _c = CatalogGuard(j.job_id.clone());

    std::fs::write(src.join("a.txt"), b"versao ANTIGA\n").unwrap();
    run(&j, &gs).await.ok();
    let antiga = tree_hashes(&src);
    next_second().await;
    std::fs::write(src.join("a.txt"), b"versao NOVA, com outro tamanho\n").unwrap();
    run(&j, &gs).await.ok();
    let nova = tree_hashes(&src);
    assert_ne!(antiga, nova);

    let mut app = app_na_restauracao(&j, &gs);
    assert_eq!(app.restore.snapshots.len(), 2);
    assert_eq!(app.restore.selected_snapshot, 0, "começa no mais recente");

    // ← no primeiro item não anda; → vai para o mais antigo; → de novo não passa do fim.
    tecla(&mut app, KeyCode::Left);
    assert_eq!(app.restore.selected_snapshot, 0);
    tecla(&mut app, KeyCode::Right);
    assert_eq!(app.restore.selected_snapshot, 1);
    tecla(&mut app, KeyCode::Right);
    assert_eq!(app.restore.selected_snapshot, 1, "não pode passar do último");

    let saida = w.path().join("saida-antiga");
    app.restore.dest = saida.to_string_lossy().to_string();
    let escolhido = app.restore.snapshots[1].clone();
    confirmar_e_esperar(&mut app).expect("restauração deveria ter dado certo");

    assert_eq!(
        tree_hashes(&raiz_restaurada(&saida, &escolhido)),
        antiga,
        "a seta escolheu o snapshot antigo, então é o conteúdo antigo que tem de voltar"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restauracao_com_senha_digitada_na_tela() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("TuiCripto", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.use_global_encryption = false;
    j.encryption_key = "senha-da-tela-42".to_string();
    let _c = CatalogGuard(j.job_id.clone());
    assert_eq!(run(&j, &gs).await.ok().status, "SUCCESS");

    let mut app = app_na_restauracao(&j, &gs);
    // Snapshot de blocos: o campo de senha tem de aparecer.
    assert!(
        app.visible_restore_fields().contains(&RestoreField::Password),
        "backup deduplicado precisa do campo de senha na tela"
    );
    // init_restore pré-preenche com a chave do job (que não usa a global).
    assert_eq!(app.restore.password, "senha-da-tela-42");

    // Apaga e digita de novo, como quem confere a senha.
    ir_ate(&mut app, RestoreField::Password);
    tecla(&mut app, KeyCode::Enter);
    limpar(&mut app);
    digitar(&mut app, "senha-da-tela-42");
    tecla(&mut app, KeyCode::Enter);
    assert_eq!(app.restore.password, "senha-da-tela-42");

    let saida = w.path().join("saida-cripto");
    app.restore.dest = saida.to_string_lossy().to_string();
    confirmar_e_esperar(&mut app).expect("restauração com a senha certa deveria funcionar");
    assert_eq!(tree_hashes(&saida), tree_hashes(&src));
}

#[tokio::test(flavor = "multi_thread")]
async fn senha_errada_falha_em_vez_de_entregar_lixo() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let mut j = job("TuiSenhaErrada", &src, &dest, BackupMode::DeduplicatedBlock, BackupFormat::Folder);
    j.use_global_encryption = false;
    j.encryption_key = "a-senha-certa".to_string();
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();

    let mut app = app_na_restauracao(&j, &gs);
    let saida = w.path().join("saida-errada");
    app.restore.dest = saida.to_string_lossy().to_string();
    app.restore.password = "a-senha-ERRADA".to_string();

    let r = confirmar_e_esperar(&mut app);

    assert!(r.is_err(), "senha errada não pode terminar em sucesso");
    assert_ne!(
        tree_hashes(&saida),
        tree_hashes(&src),
        "não pode entregar a árvore como se tivesse dado certo"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn campo_de_senha_nao_aparece_para_backup_sem_criptografia() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest); // sem chave global
    let j = job("TuiSemSenha", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();

    let app = app_na_restauracao(&j, &gs);

    assert_eq!(
        app.visible_restore_fields(),
        vec![RestoreField::SnapshotSelection, RestoreField::RestorePath, RestoreField::Confirm]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_volta_ao_painel_e_as_setas_respeitam_as_bordas() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("TuiNav", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();

    let mut app = app_na_restauracao(&j, &gs);
    let ultimo = app.restore_field_count() - 1;

    tecla(&mut app, KeyCode::Up);
    assert_eq!(app.restore.field, 0, "não pode subir além do primeiro campo");
    for _ in 0..10 {
        tecla(&mut app, KeyCode::Down);
    }
    assert_eq!(app.restore.field, ultimo, "não pode descer além do último campo");

    // Esc em edição só sai da edição, sem descartar a tela nem aplicar o texto.
    ir_ate(&mut app, RestoreField::RestorePath);
    let antes = app.restore.dest.clone();
    tecla(&mut app, KeyCode::Enter);
    digitar(&mut app, "lixo");
    tecla(&mut app, KeyCode::Esc);
    assert!(!app.restore.editing);
    assert_eq!(app.restore.dest, antes, "Esc não pode aplicar o que foi digitado");
    assert!(matches!(app.screen, Screen::Restore(_)), "Esc na edição não sai da tela");

    tecla(&mut app, KeyCode::Esc);
    assert!(matches!(app.screen, Screen::Dashboard), "Esc fora da edição volta ao painel");
}

#[tokio::test(flavor = "multi_thread")]
async fn nao_dispara_uma_segunda_restauracao_por_cima_da_primeira() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino");
    let gs = global_settings(&dest);
    let j = job("TuiDuplo", &src, &dest, BackupMode::Full, BackupFormat::Zip);
    let _c = CatalogGuard(j.job_id.clone());
    run(&j, &gs).await.ok();

    let mut app = app_na_restauracao(&j, &gs);
    app.restore.dest = w.path().join("saida-dupla").to_string_lossy().to_string();
    ir_ate(&mut app, RestoreField::Confirm);

    tecla(&mut app, KeyCode::Enter);
    assert!(app.restore.running);
    // Segundo Enter enquanto roda: não pode nascer outra thread gravando no mesmo lugar.
    tecla(&mut app, KeyCode::Enter);

    app.restore_done_rx.recv_timeout(Duration::from_secs(120)).expect("a primeira tinha de terminar");
    assert!(
        app.restore_done_rx.recv_timeout(Duration::from_millis(500)).is_err(),
        "só uma restauração podia ter rodado"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tela_sem_snapshot_nao_faz_nada_ao_confirmar() {
    let _db = db_lock();
    let w = workdir();
    let src = make_source(w.path());
    let dest = w.path().join("destino-vazio");
    std::fs::create_dir_all(&dest).unwrap();
    let gs = global_settings(&dest);
    let j = job("TuiVazio", &src, &dest, BackupMode::Full, BackupFormat::Zip);

    let mut app = app_na_restauracao(&j, &gs);
    assert!(app.restore.snapshots.is_empty());

    ir_ate(&mut app, RestoreField::Confirm);
    tecla(&mut app, KeyCode::Enter);

    assert!(!app.restore.running, "sem snapshot não há o que restaurar");
}
