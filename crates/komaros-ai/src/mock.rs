use std::time::Instant;

use async_stream::stream;
use async_trait::async_trait;
use komaros_core::error::Result;
use komaros_core::ids::new_id;
use sha2::{Digest, Sha256};

use crate::backend::{backend_capabilities, AiBackend};
use crate::types::{
    BackendKind, BackendStatus, ChatRequest, ChatResponse, ModelInfo, StreamChunk, ToolCall, Usage,
};

/// Deterministic offline backend.
///
/// It exists for three real purposes:
/// 1. the test suite can exercise chat, streaming, tools, embeddings and agents
///    without a multi-gigabyte model;
/// 2. `komaros doctor --mock` can verify the whole stack on a fresh machine;
/// 3. `KOMAROS_MOCK=1` gives a usable demo of the UI before any model is
///    installed.
///
/// It never pretends to be an LLM: replies are labelled `[mock]`.
pub struct MockBackend {
    id: String,
    models: Vec<String>,
}

impl MockBackend {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            models: vec!["mock-small".into(), "mock-reasoner".into()],
        }
    }

    pub fn with_models(mut self, models: Vec<String>) -> Self {
        self.models = models;
        self
    }

    fn answer_for(request: &ChatRequest) -> (String, String, Vec<ToolCall>) {
        let last_user = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.clone())
            .unwrap_or_default();

        // Structured tool-call trigger used by the agent tests:
        // `CALL:{"tool":"name","args":{...}}`
        if let Some(rest) = last_user.strip_prefix("CALL:") {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(rest.trim()) {
                let name = value
                    .get("tool")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                let arguments = value
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({}));
                return (
                    String::new(),
                    String::new(),
                    vec![ToolCall {
                        id: new_id("call"),
                        name,
                        arguments,
                    }],
                );
            }
        }

        let json = request.json_mode;
        let content = if json {
            serde_json::json!({
                "ok": true,
                "echo": last_user.chars().take(200).collect::<String>(),
                "mock": true
            })
            .to_string()
        } else {
            let system = request
                .messages
                .iter()
                .find(|m| m.role == "system")
                .map(|m| m.content.chars().take(80).collect::<String>())
                .unwrap_or_default();
            format!(
                "[mock] Answer to: {}. Context messages: {}. System: {}",
                last_user.chars().take(400).collect::<String>(),
                request.messages.len(),
                if system.is_empty() { "-" } else { &system }
            )
        };
        let reasoning = if request.model.contains("reason") {
            "[mock] considered the request, then answered.".to_string()
        } else {
            String::new()
        };
        (content, reasoning, vec![])
    }
}

#[async_trait]
impl AiBackend for MockBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn kind(&self) -> BackendKind {
        BackendKind::Mock
    }

    async fn status(&self) -> BackendStatus {
        BackendStatus {
            id: self.id.clone(),
            kind: "mock".into(),
            available: true,
            detail: "deterministic local backend (no model loaded)".into(),
            model_count: self.models.len(),
            latency_ms: 0,
            managed: false,
            capabilities: backend_capabilities(BackendKind::Mock),
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        Ok(self
            .models
            .iter()
            .map(|name| {
                let mut info = ModelInfo::new(name.clone(), self.id.clone());
                info.id = name.clone();
                info.context = 8192;
                info.capabilities = vec!["text".into(), "tools".into(), "embeddings".into()];
                info.quant = "none".into();
                info.format = "mock".into();
                info.license = "MIT".into();
                info
            })
            .collect())
    }

    async fn load(&self, _model: &str) -> Result<()> {
        Ok(())
    }

    async fn unload(&self, _model: &str) -> Result<()> {
        Ok(())
    }

    async fn generate(&self, request: ChatRequest) -> Result<ChatResponse> {
        let started = Instant::now();
        let (content, reasoning, tool_calls) = Self::answer_for(&request);
        let prompt = request.prompt_tokens_estimate();
        let completion = (content.chars().count() as u32 / 4).max(1);
        Ok(ChatResponse {
            id: new_id("chat"),
            model: request.model,
            backend: self.id.clone(),
            content,
            reasoning,
            tool_calls,
            usage: Usage::new(prompt, completion),
            finish_reason: "stop".into(),
            latency_ms: started.elapsed().as_millis() as u64,
            notice: Some("mock backend: no real model was used".into()),
        })
    }

    async fn stream(
        &self,
        request: ChatRequest,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<StreamChunk>>> {
        let response = self.generate(request).await?;
        let out = stream! {
            if !response.reasoning.is_empty() {
                yield Ok(StreamChunk {
                    reasoning: response.reasoning.clone(),
                    ..Default::default()
                });
            }
            for word in response.content.split_inclusive(' ') {
                yield Ok(StreamChunk::text(word));
            }
            for call in response.tool_calls {
                yield Ok(StreamChunk {
                    tool_calls: vec![call],
                    ..Default::default()
                });
            }
            yield Ok(StreamChunk::finish("stop"));
        };
        Ok(Box::pin(out))
    }

    async fn embeddings(&self, _model: &str, input: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(input.iter().map(|s| hash_embedding(s, 64)).collect())
    }

    async fn pull(
        &self,
        model: &str,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<crate::types::PullProgress>>> {
        let model = model.to_string();
        let out = stream! {
            for (i, stage) in ["manifest", "layers", "verify"].iter().enumerate() {
                yield Ok(crate::types::PullProgress {
                    model: model.clone(),
                    status: stage.to_string(),
                    completed_bytes: (i as u64 + 1) * 100,
                    total_bytes: 300,
                });
            }
        };
        Ok(Box::pin(out))
    }
}

/// Deterministic lexical embedding used when no embedding model is available.
///
/// This is a hashing vectoriser (a "hashing trick"), not a neural embedding.
/// It gives useful lexical similarity for memory search at zero cost, and it is
/// labelled `hash-64` everywhere so nobody mistakes it for a semantic model.
pub fn hash_embedding(text: &str, dim: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; dim];
    for token in text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
    {
        let digest = Sha256::digest(token.as_bytes());
        let idx = (digest[0] as usize) % dim;
        let sign = if digest[1] & 1 == 0 { 1.0 } else { -1.0 };
        v[idx] += sign;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChatMessage;

    #[tokio::test]
    async fn generate_is_deterministic() {
        let b = MockBackend::new("mock");
        let req = ChatRequest::new("mock-small", vec![ChatMessage::user("hello")]);
        let a = b.generate(req.clone()).await.unwrap();
        let c = b.generate(req).await.unwrap();
        assert_eq!(a.content, c.content);
        assert!(a.content.contains("[mock]"));
        assert!(a.usage.total_tokens > 0);
    }

    #[tokio::test]
    async fn tool_call_trigger() {
        let b = MockBackend::new("mock");
        let req = ChatRequest::new(
            "mock-small",
            vec![ChatMessage::user(
                r#"CALL:{"tool":"read_file","args":{"path":"a"}}"#,
            )],
        );
        let r = b.generate(req).await.unwrap();
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].name, "read_file");
        assert_eq!(r.tool_calls[0].arguments["path"], "a");
    }

    #[tokio::test]
    async fn streaming_yields_words_and_finish() {
        use futures_util::StreamExt;
        let b = MockBackend::new("mock");
        let req = ChatRequest::new("mock-small", vec![ChatMessage::user("one two three")]);
        let mut s = b.stream(req).await.unwrap();
        let mut text = String::new();
        let mut done = false;
        while let Some(chunk) = s.next().await {
            let c = chunk.unwrap();
            text.push_str(&c.delta);
            done |= c.done;
        }
        assert!(text.contains("one two three"));
        assert!(done);
    }

    #[test]
    fn hash_embeddings_are_stable_and_similar_for_similar_text() {
        let a = hash_embedding("build the rust workspace", 64);
        let b = hash_embedding("build the rust workspace", 64);
        let c = hash_embedding("deploy to a debian server", 64);
        assert_eq!(a, b);
        let sim = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f32>();
        assert!(sim(&a, &b) > 0.99);
        assert!(sim(&a, &c) < sim(&a, &b));
    }

    #[test]
    fn json_mode_returns_json() {
        let b = MockBackend::new("mock");
        let mut req = ChatRequest::new("mock-small", vec![ChatMessage::user("x")]);
        req.json_mode = true;
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let r = rt.block_on(b.generate(req)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&r.content).unwrap();
        assert_eq!(v["mock"], true);
    }
}
