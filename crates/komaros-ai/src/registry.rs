use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use komaros_core::error::{KomarError, Result};

use crate::types::{BackendStatus, ModelInfo};

/// Holds every configured backend and the last observed status.
#[derive(Default)]
pub struct BackendRegistry {
    backends: RwLock<HashMap<String, Arc<dyn crate::backend::AiBackend>>>,
    order: RwLock<Vec<String>>,
    status: RwLock<HashMap<String, BackendStatus>>,
}

impl BackendRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, backend: Arc<dyn crate::backend::AiBackend>) {
        let id = backend.id().to_string();
        {
            let mut map = self.backends.write().unwrap_or_else(|e| e.into_inner());
            map.insert(id.clone(), backend);
        }
        let mut order = self.order.write().unwrap_or_else(|e| e.into_inner());
        if !order.contains(&id) {
            order.push(id);
        }
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn crate::backend::AiBackend>> {
        self.backends
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    pub fn ids(&self) -> Vec<String> {
        self.order.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn list(&self) -> Vec<Arc<dyn crate::backend::AiBackend>> {
        let ids = self.ids();
        let map = self.backends.read().unwrap_or_else(|e| e.into_inner());
        ids.iter().filter_map(|id| map.get(id).cloned()).collect()
    }

    pub fn len(&self) -> usize {
        self.ids().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Probe every backend concurrently and cache the result.
    pub async fn refresh(&self) -> Vec<BackendStatus> {
        let backends = self.list();
        let mut statuses = Vec::with_capacity(backends.len());
        for b in backends {
            statuses.push(b.status().await);
        }
        {
            let mut cache = self.status.write().unwrap_or_else(|e| e.into_inner());
            for s in &statuses {
                cache.insert(s.id.clone(), s.clone());
            }
        }
        statuses
    }

    pub fn cached_status(&self, id: &str) -> Option<BackendStatus> {
        self.status
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    pub fn cached_statuses(&self) -> Vec<BackendStatus> {
        let ids = self.ids();
        let cache = self.status.read().unwrap_or_else(|e| e.into_inner());
        ids.iter().filter_map(|id| cache.get(id).cloned()).collect()
    }

    /// Models from every backend, ignoring failures so one dead backend cannot
    /// hide the others.
    pub async fn all_models(&self) -> Vec<ModelInfo> {
        let mut out = vec![];
        for b in self.list() {
            match b.list_models().await {
                Ok(mut models) => {
                    for m in &mut models {
                        if m.backend.is_empty() {
                            m.backend = b.id().to_string();
                        }
                    }
                    out.extend(models);
                }
                Err(e) => tracing::debug!(backend = b.id(), error = %e, "model list unavailable"),
            }
        }
        out
    }

    /// Resolve a model reference. Accepts `backend/model` and `backend:model`,
    /// otherwise returns the preferred backend when it exists, else the first.
    pub fn pick(
        &self,
        preferred: Option<&str>,
        model: &str,
    ) -> Result<Arc<dyn crate::backend::AiBackend>> {
        if let Some((prefix, _)) = model.split_once('/').or_else(|| model.split_once(':')) {
            if let Some(b) = self.get(prefix) {
                return Ok(b);
            }
        }
        if let Some(id) = preferred {
            if let Some(b) = self.get(id) {
                return Ok(b);
            }
        }
        self.list()
            .into_iter()
            .next()
            .ok_or_else(|| KomarError::Backend("no AI backend is configured or reachable".into()))
    }

    /// Strip the `backend/` or `backend:` prefix used to target a backend.
    pub fn strip_prefix(&self, model: &str) -> String {
        if let Some((prefix, rest)) = model.split_once('/').or_else(|| model.split_once(':')) {
            if self.get(prefix).is_some() {
                return rest.to_string();
            }
        }
        model.to_string()
    }

    pub async fn unload_all(&self) -> usize {
        let mut count = 0;
        for b in self.list() {
            if b.shutdown().await.is_ok() {
                count += 1;
            }
        }
        count
    }
}

/// Helper used by the registry when no backend is configured.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockBackend;

    #[tokio::test]
    async fn registers_and_probes() {
        let reg = BackendRegistry::new();
        reg.register(Arc::new(MockBackend::new("mock")));
        assert_eq!(reg.len(), 1);
        let statuses = reg.refresh().await;
        assert_eq!(statuses.len(), 1);
        assert!(statuses[0].available);
        assert_eq!(reg.all_models().await.len(), 2);
    }

    #[tokio::test]
    async fn picks_by_prefix_and_preference() {
        let reg = BackendRegistry::new();
        reg.register(Arc::new(MockBackend::new("mock")));
        reg.register(Arc::new(MockBackend::new("mock2")));
        assert_eq!(reg.pick(None, "mock2/mock-small").unwrap().id(), "mock2");
        assert_eq!(reg.pick(Some("mock"), "x").unwrap().id(), "mock");
        assert_eq!(reg.strip_prefix("mock/mock-small"), "mock-small");
        assert_eq!(reg.strip_prefix("plain-model"), "plain-model");
    }

    #[tokio::test]
    async fn empty_registry_is_an_error() {
        let reg = BackendRegistry::new();
        assert!(reg.pick(None, "m").is_err());
        assert!(reg.all_models().await.is_empty());
    }
}
