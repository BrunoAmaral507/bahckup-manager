//! Cache em processo da DEK resolvida. Argon2 é lento de propósito (~100ms+), então não
//! dá pra rederivar a cada `load()`/`save()`; e a senha de recuperação nunca fica salva em
//! lugar nenhum, então não tem como rederivar fora do momento em que o usuário digita.
//! Se a DEK em cache falhar ao decriptar (ex: outro processo rotacionou a senha enquanto
//! este processo já estava de pé), quem chama `invalidate()` e tenta resolver de novo.

use std::sync::RwLock;

pub struct DekCache {
    dek: RwLock<Option<[u8; 32]>>,
}

impl DekCache {
    pub fn new() -> Self {
        DekCache { dek: RwLock::new(None) }
    }

    pub fn get(&self) -> Option<[u8; 32]> {
        *self.dek.read().unwrap()
    }

    pub fn set(&self, dek: [u8; 32]) {
        *self.dek.write().unwrap() = Some(dek);
    }

    pub fn invalidate(&self) {
        *self.dek.write().unwrap() = None;
    }
}

impl Default for DekCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_starts_empty() {
        let cache = DekCache::new();
        assert!(cache.get().is_none());
    }

    #[test]
    fn cache_set_and_get_roundtrip() {
        let cache = DekCache::new();
        let dek = [42u8; 32];
        cache.set(dek);
        assert_eq!(cache.get(), Some(dek));
    }

    #[test]
    fn cache_invalidate_clears_value() {
        let cache = DekCache::new();
        cache.set([1u8; 32]);
        cache.invalidate();
        assert!(cache.get().is_none());
    }
}
