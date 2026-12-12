//! KomarOS AI engine: backend abstraction, model manager, compute planning.
//!
//! Supported backends and how they are reached:
//! * Pithos CORE — managed child process + its OpenAI-compatible server;
//! * llama.cpp / vLLM / LocalAI / KoboldCpp — OpenAI-compatible HTTP;
//! * Ollama — native API for tags, pull, keep-alive and embeddings;
//! * Mock — deterministic, for tests and demos.

pub mod backend;
pub mod gguf;
pub mod manager;
pub mod mock;
pub mod ollama;
pub mod openai;
pub mod pithos;
pub mod registry;
pub mod scheduler;
pub mod types;

pub use backend::{backend_capabilities, AiBackend};
pub use manager::ModelManager;
pub use mock::{hash_embedding, MockBackend};
pub use ollama::OllamaBackend;
pub use openai::OpenAiBackend;
pub use pithos::PithosBackend;
pub use registry::BackendRegistry;
pub use scheduler::{plan, DevicePlan, ModelRequirement, Plan, PlannerPolicy};
pub use types::*;

use std::sync::Arc;

use komaros_core::config::{BackendConfig, Config};
use komaros_core::error::Result;
use komaros_core::paths::AppPaths;
use komaros_core::secrets::SecretStore;

/// Build the backend registry from configuration.
///
/// Behaviour worth knowing:
/// * disabled backends are not probed at all;
/// * API keys are read from the environment variable named in the config, then
///   from the encrypted secret store under `backend.<id>.key`;
/// * when nothing is configured, a mock backend is registered so the daemon
///   starts and the UI explains what to install instead of failing.
pub fn build_registry(
    config: &Config,
    paths: &AppPaths,
    secrets: &SecretStore,
) -> Result<BackendRegistry> {
    let registry = BackendRegistry::new();
    for backend in &config.ai.backends {
        if !backend.enabled {
            continue;
        }
        match build_backend(backend, config, paths, secrets) {
            Ok(b) => registry.register(b),
            Err(e) => tracing::warn!(id = %backend.id, error = %e, "cannot initialise backend"),
        }
    }
    let force_mock = std::env::var("KOMAROS_MOCK")
        .map(|v| v == "1")
        .unwrap_or(false);
    if force_mock || (registry.is_empty() && config.ai.allow_mock) {
        if registry.is_empty() {
            tracing::warn!(
                "no AI backend is enabled; registering the requested mock backend for tests/demos"
            );
        }
        registry.register(Arc::new(MockBackend::new("mock")));
    } else if registry.is_empty() {
        tracing::warn!(
            "no AI backend is enabled; chat requests will fail until a real backend is configured"
        );
    }
    Ok(registry)
}

fn build_backend(
    backend: &BackendConfig,
    config: &Config,
    paths: &AppPaths,
    secrets: &SecretStore,
) -> Result<Arc<dyn AiBackend>> {
    let kind = BackendKind::from_config_kind(&backend.kind);
    let key = api_key_for(backend, secrets);
    match kind {
        BackendKind::Ollama => Ok(Arc::new(OllamaBackend::new(
            backend.id.clone(),
            &backend.endpoint,
        )?)),
        BackendKind::Pithos => {
            let binary = if backend.binary.is_empty() {
                "lfm3-next".to_string()
            } else {
                backend.binary.clone()
            };
            let model = if backend.model_path.is_empty() {
                find_pithos_model(paths).unwrap_or_default()
            } else {
                backend.model_path.clone()
            };
            let threads = if config.hardware.cpu_threads == 0 {
                std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
                    .min(16)
            } else {
                config.hardware.cpu_threads.min(16)
            };
            let b = PithosBackend::new(backend.id.clone(), &backend.endpoint, binary, model, key)?
                .with_workers(threads, config.ai.context_tokens)
                .with_log_file(paths.logs_dir.join("pithos.log"));
            Ok(Arc::new(b))
        }
        BackendKind::OpenAi | BackendKind::Mock => {
            if kind == BackendKind::Mock {
                Ok(Arc::new(MockBackend::new(backend.id.clone())))
            } else {
                Ok(Arc::new(OpenAiBackend::new(
                    backend.id.clone(),
                    &backend.endpoint,
                    key,
                    BackendKind::OpenAi,
                )?))
            }
        }
    }
}

fn api_key_for(backend: &BackendConfig, secrets: &SecretStore) -> Option<String> {
    if !backend.api_key_env.is_empty() {
        if let Ok(v) = std::env::var(&backend.api_key_env) {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    secrets.get(&format!("backend.{}.key", backend.id))
}

/// Look for a Pithos-compatible GGUF when the config does not name one.
fn find_pithos_model(paths: &AppPaths) -> Option<String> {
    ModelManager::new(&paths.models_dir)
        .scan()
        .ok()?
        .into_iter()
        .find(|m| {
            let name = m.info.name.to_ascii_lowercase();
            name.contains("lfm3") || name.contains("lfm-3") || name.contains("pithos")
        })
        .map(|m| m.info.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_always_has_something_to_serve() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        paths.ensure().unwrap();
        let secrets = SecretStore::open(&paths.home).unwrap();
        let mut cfg = Config::default();
        for b in &mut cfg.ai.backends {
            b.enabled = false;
        }
        cfg.ai.allow_mock = true;
        let reg = build_registry(&cfg, &paths, &secrets).unwrap();
        assert_eq!(reg.ids(), vec!["mock".to_string()]);
    }

    #[test]
    fn disabled_backends_do_not_register_a_fake_model() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        paths.ensure().unwrap();
        let secrets = SecretStore::open(&paths.home).unwrap();
        let mut cfg = Config::default();
        for b in &mut cfg.ai.backends {
            b.enabled = false;
        }
        let reg = build_registry(&cfg, &paths, &secrets).unwrap();
        assert!(
            reg.is_empty(),
            "a disabled configuration must not answer with mock text"
        );
    }

    #[test]
    fn enabled_ollama_is_registered() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        paths.ensure().unwrap();
        let secrets = SecretStore::open(&paths.home).unwrap();
        let cfg = Config::default();
        let reg = build_registry(&cfg, &paths, &secrets).unwrap();
        assert!(reg.get("ollama").is_some());
    }

    #[test]
    fn api_key_prefers_environment() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = SecretStore::open(dir.path()).unwrap();
        secrets.set("backend.vllm.key", "from-store").unwrap();
        let backend = BackendConfig {
            id: "vllm".into(),
            kind: "openai".into(),
            enabled: true,
            endpoint: "http://127.0.0.1:1".into(),
            binary: String::new(),
            model_path: String::new(),
            api_key_env: "KOMAROS_TEST_VLLM_KEY".into(),
            extra_args: vec![],
        };
        // Not set: falls through to the secret store.
        std::env::remove_var("KOMAROS_TEST_VLLM_KEY");
        assert_eq!(
            api_key_for(&backend, &secrets).as_deref(),
            Some("from-store")
        );
        std::env::set_var("KOMAROS_TEST_VLLM_KEY", "from-env");
        assert_eq!(api_key_for(&backend, &secrets).as_deref(), Some("from-env"));
        std::env::remove_var("KOMAROS_TEST_VLLM_KEY");
    }
}
