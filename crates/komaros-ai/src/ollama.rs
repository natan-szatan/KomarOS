use std::time::Instant;

use async_stream::stream;
use async_trait::async_trait;
use futures_util::StreamExt;
use komaros_core::error::{KomarError, Result};
use komaros_core::ids::new_id;
use serde_json::{json, Value};

use crate::backend::AiBackend;
use crate::types::{
    BackendKind, BackendStatus, ChatRequest, ChatResponse, ModelInfo, PullProgress, StreamChunk,
    ToolCall, Usage,
};

/// Native Ollama API. Used instead of the OpenAI-compatible layer because it
/// exposes model management (pull/show/delete/keep-alive) that the OpenAI
/// protocol has no equivalent for.
pub struct OllamaBackend {
    id: String,
    root: String,
    client: reqwest::Client,
}

impl OllamaBackend {
    pub fn new(id: impl Into<String>, endpoint: &str) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .connect_timeout(std::time::Duration::from_secs(3))
            .build()
            .map_err(|e| KomarError::Backend(e.to_string()))?;
        Ok(Self {
            id: id.into(),
            root: endpoint.trim_end_matches('/').to_string(),
            client,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.root, path)
    }

    /// `/api/show` reports the model's real capabilities when available.
    pub async fn show(&self, model: &str) -> Result<ModelInfo> {
        let resp = self
            .client
            .post(self.url("/api/show"))
            .json(&json!({"name": model}))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama show {model}: {e}")))?;
        let status = resp.status();
        let value: Value = resp
            .json()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama show: {e}")))?;
        if !status.is_success() {
            return Err(KomarError::Backend(format!("ollama show {model}: {value}")));
        }
        let details = value.get("details").cloned().unwrap_or(json!({}));
        let mut info = ModelInfo::new(model.to_string(), self.id.clone());
        info.quant = details
            .get("quantization_level")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        info.format = details
            .get("format")
            .and_then(|v| v.as_str())
            .unwrap_or("gguf")
            .to_string();
        info.capabilities = value
            .get("capabilities")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec!["text".into()]);
        if let Some(params) = value
            .get("model_info")
            .and_then(|m| {
                m.get("lfm3.context_length")
                    .or_else(|| m.get("{arch}.context_length"))
            })
            .and_then(|v| v.as_u64())
        {
            info.context = params as u32;
        }
        Ok(info)
    }

    pub async fn delete(&self, model: &str) -> Result<()> {
        let resp = self
            .client
            .delete(self.url("/api/delete"))
            .json(&json!({"model": model}))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama delete: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "ollama delete {model}: {}",
                resp.status()
            )));
        }
        Ok(())
    }

    fn decode_tool_calls(value: Option<&Value>) -> Vec<ToolCall> {
        value
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|tc| {
                        let f = tc.get("function")?;
                        Some(ToolCall {
                            id: tc
                                .get("id")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                                .unwrap_or_else(|| new_id("call")),
                            name: f.get("name")?.as_str()?.to_string(),
                            arguments: f.get("arguments").cloned().unwrap_or(json!({})),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn options(request: &ChatRequest) -> Value {
    let s = &request.sampling;
    let mut options = json!({
        "temperature": s.temperature,
        "top_p": s.top_p,
        "top_k": s.top_k,
        "num_predict": s.max_tokens,
        "repeat_penalty": s.repeat_penalty,
    });
    if !s.stop.is_empty() {
        options["stop"] = json!(s.stop);
    }
    if let Some(seed) = s.seed {
        options["seed"] = json!(seed);
    }
    options
}

fn chat_body(request: &ChatRequest, stream: bool) -> Value {
    let mut body = json!({
        "model": request.model,
        "messages": request.messages.iter().map(|m| {
            let mut msg = json!({"role": m.role, "content": m.content});
            if !m.images.is_empty() {
                // Ollama accepts raw base64 (no data: prefix) in `images`.
                msg["images"] = json!(m
                    .images
                    .iter()
                    .map(|u| u.split_once(',').map(|(_, b)| b).unwrap_or(u).to_string())
                    .collect::<Vec<_>>());
            }
            if !m.tool_calls.is_empty() {
                msg["tool_calls"] = json!(m
                    .tool_calls
                    .iter()
                    .map(|c| json!({"function": {"name": c.name, "arguments": c.arguments}}))
                    .collect::<Vec<_>>());
            }
            msg
        }).collect::<Vec<_>>(),
        "stream": stream,
        "options": options(request),
    });
    if !request.tools.is_empty() {
        body["tools"] = json!(request
            .tools
            .iter()
            .map(|t| json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters
                }
            }))
            .collect::<Vec<_>>());
    }
    if request.json_mode {
        body["format"] = json!("json");
    }
    if let Some(keep) = request.keep_alive_secs {
        body["keep_alive"] = json!(format!("{keep}s"));
    }
    body
}

#[async_trait]
impl AiBackend for OllamaBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn kind(&self) -> BackendKind {
        BackendKind::Ollama
    }

    async fn status(&self) -> BackendStatus {
        let started = Instant::now();
        let res = self
            .client
            .get(self.url("/api/tags"))
            .timeout(std::time::Duration::from_secs(3))
            .send()
            .await;
        let latency_ms = started.elapsed().as_millis() as u64;
        match res {
            Ok(resp) if resp.status().is_success() => {
                let count = resp
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v.get("models").and_then(|m| m.as_array()).map(|a| a.len()))
                    .unwrap_or(0);
                BackendStatus {
                    id: self.id.clone(),
                    kind: "ollama".into(),
                    available: true,
                    detail: format!("{} reachable", self.root),
                    model_count: count,
                    latency_ms,
                    managed: false,
                    capabilities: crate::backend::backend_capabilities(BackendKind::Ollama),
                }
            }
            Ok(resp) => BackendStatus {
                id: self.id.clone(),
                kind: "ollama".into(),
                available: false,
                detail: format!("HTTP {}", resp.status()),
                model_count: 0,
                latency_ms,
                managed: false,
                capabilities: vec![],
            },
            Err(e) => BackendStatus {
                id: self.id.clone(),
                kind: "ollama".into(),
                available: false,
                detail: format!("unreachable at {}: {e}", self.root),
                model_count: 0,
                latency_ms,
                managed: false,
                capabilities: vec![],
            },
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let resp = self
            .client
            .get(self.url("/api/tags"))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama tags: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "ollama tags: {}",
                resp.status()
            )));
        }
        let value: Value = resp
            .json()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama tags: {e}")))?;
        Ok(value
            .get("models")
            .and_then(|m| m.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let name = m
                            .get("name")
                            .or_else(|| m.get("model"))?
                            .as_str()?
                            .to_string();
                        let mut info = ModelInfo::new(name.clone(), self.id.clone());
                        info.id = name;
                        info.size_bytes = m.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                        let details = m.get("details").cloned().unwrap_or(json!({}));
                        info.quant = details
                            .get("quantization_level")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        info.format = details
                            .get("format")
                            .and_then(|v| v.as_str())
                            .unwrap_or("gguf")
                            .to_string();
                        info.capabilities = vec!["text".into(), "tools".into()];
                        Some(info)
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn load(&self, model: &str) -> Result<()> {
        let resp = self
            .client
            .post(self.url("/api/generate"))
            .json(&json!({"model": model, "prompt": "", "keep_alive": "5m", "stream": false}))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama load {model}: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "ollama load {model}: {}",
                resp.status()
            )));
        }
        Ok(())
    }

    async fn unload(&self, model: &str) -> Result<()> {
        let resp = self
            .client
            .post(self.url("/api/generate"))
            .json(&json!({"model": model, "prompt": "", "keep_alive": 0, "stream": false}))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama unload {model}: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "ollama unload {model}: {}",
                resp.status()
            )));
        }
        Ok(())
    }

    async fn generate(&self, request: ChatRequest) -> Result<ChatResponse> {
        let started = Instant::now();
        let resp = self
            .client
            .post(self.url("/api/chat"))
            .json(&chat_body(&request, false))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama chat: {e}")))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(KomarError::Backend(format!("ollama chat {status}: {text}")));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| KomarError::Backend(format!("ollama chat: {e}")))?;
        let message = value.get("message").cloned().unwrap_or(json!({}));
        let content = message
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let reasoning = message
            .get("thinking")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let tool_calls = Self::decode_tool_calls(message.get("tool_calls"));
        let prompt_tokens = value
            .get("prompt_eval_count")
            .and_then(|v| v.as_u64())
            .unwrap_or_else(|| request.prompt_tokens_estimate() as u64)
            as u32;
        let completion_tokens = value
            .get("eval_count")
            .and_then(|v| v.as_u64())
            .unwrap_or_else(|| ((content.chars().count() as u64) / 4).max(1))
            as u32;
        Ok(ChatResponse {
            id: new_id("chat"),
            model: request.model,
            backend: self.id.clone(),
            content,
            reasoning,
            tool_calls,
            usage: Usage::new(prompt_tokens, completion_tokens),
            finish_reason: value
                .get("done_reason")
                .and_then(|v| v.as_str())
                .unwrap_or("stop")
                .to_string(),
            latency_ms: started.elapsed().as_millis() as u64,
            notice: None,
        })
    }

    async fn stream(
        &self,
        request: ChatRequest,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<StreamChunk>>> {
        let resp = self
            .client
            .post(self.url("/api/chat"))
            .json(&chat_body(&request, true))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama chat: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(KomarError::Backend(format!("ollama chat {status}: {text}")));
        }
        let mut bytes = resp.bytes_stream();
        let id = self.id.clone();
        let out = stream! {
            let mut buffer = String::new();
            while let Some(chunk) = bytes.next().await {
                match chunk {
                    Ok(bytes) => {
                        buffer.push_str(&String::from_utf8_lossy(&bytes));
                        while let Some(pos) = buffer.find('\n') {
                            let line: String = buffer[..pos].to_string();
                            buffer.drain(..=pos);
                            let line = line.trim();
                            if line.is_empty() { continue; }
                            let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
                            if let Some(err) = value.get("error") {
                                yield Err(KomarError::Backend(format!("{id}: {err}")));
                                return;
                            }
                            let message = value.get("message").cloned().unwrap_or(json!({}));
                            let text = message.get("content").and_then(|v| v.as_str()).unwrap_or_default();
                            let think = message.get("thinking").and_then(|v| v.as_str()).unwrap_or_default();
                            let calls = OllamaBackend::decode_tool_calls(message.get("tool_calls"));
                            let done = value.get("done").and_then(|v| v.as_bool()).unwrap_or(false);
                            if !(text.is_empty() && think.is_empty() && calls.is_empty() && !done) {
                                yield Ok(StreamChunk {
                                    delta: text.to_string(),
                                    reasoning: think.to_string(),
                                    tool_calls: calls,
                                    done,
                                    finish_reason: done.then(|| {
                                        value.get("done_reason").and_then(|v| v.as_str()).unwrap_or("stop").to_string()
                                    }),
                                });
                            }
                            if done { return; }
                        }
                    }
                    Err(e) => {
                        yield Err(KomarError::Backend(format!("{id}: stream error: {e}")));
                        return;
                    }
                }
            }
            yield Ok(StreamChunk::finish("stop"));
        };
        Ok(Box::pin(out))
    }

    async fn embeddings(&self, model: &str, input: &[String]) -> Result<Vec<Vec<f32>>> {
        let resp = self
            .client
            .post(self.url("/api/embed"))
            .json(&json!({"model": model, "input": input}))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama embed: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "ollama embed: {}",
                resp.status()
            )));
        }
        let value: Value = resp
            .json()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama embed: {e}")))?;
        let arrays = value
            .get("embeddings")
            .and_then(|v| v.as_array())
            .ok_or_else(|| KomarError::Backend("ollama embed: no embeddings".into()))?;
        Ok(arrays
            .iter()
            .map(|arr| {
                arr.as_array()
                    .map(|v| {
                        v.iter()
                            .filter_map(|f| f.as_f64().map(|f| f as f32))
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect())
    }

    async fn pull(
        &self,
        model: &str,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<PullProgress>>> {
        let resp = self
            .client
            .post(self.url("/api/pull"))
            .json(&json!({"model": model, "stream": true}))
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("ollama pull: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "ollama pull {model}: {}",
                resp.status()
            )));
        }
        let mut bytes = resp.bytes_stream();
        let model = model.to_string();
        let out = stream! {
            let mut buffer = String::new();
            while let Some(chunk) = bytes.next().await {
                let Ok(chunk) = chunk else { break };
                buffer.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = buffer.find('\n') {
                    let line: String = buffer[..pos].to_string();
                    buffer.drain(..=pos);
                    let line = line.trim();
                    if line.is_empty() { continue; }
                    let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
                    if let Some(err) = value.get("error") {
                        yield Err(KomarError::Backend(err.to_string()));
                        return;
                    }
                    yield Ok(PullProgress {
                        model: model.clone(),
                        status: value.get("status").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        completed_bytes: value.get("completed").and_then(|v| v.as_u64()).unwrap_or(0),
                        total_bytes: value.get("total").and_then(|v| v.as_u64()).unwrap_or(0),
                    });
                }
            }
        };
        Ok(Box::pin(out))
    }

    async fn delete_model(&self, model: &str) -> Result<()> {
        self.delete(model).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChatMessage;

    #[test]
    fn chat_body_uses_native_options() {
        let mut req = ChatRequest::new("lfm3:latest", vec![ChatMessage::user("hi")]);
        req.sampling.temperature = 0.1;
        req.sampling.max_tokens = 64;
        req.keep_alive_secs = Some(120);
        let body = chat_body(&req, true);
        assert_eq!(
            body["options"]["temperature"].as_f64().unwrap().round(),
            0.0
        );
        assert!(body["options"]["temperature"].as_f64().unwrap() < 0.2);
        assert_eq!(body["options"]["num_predict"], 64);
        assert_eq!(body["stream"], true);
        assert_eq!(body["keep_alive"], "120s");
    }

    #[test]
    fn images_are_stripped_of_data_prefix() {
        let req = ChatRequest::new(
            "m",
            vec![ChatMessage::user("x").with_images(vec!["data:image/png;base64,QUJD".into()])],
        );
        let body = chat_body(&req, false);
        assert_eq!(body["messages"][0]["images"][0], "QUJD");
    }
}
