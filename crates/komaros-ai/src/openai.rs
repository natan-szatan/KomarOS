use std::time::Instant;

use async_stream::stream;
use async_trait::async_trait;
use futures_util::StreamExt;
use komaros_core::error::{KomarError, Result};
use komaros_core::ids::new_id;
use serde_json::{json, Value};

use crate::backend::{backend_capabilities, AiBackend};
use crate::types::{
    BackendKind, BackendStatus, ChatMessage, ChatRequest, ChatResponse, ModelInfo, StreamChunk,
    ToolCall, Usage,
};

/// Maximum time for a non-streaming generation; streaming requests rely on the
/// client disconnect plus the server-side request timeout.
const REQUEST_TIMEOUT_SECS: u64 = 600;

/// A generic OpenAI-compatible backend. Covers llama.cpp (`llama-server`),
/// vLLM, LocalAI, KoboldCpp's OpenAI endpoint and Pithos CORE's assembly HTTP
/// server.
pub struct OpenAiBackend {
    id: String,
    root: String,
    api_key: Option<String>,
    kind: BackendKind,
    client: reqwest::Client,
    /// Models this endpoint serves when `/v1/models` is unavailable (Pithos).
    fixed_models: Vec<ModelInfo>,
    capabilities: Vec<String>,
}

impl OpenAiBackend {
    pub fn new(
        id: impl Into<String>,
        endpoint: &str,
        api_key: Option<String>,
        kind: BackendKind,
    ) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()
            .map_err(|e| KomarError::Backend(e.to_string()))?;
        Ok(Self {
            id: id.into(),
            root: normalise_root(endpoint),
            api_key,
            kind,
            client,
            fixed_models: vec![],
            capabilities: backend_capabilities(kind),
        })
    }

    pub fn with_fixed_models(mut self, models: Vec<ModelInfo>) -> Self {
        self.fixed_models = models;
        self
    }

    pub fn with_capabilities(mut self, caps: Vec<String>) -> Self {
        self.capabilities = caps;
        self
    }

    pub fn endpoint(&self) -> &str {
        &self.root
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.root, path)
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.client.request(method, self.url(path));
        if let Some(key) = &self.api_key {
            if !key.is_empty() {
                req = req.bearer_auth(key);
            }
        }
        req
    }
}

/// Accept `http://host:port`, `http://host:port/` and `http://host:port/v1`.
pub fn normalise_root(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_end_matches('/');
    trimmed.strip_suffix("/v1").unwrap_or(trimmed).to_string()
}

fn message_to_openai(msg: &ChatMessage) -> Value {
    let mut out = json!({"role": msg.role});
    if msg.images.is_empty() {
        out["content"] = json!(msg.content);
    } else {
        let mut parts = vec![json!({"type": "text", "text": msg.content})];
        for url in &msg.images {
            parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
        }
        out["content"] = json!(parts);
    }
    if let Some(name) = &msg.name {
        out["name"] = json!(name);
    }
    if !msg.tool_calls.is_empty() {
        out["tool_calls"] = json!(msg
            .tool_calls
            .iter()
            .map(|c| json!({
                "id": c.id,
                "type": "function",
                "function": {"name": c.name, "arguments": c.arguments.to_string()}
            }))
            .collect::<Vec<_>>());
    }
    if let Some(id) = &msg.tool_call_id {
        out["tool_call_id"] = json!(id);
    }
    out
}

fn body_for(request: &ChatRequest, stream: bool) -> Value {
    let s = &request.sampling;
    let mut body = json!({
        "model": request.model,
        "messages": request.messages.iter().map(message_to_openai).collect::<Vec<_>>(),
        "temperature": s.temperature,
        "top_p": s.top_p,
        "max_tokens": s.max_tokens,
        "stream": stream,
        "repeat_penalty": s.repeat_penalty,
        "repeat_last_n": s.repeat_last_n,
        "presence_penalty": s.presence_penalty,
        "frequency_penalty": s.frequency_penalty,
    });
    if !s.stop.is_empty() {
        body["stop"] = json!(s.stop);
    }
    if let Some(seed) = s.seed {
        body["seed"] = json!(seed);
    }
    if s.top_k > 0 {
        body["top_k"] = json!(s.top_k);
    }
    if request.json_mode {
        body["response_format"] = json!({"type": "json_object"});
    }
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
    body
}

fn parse_tool_calls(value: &Value) -> Vec<ToolCall> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|tc| {
                    let f = tc.get("function")?;
                    let name = f.get("name")?.as_str()?.to_string();
                    let args = match f.get("arguments") {
                        Some(Value::String(s)) => {
                            serde_json::from_str(s).unwrap_or(Value::String(s.clone()))
                        }
                        Some(other) => other.clone(),
                        None => Value::Object(Default::default()),
                    };
                    Some(ToolCall {
                        id: tc
                            .get("id")
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                            .unwrap_or_else(|| new_id("call")),
                        name,
                        arguments: args,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[async_trait]
impl AiBackend for OpenAiBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn kind(&self) -> BackendKind {
        self.kind
    }

    async fn status(&self) -> BackendStatus {
        let started = Instant::now();
        let res = self
            .request(reqwest::Method::GET, "/v1/models")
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
                    .and_then(|v| v.get("data").and_then(|d| d.as_array()).map(|a| a.len()))
                    .unwrap_or(self.fixed_models.len());
                BackendStatus {
                    id: self.id.clone(),
                    kind: self.kind.to_string(),
                    available: true,
                    detail: format!("{} reachable", self.root),
                    model_count: count,
                    latency_ms,
                    managed: false,
                    capabilities: self.capabilities.clone(),
                }
            }
            Ok(resp) => BackendStatus {
                id: self.id.clone(),
                kind: self.kind.to_string(),
                available: false,
                detail: format!("HTTP {} from {}", resp.status(), self.root),
                model_count: 0,
                latency_ms,
                managed: false,
                capabilities: self.capabilities.clone(),
            },
            Err(e) => BackendStatus {
                id: self.id.clone(),
                kind: self.kind.to_string(),
                available: false,
                detail: format!("unreachable at {}: {e}", self.root),
                model_count: 0,
                latency_ms,
                managed: false,
                capabilities: self.capabilities.clone(),
            },
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let resp = self
            .request(reqwest::Method::GET, "/v1/models")
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("{}: {e}", self.root)))?;
        if !resp.status().is_success() {
            if !self.fixed_models.is_empty() {
                return Ok(self.fixed_models.clone());
            }
            return Err(KomarError::Backend(format!(
                "{} returned {}",
                self.url("/v1/models"),
                resp.status()
            )));
        }
        let value: Value = resp
            .json()
            .await
            .map_err(|e| KomarError::Backend(format!("invalid model list: {e}")))?;
        let mut models: Vec<ModelInfo> = value
            .get("data")
            .and_then(|d| d.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let id = m.get("id")?.as_str()?.to_string();
                        let mut info = ModelInfo::new(id.clone(), self.id.clone());
                        info.id = id;
                        info.source = self.root.clone();
                        info.size_bytes = m.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                        info.context = m
                            .get("context_length")
                            .and_then(|c| c.as_u64())
                            .unwrap_or(0) as u32;
                        info.capabilities = self.capabilities.clone();
                        Some(info)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if models.is_empty() {
            models = self.fixed_models.clone();
        }
        Ok(models)
    }

    async fn tokenize_text(&self, _model: &str, text: &str) -> Option<u32> {
        let resp = self
            .request(reqwest::Method::POST, "/tokenize")
            .timeout(std::time::Duration::from_secs(5))
            .json(&json!({"content": text}))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let value: Value = resp.json().await.ok()?;
        value
            .get("tokens")
            .and_then(|tokens| tokens.as_array())
            .map(|tokens| tokens.len() as u32)
    }

    async fn count_prompt_tokens(&self, _model: &str, messages: &[ChatMessage]) -> Option<u32> {
        let wire: Vec<Value> = messages.iter().map(message_to_openai).collect();
        let resp = self
            .request(reqwest::Method::POST, "/apply-template")
            .timeout(std::time::Duration::from_secs(5))
            .json(&json!({"messages": wire}))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let value: Value = resp.json().await.ok()?;
        let prompt = value.get("prompt").and_then(|p| p.as_str())?;
        self.tokenize_text(_model, prompt).await
    }

    async fn load(&self, _model: &str) -> Result<()> {
        // OpenAI-style servers load models at process start; Pithos overrides
        // this with a supervised launcher.
        Ok(())
    }

    async fn unload(&self, _model: &str) -> Result<()> {
        Ok(())
    }

    async fn generate(&self, request: ChatRequest) -> Result<ChatResponse> {
        let started = Instant::now();
        let body = body_for(&request, false);
        let resp = self
            .request(reqwest::Method::POST, "/v1/chat/completions")
            .json(&body)
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("{}: {e}", self.root)))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(KomarError::Backend(format!(
                "{} returned {status}: {}",
                self.id,
                truncate(&text, 500)
            )));
        }
        let value: Value = serde_json::from_str(&text).map_err(|e| {
            KomarError::Backend(format!("invalid response: {e}: {}", truncate(&text, 300)))
        })?;
        let choice = value
            .get("choices")
            .and_then(|c| c.get(0))
            .ok_or_else(|| KomarError::Backend("response has no choices".into()))?;
        let message = choice.get("message").cloned().unwrap_or(json!({}));
        let content = message
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .to_string();
        let reasoning = message
            .get("reasoning_content")
            .or_else(|| message.get("reasoning"))
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .to_string();
        let tool_calls = parse_tool_calls(message.get("tool_calls").unwrap_or(&Value::Null));
        let usage = value.get("usage").cloned().unwrap_or(json!({}));
        let prompt_tokens = usage
            .get("prompt_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or_else(|| request.prompt_tokens_estimate() as u64)
            as u32;
        let completion_tokens = usage
            .get("completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or_else(|| ((content.chars().count() as u64) / 4).max(1))
            as u32;
        let mut usage_out = Usage::new(prompt_tokens, completion_tokens);
        usage_out.cached_tokens = usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        Ok(ChatResponse {
            id: value
                .get("id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| new_id("chat")),
            model: request.model.clone(),
            backend: self.id.clone(),
            content,
            reasoning,
            tool_calls,
            usage: usage_out,
            finish_reason: choice
                .get("finish_reason")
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
        let body = body_for(&request, true);
        let resp = self
            .request(reqwest::Method::POST, "/v1/chat/completions")
            .json(&body)
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("{}: {e}", self.root)))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(KomarError::Backend(format!(
                "{} returned {status}: {}",
                self.id,
                truncate(&text, 300)
            )));
        }
        let mut bytes = resp.bytes_stream();
        let id = self.id.clone();
        let out = stream! {
            let mut parser = SseParser::default();
            while let Some(chunk) = bytes.next().await {
                match chunk {
                    Ok(bytes) => {
                        for payload in parser.push(&bytes) {
                            if payload == "[DONE]" {
                                yield Ok(StreamChunk::finish("stop"));
                                return;
                            }
                            let Ok(value) = serde_json::from_str::<Value>(&payload) else {
                                continue;
                            };
                            if let Some(err) = value.get("error") {
                                yield Err(KomarError::Backend(format!("{id}: {err}")));
                                return;
                            }
                            let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
                                continue;
                            };
                            let delta = choice.get("delta").cloned().unwrap_or(json!({}));
                            let text = delta.get("content").and_then(|c| c.as_str()).unwrap_or_default();
                            let reasoning = delta
                                .get("reasoning_content")
                                .or_else(|| delta.get("reasoning"))
                                .and_then(|c| c.as_str())
                                .unwrap_or_default();
                            let tool_calls = parse_tool_calls(delta.get("tool_calls").unwrap_or(&Value::Null));
                            let finish = choice.get("finish_reason").and_then(|f| f.as_str());
                            if !(text.is_empty() && reasoning.is_empty() && tool_calls.is_empty() && finish.is_none()) {
                                yield Ok(StreamChunk {
                                    delta: text.to_string(),
                                    reasoning: reasoning.to_string(),
                                    tool_calls,
                                    done: finish.is_some(),
                                    finish_reason: finish.map(str::to_string),
                                });
                            }
                            if finish.is_some() {
                                return;
                            }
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
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max).collect();
        format!("{head}…")
    }
}

/// Incremental Server-Sent-Events parser tolerant of CRLF and split frames.
#[derive(Default)]
pub struct SseParser {
    buffer: String,
}

impl SseParser {
    /// Feed raw bytes, return every complete event payload found.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.push_str(&String::from_utf8_lossy(bytes));
        let mut out = Vec::new();
        loop {
            let (pos, sep_len) = match (self.buffer.find("\n\n"), self.buffer.find("\r\n\r\n")) {
                (Some(a), Some(b)) => {
                    if a <= b {
                        (a, 2)
                    } else {
                        (b, 4)
                    }
                }
                (Some(a), None) => (a, 2),
                (None, Some(b)) => (b, 4),
                (None, None) => break,
            };
            let frame: String = self.buffer[..pos].to_string();
            self.buffer.drain(..pos + sep_len);
            let payload: Vec<String> = frame
                .lines()
                .filter_map(|line| line.trim_end_matches('\r').strip_prefix("data:"))
                .map(|d| d.trim_start().to_string())
                .collect();
            if !payload.is_empty() {
                out.push(payload.join("\n"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_normalisation() {
        assert_eq!(
            normalise_root("http://127.0.0.1:8080/"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            normalise_root("http://127.0.0.1:8000/v1"),
            "http://127.0.0.1:8000"
        );
        assert_eq!(
            normalise_root("http://127.0.0.1:8000/v1/"),
            "http://127.0.0.1:8000"
        );
    }

    #[test]
    fn sse_parser_handles_split_frames() {
        let mut p = SseParser::default();
        assert!(p.push(b"data: {\"a\":1}").is_empty());
        let frames = p.push(b"\n\ndata: {\"b\":2}\n\n");
        assert_eq!(frames, vec!["{\"a\":1}", "{\"b\":2}"]);
        let done = p.push(b"data: [DONE]\n\n");
        assert_eq!(done, vec!["[DONE]"]);
    }

    #[test]
    fn sse_parser_handles_crlf_and_comments() {
        let mut p = SseParser::default();
        let frames = p.push(b": ping\r\n\r\ndata: hello\r\n\r\n");
        assert_eq!(frames, vec!["hello"]);
    }

    #[test]
    fn openai_body_contains_tools_and_images() {
        let mut req = ChatRequest::new(
            "m",
            vec![ChatMessage::user("look").with_images(vec!["data:image/png;base64,AAA".into()])],
        );
        req.tools.push(crate::types::ToolDef {
            name: "read_file".into(),
            description: "read".into(),
            parameters: json!({"type": "object"}),
        });
        let body = body_for(&req, true);
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["content"][1]["type"], "image_url");
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
    }

    #[test]
    fn openai_body_forwards_repetition_penalties() {
        let req = ChatRequest::new("m", vec![ChatMessage::user("hej")]);
        let body = body_for(&req, false);
        assert_eq!(body["repeat_penalty"], req.sampling.repeat_penalty);
        assert_eq!(body["repeat_last_n"], req.sampling.repeat_last_n);
        assert_eq!(body["presence_penalty"], req.sampling.presence_penalty);
        assert_eq!(body["frequency_penalty"], req.sampling.frequency_penalty);
    }
}
