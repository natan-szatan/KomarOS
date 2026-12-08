use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use komaros_ai::types::{ChatMessage, ChatRequest};
use komaros_ai::BackendRegistry;
use komaros_core::error::{KomarError, Result};

#[derive(Debug, Clone)]
pub struct BrainReply {
    pub text: String,
    pub model: String,
    pub backend: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub latency_ms: u64,
}

/// The only way agents talk to a model. Abstracting it keeps the orchestrator
/// testable without a multi-gigabyte download.
#[async_trait]
pub trait Brain: Send + Sync {
    async fn chat(&self, model: &str, system: &str, user: &str, json: bool) -> Result<BrainReply>;
}

pub struct RegistryBrain {
    registry: Arc<BackendRegistry>,
    preferred_backend: String,
    temperature: f32,
    max_tokens: u32,
}

impl RegistryBrain {
    pub fn new(registry: Arc<BackendRegistry>, preferred_backend: impl Into<String>) -> Self {
        Self {
            registry,
            preferred_backend: preferred_backend.into(),
            temperature: 0.3,
            max_tokens: 2048,
        }
    }

    pub fn with_sampling(mut self, temperature: f32, max_tokens: u32) -> Self {
        self.temperature = temperature;
        self.max_tokens = max_tokens;
        self
    }
}

#[async_trait]
impl Brain for RegistryBrain {
    async fn chat(&self, model: &str, system: &str, user: &str, json: bool) -> Result<BrainReply> {
        if model.trim().is_empty() {
            return Err(KomarError::BadRequest(
                "no model is configured; install a model and select it".into(),
            ));
        }
        let backend = self.registry.pick(Some(&self.preferred_backend), model)?;
        let mut request = ChatRequest::new(
            self.registry.strip_prefix(model),
            vec![
                ChatMessage::system(system.to_string()),
                ChatMessage::user(user.to_string()),
            ],
        );
        request.json_mode = json;
        request.sampling.temperature = self.temperature;
        request.sampling.max_tokens = self.max_tokens;
        let response = backend.generate(request).await?;
        Ok(BrainReply {
            text: response.content,
            model: response.model,
            backend: response.backend,
            prompt_tokens: response.usage.prompt_tokens,
            completion_tokens: response.usage.completion_tokens,
            latency_ms: response.latency_ms,
        })
    }
}

/// Deterministic brain for tests. Returns queued replies in order and records
/// every prompt so tests can assert what the agents were told.
#[derive(Default)]
pub struct ScriptedBrain {
    replies: Mutex<VecDeque<String>>,
    calls: Mutex<Vec<(String, String)>>,
}

impl ScriptedBrain {
    pub fn new(replies: Vec<String>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            calls: Mutex::new(vec![]),
        }
    }

    pub fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn push(&self, reply: impl Into<String>) {
        self.replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(reply.into());
    }
}

#[async_trait]
impl Brain for ScriptedBrain {
    async fn chat(&self, model: &str, system: &str, user: &str, _json: bool) -> Result<BrainReply> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((system.to_string(), user.to_string()));
        let reply = self
            .replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
            .unwrap_or_else(|| "[scripted] no further replies".to_string());
        Ok(BrainReply {
            text: reply,
            model: if model.is_empty() {
                "mock-small".into()
            } else {
                model.into()
            },
            backend: "scripted".into(),
            prompt_tokens: (system.len() + user.len()) as u32 / 4,
            completion_tokens: 10,
            latency_ms: 1,
        })
    }
}

/// Extract the first JSON object from a model reply that may contain prose or
/// code fences. Returns `None` when no balanced object is present.
pub fn extract_json(text: &str) -> Option<serde_json::Value> {
    let start = text.find('{')?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in text[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let slice = &text[start..start + offset + ch.len_utf8()];
                    return serde_json::from_str(slice).ok();
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scripted_brain_records_prompts() {
        let brain = ScriptedBrain::new(vec!["one".into()]);
        let reply = brain.chat("m", "sys", "usr", false).await.unwrap();
        assert_eq!(reply.text, "one");
        assert_eq!(brain.calls().len(), 1);
        assert!(brain.calls()[0].1.contains("usr"));
    }

    #[test]
    fn json_extraction_handles_fences_and_braces_in_strings() {
        let text = "Here is the plan:\n```json\n{\"steps\":[{\"title\":\"a } b\"}]}\n```\nDone";
        let value = extract_json(text).unwrap();
        assert_eq!(value["steps"][0]["title"], "a } b");
        assert!(extract_json("no json here").is_none());
        assert!(extract_json("{ broken").is_none());
    }
}
