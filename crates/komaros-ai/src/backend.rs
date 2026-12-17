use async_trait::async_trait;
use futures_util::stream::BoxStream;
use komaros_core::error::Result;

use crate::types::{
    BackendKind, BackendStatus, ChatMessage, ChatRequest, ChatResponse, ModelInfo, PullProgress,
    StreamChunk,
};

/// The contract every inference backend implements. Optional capabilities
/// return `Unsupported` instead of pretending to work.
#[async_trait]
pub trait AiBackend: Send + Sync {
    fn id(&self) -> &str;
    fn kind(&self) -> BackendKind;

    /// Whether the backend is reachable right now.
    async fn status(&self) -> BackendStatus;

    /// Models the backend can serve. For OpenAI-compatible servers this is
    /// `GET /v1/models`; for Pithos it is the single configured GGUF.
    async fn list_models(&self) -> Result<Vec<ModelInfo>>;

    /// Load a model into memory (or start the managed process that serves it).
    async fn load(&self, model: &str) -> Result<()>;

    /// Unload the model and free memory.
    async fn unload(&self, model: &str) -> Result<()>;

    async fn generate(&self, request: ChatRequest) -> Result<ChatResponse>;

    /// Streaming variant. Dropping the returned stream must stop generation;
    /// the HTTP client is dropped with it.
    async fn stream(&self, request: ChatRequest)
        -> Result<BoxStream<'static, Result<StreamChunk>>>;

    async fn embeddings(&self, _model: &str, _input: &[String]) -> Result<Vec<Vec<f32>>> {
        Err(komaros_core::KomarError::Unsupported(format!(
            "backend {} has no embedding endpoint",
            self.id()
        )))
    }

    /// Count tokens with the model's real tokenizer when the backend exposes
    /// one (llama.cpp `/tokenize`). `None` means the caller must use an
    /// estimate instead of pretending to know the exact count.
    async fn tokenize_text(&self, _model: &str, _text: &str) -> Option<u32> {
        None
    }

    /// Count the exact rendered chat prompt using the backend's chat template
    /// (llama.cpp `/apply-template` + `/tokenize`).
    async fn count_prompt_tokens(&self, _model: &str, _messages: &[ChatMessage]) -> Option<u32> {
        None
    }

    /// Pull a model from the backend's own registry. Only Ollama implements it.
    async fn pull(&self, model: &str) -> Result<BoxStream<'static, Result<PullProgress>>> {
        Err(komaros_core::KomarError::Unsupported(format!(
            "backend {} cannot pull {model}",
            self.id()
        )))
    }

    /// Delete a model from the backend's store. Only Ollama implements it.
    async fn delete_model(&self, model: &str) -> Result<()> {
        Err(komaros_core::KomarError::Unsupported(format!(
            "backend {} cannot delete {model}",
            self.id()
        )))
    }

    /// Long-lived process handle, when the backend is managed by KomarOS.
    fn pid(&self) -> Option<u32> {
        None
    }

    /// Stop the managed process, if any. Used by Power Manager at CRITICAL.
    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }
}

/// Capabilities a backend is known to support regardless of model. Used for
/// the capability matrix shown in the UI.
pub fn backend_capabilities(kind: BackendKind) -> Vec<String> {
    match kind {
        BackendKind::Pithos => vec!["text".into(), "openai_api".into(), "cpu_avx2".into()],
        BackendKind::Ollama => vec![
            "text".into(),
            "vision".into(),
            "tools".into(),
            "embeddings".into(),
            "pull".into(),
        ],
        BackendKind::OpenAi => vec![
            "text".into(),
            "vision".into(),
            "tools".into(),
            "embeddings".into(),
        ],
        BackendKind::Mock => vec!["text".into(), "tools".into(), "embeddings".into()],
    }
}
