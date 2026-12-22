use super::App;
use super::state::RestoreField;
use crate::backup::restore::SnapshotKind;

/// Resultado de uma restauração que rodou fora da thread de desenho.
///
/// H: `execute_restore` e `restore_selected_files` são síncronos e eram chamados direto
/// de dentro do laço de desenho. Durante uma restauração grande a TUI não redesenhava
/// nem lia teclado — parecia travada — e o aviso "restaurando..." do dicionário nunca
/// chegava a aparecer, porque nenhum quadro era desenhado enquanto ele estava ligado.
pub struct RestoreDone {
    pub snapshot_name: String,
    /// `true` quando veio do navegador de arquivos (restauração de itens escolhidos).
    pub selective: bool,
    /// `Ok(Some(bytes))` na restauração seletiva, `Ok(None)` na restauração inteira.
    pub result: Result<Option<u64>, String>,
}

impl App {
    /// Dispara uma restauração numa thread separada. As mensagens de progresso chegam por
    /// `restore_log_rx` e o resultado final por `restore_done_rx`, drenados a cada quadro.
    pub fn spawn_restore<F>(&mut self, snapshot_name: String, selective: bool, work: F)
    where
        F: FnOnce(&tokio::sync::mpsc::UnboundedSender<String>) -> Result<Option<u64>, String>
            + Send
            + 'static,
    {
        self.restore.running = true;
        let log_tx = self.restore_log_tx.clone();
        let done_tx = self.restore_done_tx.clone();
        std::thread::spawn(move || {
            let result = work(&log_tx);
            let _ = done_tx.send(RestoreDone { snapshot_name, selective, result });
        });
    }

    /// Inicializa o estado de restauração para um job específico.
    /// Descobre snapshots disponíveis e configura os campos padrão.
    pub fn init_restore(&mut self, job_index: usize) {
        let Some(job) = self.config.jobs.get(job_index) else { return };
        let base_dest = if job.use_global_destination {
            &self.config.global_settings.destination
        } else {
            &job.destination_path
        };

        self.restore.snapshots = crate::backup::restore::discover_snapshots(
            std::path::Path::new(base_dest),
            &job.name,
        );
        self.restore.fulls = (job.backup_mode == crate::models::BackupMode::IncrementalFile).then(|| {
            let target = crate::backup::job_target(job, &self.config.global_settings, &self.config.cloud_profiles);
            crate::backup::FileCatalog::load(&job.job_id, &target).unwrap_or_default().fulls
        });
        self.restore.selected_snapshot = 0;
        self.restore.field = 0;
        self.restore.dest = job.source_path.clone();
        // H: pré-preencher com a chave própria do job (se houver) em vez de deixar
        // sempre em branco — sem isso, a restauração/verificação de um job com senha
        // diferente da global exigia que o usuário soubesse e digitasse essa senha de
        // memória. Continua editável; se ficar vazio, cai para a chave global (mesma
        // prioridade usada em execute_backup).
        // Com "usar chave global" a chave própria (antiga) não é a usada no backup; deixa em
        // branco para cair na global.
        self.restore.password = if job.use_global_encryption { String::new() } else { job.encryption_key.clone() };
        self.restore.is_compressed = crate::backup::utils::resolve_dedup_compression(
            job.use_global_compression,
            job.enable_compression,
            self.config.global_settings.enable_compression,
        );
        self.restore.editing = false;
        self.restore.running = false;
        
        self.browser.snapshot = None;
        self.browser.entries.clear();
        self.browser.path.clear();
        self.browser.selected.clear();
    }

    /// The backups that restoring the selected one needs, newest first.
    pub fn selected_restore_set(&self) -> Vec<crate::backup::RestoreSnapshot> {
        let (snapshots, selected) = (&self.restore.snapshots, self.restore.selected_snapshot);
        match &self.restore.fulls {
            Some(fulls) => crate::backup::restore_set(snapshots, selected, fulls),
            None => snapshots.get(selected).cloned().into_iter().collect(),
        }
    }

    pub fn visible_restore_fields(&self) -> Vec<RestoreField> {
        let mut fields = vec![
            RestoreField::SnapshotSelection,
            RestoreField::RestorePath,
        ];

        // Mostrar campo de senha se há criptografia configurada ou se o snapshot é de blocos
        let needs_password = !self.config.global_settings.encryption_key.is_empty()
            || self.restore.snapshots.get(self.restore.selected_snapshot)
                .is_some_and(|s| s.kind == SnapshotKind::DeduplicatedBlock);

        if needs_password {
            fields.push(RestoreField::Password);
        }

        fields.push(RestoreField::Confirm);
        fields
    }

    pub fn restore_field_count(&self) -> usize {
        self.visible_restore_fields().len()
    }

    pub fn current_restore_field(&self) -> RestoreField {
        let fields = self.visible_restore_fields();
        fields[self.restore.field.min(fields.len().saturating_sub(1))].clone()
    }
}
