//! Quais blocos já foram enviados para a nuvem, para não subir o mesmo bloco duas vezes.
//!
//! O índice é separado **por destino remoto** (ver `utils::cloud_scope_key`). Antes era
//! uma lista única por pasta de destino, sem registrar para qual nuvem: trocar o perfil
//! (ex: S3 → Google Drive) ou só renomear a pasta remota fazia todos os blocos contarem
//! como "já enviados", e o backup novo subia apenas o manifesto — a nuvem nova ficava sem
//! dado nenhum e a restauração era impossível.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct CloudIndex {
    /// Chave = `utils::cloud_scope_key(perfil, pasta)`.
    #[serde(default)]
    by_scope: HashMap<String, HashSet<String>>,
}

impl CloudIndex {
    pub fn get_index_path(base_dest: &Path) -> PathBuf {
        base_dest.join("cloud_index.json")
    }

    /// Índices gravados antes do escopo (`{"uploaded_blocks": [...]}`) são ignorados: não
    /// há como saber a que nuvem pertenciam, e reenviar é a única opção segura.
    pub fn load(base_dest: &Path) -> Self {
        let path = Self::get_index_path(base_dest);
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                if let Ok(index) = serde_json::from_str(&content) {
                    return index;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self, base_dest: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let path = Self::get_index_path(base_dest);
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    pub fn has_block(&self, scope: &str, hash: &str) -> bool {
        self.by_scope.get(scope).is_some_and(|s| s.contains(hash))
    }

    pub fn add_block(&mut self, scope: &str, hash: String) {
        self.by_scope.entry(scope.to_string()).or_default().insert(hash);
    }

    pub fn remove_block(&mut self, scope: &str, hash: &str) {
        if let Some(set) = self.by_scope.get_mut(scope) {
            set.remove(hash);
        }
    }

    pub fn get_uploaded_blocks(&self, scope: &str) -> Vec<String> {
        self.by_scope
            .get(scope)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }
}

// Wrapper thread-safe para compartilhar durante o backup
#[derive(Clone)]
pub struct SharedCloudIndex {
    inner: Arc<Mutex<CloudIndex>>,
    base_dest: PathBuf,
    scope: String,
}

impl SharedCloudIndex {
    pub fn new(base_dest: &Path, scope: &str) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CloudIndex::load(base_dest))),
            base_dest: base_dest.to_path_buf(),
            scope: scope.to_string(),
        }
    }

    /// Forgets the blocks that are not in `remote`: the account may have been changed or the
    /// folder emptied since the index was written.
    pub fn keep_only(&self, remote: &HashSet<String>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = guard.by_scope.get_mut(&self.scope) {
            known.retain(|hash| remote.contains(hash));
        }
    }

    pub fn has_block(&self, hash: &str) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.has_block(&self.scope, hash)
    }

    pub fn add_block(&self, hash: String) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.add_block(&self.scope, hash);
    }

    /// Relê o arquivo antes de gravar: outro job pode ter registrado blocos de outro
    /// escopo enquanto este backup rodava, e sobrescrever cegamente perderia esse registro.
    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut on_disk = CloudIndex::load(&self.base_dest);
        for hash in guard.get_uploaded_blocks(&self.scope) {
            on_disk.add_block(&self.scope, hash);
        }
        on_disk.save(&self.base_dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_of_one_cloud_are_not_seen_as_uploaded_by_another() {
        let temp = tempfile::tempdir().unwrap();
        let s3 = "S3||meu-bucket||0|BahckupManager";
        let drive = "Google Drive||||0|BahckupManager";

        let idx = SharedCloudIndex::new(temp.path(), s3);
        idx.add_block("hash_a".to_string());
        idx.save().unwrap();

        let outro = SharedCloudIndex::new(temp.path(), drive);
        assert!(!outro.has_block("hash_a"), "trocar de nuvem nao pode pular o envio do bloco");

        let mesmo = SharedCloudIndex::new(temp.path(), s3);
        assert!(mesmo.has_block("hash_a"), "a mesma nuvem deve continuar pulando o bloco ja enviado");
    }

    #[test]
    fn saving_one_scope_keeps_the_other_scopes_on_disk() {
        let temp = tempfile::tempdir().unwrap();
        let a = SharedCloudIndex::new(temp.path(), "escopo-a");
        a.add_block("h1".to_string());
        a.save().unwrap();

        let b = SharedCloudIndex::new(temp.path(), "escopo-b");
        b.add_block("h2".to_string());
        b.save().unwrap();

        let disk = CloudIndex::load(temp.path());
        assert!(disk.has_block("escopo-a", "h1"), "gravar o escopo b nao pode apagar o a");
        assert!(disk.has_block("escopo-b", "h2"));
    }

    #[test]
    fn legacy_index_without_scope_is_ignored_instead_of_misapplied() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            CloudIndex::get_index_path(temp.path()),
            r#"{"uploaded_blocks":["hash_antigo"]}"#,
        )
        .unwrap();

        let idx = CloudIndex::load(temp.path());
        assert!(!idx.has_block("qualquer-escopo", "hash_antigo"));
    }

    #[test]
    fn remove_block_only_affects_its_own_scope() {
        let mut idx = CloudIndex::default();
        idx.add_block("a", "h".to_string());
        idx.add_block("b", "h".to_string());

        idx.remove_block("a", "h");

        assert!(!idx.has_block("a", "h"));
        assert!(idx.has_block("b", "h"), "o GC de uma nuvem nao pode esquecer o bloco da outra");
    }
}
