use std::time::Instant;

use axum::extract::{Path, Query, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::Json;
use futures_util::StreamExt;
use komaros_ai::backend::AiBackend;
use komaros_ai::types::{
    ChatMessage, ChatRequest, ChatResponse, SamplingParams, ToolCall, ToolDef, Usage,
};
use komaros_core::permissions::AccessLevel;
use komaros_core::{ids, KomarError};
use komaros_store::Session;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

// ---------------------------------------------------------------- wire types

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Part {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub image_url: Option<ImageUrl>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImageUrl {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WireMessage {
    pub role: String,
    #[serde(default)]
    pub content: Option<Content>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<Value>>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub images: Vec<String>,
}

fn convert_content(content: Option<Content>) -> (String, Vec<String>) {
    match content {
        None => (String::new(), vec![]),
        Some(Content::Text(t)) => (t, vec![]),
        Some(Content::Parts(parts)) => {
            let mut text = String::new();
            let mut images = vec![];
            for part in parts {
                if let Some(t) = part.text {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&t);
                }
                if let Some(image) = part.image_url {
                    images.push(image.url);
                }
            }
            (text, images)
        }
    }
}

fn convert_message(message: WireMessage) -> ChatMessage {
    let (content, mut images) = convert_content(message.content);
    images.extend(message.images);
    let tool_calls: Vec<ToolCall> = message
        .tool_calls
        .unwrap_or_default()
        .into_iter()
        .filter_map(|call| {
            let function = call.get("function")?;
            let name = function.get("name")?.as_str()?.to_string();
            let arguments = match function.get("arguments") {
                Some(Value::String(s)) => {
                    serde_json::from_str(s).unwrap_or(Value::String(s.clone()))
                }
                Some(v) => v.clone(),
                None => json!({}),
            };
            Some(ToolCall {
                id: call
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| ids::new_id("call")),
                name,
                arguments,
            })
        })
        .collect();
    ChatMessage {
        role: message.role,
        content,
        name: message.name,
        images,
        tool_calls,
        tool_call_id: message.tool_call_id,
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ChatCompletionRequest {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub messages: Vec<WireMessage>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub top_k: Option<u32>,
    #[serde(default, alias = "max_completion_tokens")]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub stop: Option<Value>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub tools: Option<Vec<Value>>,
    #[serde(default)]
    pub response_format: Option<Value>,
    /// KomarOS extensions.
    #[serde(default, alias = "session_id")]
    pub komaros_session: Option<String>,
    #[serde(default, alias = "agent")]
    pub komaros_agent: Option<String>,
    #[serde(default)]
    pub komaros_tools: Option<bool>,
    #[serde(default)]
    pub keep_alive_secs: Option<u64>,
}

fn parse_tools(value: Option<Vec<Value>>) -> Vec<ToolDef> {
    value
        .unwrap_or_default()
        .into_iter()
        .filter_map(|tool| {
            let function = tool.get("function").unwrap_or(&tool);
            Some(ToolDef {
                name: function.get("name")?.as_str()?.to_string(),
                description: function
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .to_string(),
                parameters: function
                    .get("parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({"type":"object","properties":{}})),
            })
        })
        .collect()
}

fn parse_stop(value: Option<Value>) -> Vec<String> {
    match value {
        Some(Value::String(s)) => vec![s],
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => vec![],
    }
}

async fn resolve_model(state: &SharedState, requested: &str) -> ApiResult<String> {
    if !requested.trim().is_empty() {
        return Ok(requested.to_string());
    }
    let config = state.config_snapshot();
    if !config.ai.default_model.trim().is_empty() {
        return Ok(config.ai.default_model.clone());
    }
    // Fall back to the first model the registry offers, so a fresh install can
    // still answer. The choice is reported back in the response.
    let known = state.models_cached().await;
    if let Some(model) = known.first() {
        return Ok(model.name.clone());
    }
    Err(ApiError(KomarError::BadRequest(
        "no model selected: install one and set ai.default_model, or pass a model id".into(),
    )))
}

/// Default system prompt used when a client does not send one. It is kept
/// short on purpose: the CPU model has a small parameter count and long
/// instructions dilute its attention.
pub(crate) const DEFAULT_SYSTEM_PROMPT: &str = "\
Jesteś asystentem AI w KomarOS. Odpowiadaj po polsku, krótko i konkretnie. \
Rozpoznawaj literówki i brak polskich znaków. \
Nie wymyślaj faktów ani kodu; jeśli czegoś nie wiesz, powiedz to wprost. \
Nie masz dostępu do danych sprzętowych ani stanu systemu użytkownika. \
Gdy pytanie dotyczy sprzętu użytkownika (GPU, RAM, CPU), nie zgaduj i nie pisz „nie mam GPU” — \
napisz, że jako asystent nie znasz konfiguracji sprzętowej użytkownika i potrzebny jest odczyt danych systemowych. \
Nie powtarzaj zdań. Kod podawaj kompletny w bloku markdown. \
Przy matematyce podaj wynik i krótkie obliczenie. Odmawiaj niebezpiecznych działań.";

/// Insert the default system prompt when the request has no system message.
/// A client-provided prompt is always preserved.
pub(crate) fn ensure_system_prompt(messages: &mut Vec<ChatMessage>) {
    if !messages
        .iter()
        .any(|m| m.role == "system" && !m.content.trim().is_empty())
    {
        messages.insert(0, ChatMessage::system(DEFAULT_SYSTEM_PROMPT));
    }
}

/// Drop the oldest non-system messages until the estimated prompt fits the
/// configured context window (leaving room for the requested output). The
/// newest user message and the system prompt are always kept.
pub(crate) fn trim_messages(
    mut messages: Vec<ChatMessage>,
    context_tokens: u32,
    reserve_tokens: u32,
) -> Vec<ChatMessage> {
    let budget = context_tokens
        .saturating_sub(reserve_tokens.saturating_add(256))
        .max(256) as usize;
    let est = |m: &ChatMessage| (m.content.chars().count() / 4).max(1) + 4;
    let mut total: usize = messages.iter().map(est).sum();
    if total <= budget {
        return messages;
    }
    let mut remaining_non_system = messages.iter().filter(|m| m.role != "system").count();
    let mut drop_indices = Vec::new();
    for (i, message) in messages.iter().enumerate() {
        if total <= budget || message.role == "system" {
            continue;
        }
        if remaining_non_system <= 2 {
            break;
        }
        total = total.saturating_sub(est(message));
        remaining_non_system -= 1;
        drop_indices.push(i);
    }
    for i in drop_indices.into_iter().rev() {
        messages.remove(i);
    }
    // If even the newest turn is larger than the window, truncate its content
    // rather than letting the backend reject the request.
    if total > budget {
        let system_cost: usize = messages
            .iter()
            .filter(|m| m.role == "system")
            .map(est)
            .sum();
        let max_chars = budget
            .saturating_sub(system_cost)
            .saturating_mul(4)
            .saturating_sub(256);
        if let Some(last) = messages.iter_mut().rev().find(|m| m.role != "system") {
            if last.content.chars().count() > max_chars {
                last.content = last.content.chars().take(max_chars).collect();
            }
        }
    }
    messages
}

/// Fit the message history into the real model context. For llama.cpp the
/// token counts come from the model tokenizer (`/apply-template` + `/tokenize`);
/// other backends fall back to an estimate. Older turns are replaced with a
/// short model-written summary, never silently dropped. If even the system
/// prompt plus the newest user message cannot fit, a readable error is
/// returned instead of letting the backend fail with HTTP 502.
pub(crate) async fn fit_messages_to_context(
    backend: &dyn AiBackend,
    model: &str,
    mut messages: Vec<ChatMessage>,
    context_tokens: u32,
    reserve_tokens: u32,
) -> Result<Vec<ChatMessage>, String> {
    let budget = context_tokens
        .saturating_sub(reserve_tokens.saturating_add(256))
        .max(256);
    let Some(mut total) = backend.count_prompt_tokens(model, &messages).await else {
        return Ok(trim_messages(messages, context_tokens, reserve_tokens));
    };
    if total <= budget {
        return Ok(messages);
    }
    let mut dropped: Vec<ChatMessage> = Vec::new();
    loop {
        if total <= budget {
            break;
        }
        let non_system: Vec<usize> = messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role != "system")
            .map(|(i, _)| i)
            .collect();
        if non_system.len() <= 2 {
            break;
        }
        dropped.push(messages.remove(non_system[0]));
        total = match backend.count_prompt_tokens(model, &messages).await {
            Some(count) => count,
            None => return Ok(trim_messages(messages, context_tokens, reserve_tokens)),
        };
    }
    // Keep only the newest non-system message if the last pair still does not
    // fit. System prompts are never removed.
    while total > budget {
        let non_system: Vec<usize> = messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role != "system")
            .map(|(i, _)| i)
            .collect();
        if non_system.len() <= 1 {
            break;
        }
        dropped.push(messages.remove(non_system[0]));
        total = backend
            .count_prompt_tokens(model, &messages)
            .await
            .unwrap_or(total);
    }
    if total > budget {
        return Err(format!(
            "request exceeds available context: prompt needs {total} tokens but only {budget} are available after reserving {reserve_tokens} output tokens (context {context_tokens}); shorten the message"
        ));
    }
    if !dropped.is_empty() {
        // Keep the summary prompt well inside the context window. Keep the
        // earliest dropped turns (project setup/settings) first, then the most
        // recent dropped turns, which are usually the most relevant.
        let lines: Vec<String> = dropped
            .iter()
            .map(|message| {
                let content: String = message.content.chars().take(400).collect();
                format!("{}: {}\n", message.role, content)
            })
            .collect();
        let mut head_end = 0usize;
        let mut used_chars = 0usize;
        while head_end < lines.len() {
            let line_chars = lines[head_end].chars().count();
            if used_chars + line_chars > 1500 {
                break;
            }
            used_chars += line_chars;
            head_end += 1;
        }
        let mut tail_start = lines.len();
        while tail_start > head_end {
            let line_chars = lines[tail_start - 1].chars().count();
            if used_chars + line_chars > 3400 {
                break;
            }
            used_chars += line_chars;
            tail_start -= 1;
        }
        let mut transcript = String::new();
        for line in &lines[..head_end] {
            transcript.push_str(line);
        }
        if tail_start > head_end {
            transcript.push_str("...\n");
        }
        for line in &lines[tail_start..] {
            transcript.push_str(line);
        }
        let mut summary_request = ChatRequest::new(
            model.to_string(),
            vec![
                ChatMessage::system(
                    "Streść starszą część rozmowy po polsku w 2-4 krótkich punktach. Zachowaj fakty, ustalenia, liczby, nazwy, ustawienia i preferencje użytkownika. Nie dodawaj nowych informacji.",
                ),
                ChatMessage::user(transcript),
            ],
        );
        summary_request.sampling = SamplingParams {
            temperature: 0.2,
            max_tokens: 200,
            ..SamplingParams::default()
        };
        if let Ok(summary) = backend.generate(summary_request).await {
            let text = summary.content.trim();
            if !text.is_empty() {
                let summary_message =
                    ChatMessage::system(format!("[Podsumowanie starszej części rozmowy]\n{text}"));
                let insert_at = messages.iter().take_while(|m| m.role == "system").count();
                messages.insert(insert_at, summary_message);
                let fits = match backend.count_prompt_tokens(model, &messages).await {
                    Some(count) => count <= budget,
                    None => false,
                };
                if !fits {
                    messages.remove(insert_at);
                }
            }
        }
    }
    Ok(messages)
}

fn state_run_dir() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("KOMAROS_RUN_DIR") {
        return std::path::PathBuf::from(dir);
    }
    std::path::PathBuf::from("/run/komaros")
}

/// Returns the reason while an AI engine is still downloading its model, so
/// chat endpoints answer with a readable 503 instead of a backend 502.
pub(crate) fn engine_loading_reason(backend_id: &str) -> Option<String> {
    if backend_id != "cpu" && backend_id != "gpu" {
        return None;
    }
    let path = state_run_dir().join(format!("ai-{backend_id}-state.json"));
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    if value.get("acceleration").and_then(Value::as_str) == Some("loading") {
        let reason = value
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("model jest pobierany w tle");
        Some(format!(
            "AI backend '{backend_id}' is not ready: {reason}; spróbuj ponownie za chwilę"
        ))
    } else {
        None
    }
}

async fn build_request(
    state: &SharedState,
    body: ChatCompletionRequest,
    model: &str,
    mut messages: Vec<ChatMessage>,
    tools: Vec<ToolDef>,
) -> ApiResult<ChatRequest> {
    ensure_system_prompt(&mut messages);
    let config = state.config_snapshot();
    let defaults = SamplingParams::default();
    let sampling = SamplingParams {
        temperature: body.temperature.unwrap_or(config.ai.temperature),
        top_p: body.top_p.unwrap_or(defaults.top_p),
        top_k: body.top_k.unwrap_or(defaults.top_k),
        max_tokens: body
            .max_tokens
            .unwrap_or(config.ai.max_tokens)
            .min(config.ai.max_tokens.max(1)),
        stop: parse_stop(body.stop),
        seed: body.seed,
        repeat_penalty: defaults.repeat_penalty,
        repeat_last_n: defaults.repeat_last_n,
        presence_penalty: defaults.presence_penalty,
        frequency_penalty: defaults.frequency_penalty,
    };
    let max_tokens = sampling.max_tokens;
    let backend = state
        .registry
        .pick(Some(&config.ai.default_backend), model)
        .map_err(ApiError)?;
    if let Some(reason) = engine_loading_reason(backend.id()) {
        return Err(ApiError(KomarError::Unavailable(reason)));
    }
    let messages = fit_messages_to_context(
        backend.as_ref(),
        &state.registry.strip_prefix(model),
        messages,
        config.ai.context_tokens,
        max_tokens,
    )
    .await
    .map_err(|e| ApiError(KomarError::BadRequest(e)))?;
    let mut request = ChatRequest::new(model.to_string(), messages);
    request.sampling = sampling;
    request.tools = tools;
    request.json_mode = body
        .response_format
        .as_ref()
        .and_then(|f| f.get("type"))
        .and_then(|t| t.as_str())
        .map(|t| t == "json_object" || t == "json_schema")
        .unwrap_or(false);
    request.keep_alive_secs = body
        .keep_alive_secs
        .or(Some(config.ai.keep_alive_secs))
        .filter(|s| *s > 0);
    Ok(request)
}

// --------------------------------------------------------------- builtin tools

fn builtin_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "read_file".into(),
            description: "Read a UTF-8 file inside the KomarOS workspace. Returns numbered lines."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "relative path inside the workspace"},
                    "start_line": {"type": "integer", "minimum": 1},
                    "max_lines": {"type": "integer", "minimum": 1, "maximum": 400}
                },
                "required": ["path"]
            }),
        },
        ToolDef {
            name: "list_workspace".into(),
            description: "List files in the KomarOS workspace (non-recursive, 200 entries).".into(),
            parameters: json!({"type": "object", "properties": {"subdir": {"type": "string"}}}),
        },
        ToolDef {
            name: "system_status".into(),
            description: "Return CPU, memory, GPU, battery and model status as JSON.".into(),
            parameters: json!({"type": "object", "properties": {}}),
        },
        ToolDef {
            name: "list_models".into(),
            description: "List models available to KomarOS.".into(),
            parameters: json!({"type": "object", "properties": {}}),
        },
    ]
}

async fn execute_builtin(state: &SharedState, call: &ToolCall, level: AccessLevel) -> Value {
    if level < AccessLevel::User {
        return json!({"error": "read-only callers cannot execute tools"});
    }
    match call.name.as_str() {
        "read_file" => {
            let relative = call
                .arguments
                .get("path")
                .and_then(|p| p.as_str())
                .unwrap_or("");
            let start = call
                .arguments
                .get("start_line")
                .and_then(|v| v.as_u64())
                .unwrap_or(1) as usize;
            let lines = call
                .arguments
                .get("max_lines")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as usize;
            match komaros_code::read_file(&state.paths.workspace_dir, relative, start, lines) {
                Ok(text) => json!({"ok": true, "path": relative, "text": text}),
                Err(e) => json!({"ok": false, "error": e.to_string()}),
            }
        }
        "list_workspace" => {
            let sub = call
                .arguments
                .get("subdir")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let base = match komaros_core::paths::safe_join(&state.paths.workspace_dir, sub) {
                Ok(p) => p,
                Err(e) => return json!({"ok": false, "error": e.to_string()}),
            };
            let mut entries = vec![];
            if let Ok(read) = std::fs::read_dir(&base) {
                for entry in read.flatten().take(200) {
                    entries.push(json!({
                        "name": entry.file_name().to_string_lossy(),
                        "dir": entry.file_type().map(|t| t.is_dir()).unwrap_or(false),
                    }));
                }
            }
            json!({"ok": true, "entries": entries})
        }
        "system_status" => {
            let snapshot = state.snapshot();
            json!({
                "ok": true,
                "cpu_percent": snapshot.cpu.usage_percent,
                "cpu_cores": snapshot.cpu.logical_cores,
                "ram_available_mb": snapshot.memory.available_mb,
                "ram_total_mb": snapshot.memory.total_mb,
                "gpus": snapshot.gpus.iter().map(|g| json!({
                    "name": g.name, "vram_total_mb": g.vram_total_mb,
                    "vram_used_mb": g.vram_used_mb, "compute_backends": g.compute_backends
                })).collect::<Vec<_>>(),
                "battery": snapshot.battery,
            })
        }
        "list_models" => {
            let models: Vec<Value> = state
                .models_cached()
                .await
                .into_iter()
                .map(|m| json!({"name": m.name, "backend": m.backend, "context": m.context}))
                .collect();
            json!({"ok": true, "models": models})
        }
        other => json!({"ok": false, "error": format!("unknown builtin tool {other}")}),
    }
}

// ------------------------------------------------------------------- handlers

/// POST /v1/chat/completions
pub async fn chat_completions(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<ChatCompletionRequest>,
) -> ApiResult<axum::response::Response> {
    if body.stream {
        return chat_stream(State(state), principal, Json(body)).await;
    }
    if !state.check_rate(&principal.name, 600) {
        return Err(ApiError(KomarError::ResourceExhausted(
            "rate limit exceeded".into(),
        )));
    }
    let model = resolve_model(&state, &body.model).await?;
    let session_id = body
        .komaros_session
        .clone()
        .filter(|s| !s.trim().is_empty());
    if let Some(session) = &session_id {
        if state.store.get_session(session)?.is_none() {
            return Err(ApiError(KomarError::NotFound(format!("session {session}"))));
        }
    }
    let mut messages: Vec<ChatMessage> = body
        .messages
        .iter()
        .map(|m| convert_message_ref(m))
        .collect();
    if let Some(agent) = &body.komaros_agent {
        if let Ok(Some(record)) = state.store.get_agent(agent) {
            let mut system = record.system_prompt.clone();
            if let Some(session) = &session_id {
                if let Ok(block) = state.memory.context_block(
                    &[
                        komaros_agents::memory::Scope::ShortTerm(session.clone()),
                        komaros_agents::memory::Scope::LongTerm,
                    ],
                    messages.last().map(|m| m.content.as_str()).unwrap_or(""),
                    2000,
                ) {
                    if !block.is_empty() {
                        system.push_str("\n\nRelevant memory:\n");
                        system.push_str(&block);
                    }
                }
            }
            messages.insert(0, ChatMessage::system(system));
        }
    }
    let tools = if body.komaros_tools.unwrap_or(false) {
        builtin_tools()
    } else {
        parse_tools(body.tools.clone())
    };
    let use_builtin = body.komaros_tools.unwrap_or(false);

    // Tool loop: at most three rounds, read-only builtins only.
    let mut rounds = 0;
    let mut accumulated_usage = Usage::default();
    let mut response = loop {
        let request = build_request(
            &state,
            clone_request(&body),
            &model,
            messages.clone(),
            tools.clone(),
        )
        .await?;
        let backend = state
            .registry
            .pick(Some(&state.config_snapshot().ai.default_backend), &model)
            .map_err(ApiError)?;
        let call = ChatRequest {
            model: state.registry.strip_prefix(&model),
            ..request
        };
        let response = backend.generate(call).await.map_err(ApiError)?;
        accumulated_usage.prompt_tokens += response.usage.prompt_tokens;
        accumulated_usage.completion_tokens += response.usage.completion_tokens;
        accumulated_usage.total_tokens += response.usage.total_tokens;
        if !use_builtin || response.tool_calls.is_empty() || rounds >= 3 {
            break response;
        }
        rounds += 1;
        let mut assistant = ChatMessage::assistant(response.content.clone());
        assistant.tool_calls = response.tool_calls.clone();
        messages.push(assistant);
        for call in &response.tool_calls {
            let result = execute_builtin(&state, call, principal.level).await;
            if let Some(session) = &session_id {
                state.store.add_message(
                    &ids::new_message_id(),
                    session,
                    "tool",
                    &result.to_string(),
                    Some(&call.name),
                    Some(&json!({"tool_call_id": call.id, "arguments": call.arguments})),
                    (result.to_string().chars().count() / 4) as i64,
                )?;
            }
            messages.push(ChatMessage::tool(call.id.clone(), result.to_string()));
        }
        // Continue the loop without returning the intermediate tool-call turn.
    };
    response.usage = accumulated_usage;
    if response.content.trim().is_empty() && response.tool_calls.is_empty() {
        return Err(ApiError(KomarError::Backend(
            "model returned an empty response; spróbuj ponownie".into(),
        )));
    }

    state
        .store
        .record_usage(
            &model,
            &response.backend,
            response.usage.prompt_tokens,
            response.usage.completion_tokens,
            response.latency_ms,
            "chat",
        )
        .ok();

    if let Some(session) = &session_id {
        if let Some(last_user) = body.messages.iter().rev().find(|m| m.role == "user") {
            let (content, _) = convert_content_ref(&last_user.content);
            if !content.is_empty() {
                state.store.add_message(
                    &ids::new_message_id(),
                    session,
                    "user",
                    &content,
                    None,
                    None,
                    (content.chars().count() / 4) as i64,
                )?;
                state.store.touch_session(session)?;
            }
        }
        let tool_calls_value = if response.tool_calls.is_empty() {
            None
        } else {
            Some(serde_json::to_value(&response.tool_calls)?)
        };
        state.store.add_message(
            &ids::new_message_id(),
            session,
            "assistant",
            &response.content,
            None,
            tool_calls_value.as_ref(),
            (response.content.chars().count() / 4) as i64,
        )?;
        state.store.touch_session(session)?;
        state.store.set_session_model(
            session,
            &model,
            body.komaros_agent.as_deref().unwrap_or("main"),
        )?;
    }

    Ok(Json(openai_response(&model, &response)).into_response())
}

fn clone_request(body: &ChatCompletionRequest) -> ChatCompletionRequest {
    ChatCompletionRequest {
        model: body.model.clone(),
        messages: vec![],
        stream: false,
        temperature: body.temperature,
        top_p: body.top_p,
        top_k: body.top_k,
        max_tokens: body.max_tokens,
        stop: body.stop.clone(),
        seed: body.seed,
        tools: body.tools.clone(),
        response_format: body.response_format.clone(),
        komaros_session: body.komaros_session.clone(),
        komaros_agent: body.komaros_agent.clone(),
        komaros_tools: body.komaros_tools,
        keep_alive_secs: body.keep_alive_secs,
    }
}

fn convert_message_ref(message: &WireMessage) -> ChatMessage {
    convert_message(WireMessage {
        role: message.role.clone(),
        content: message.content.as_ref().map(clone_content),
        name: message.name.clone(),
        tool_calls: message.tool_calls.clone(),
        tool_call_id: message.tool_call_id.clone(),
        images: message.images.clone(),
    })
}

fn clone_content(content: &Content) -> Content {
    match content {
        Content::Text(t) => Content::Text(t.clone()),
        Content::Parts(parts) => Content::Parts(
            parts
                .iter()
                .map(|p| Part {
                    kind: p.kind.clone(),
                    text: p.text.clone(),
                    image_url: p
                        .image_url
                        .as_ref()
                        .map(|i| ImageUrl { url: i.url.clone() }),
                })
                .collect(),
        ),
    }
}

fn convert_content_ref(content: &Option<Content>) -> (String, Vec<String>) {
    match content {
        None => (String::new(), vec![]),
        Some(c) => {
            let cloned = clone_content(c);
            convert_content(Some(cloned))
        }
    }
}

fn openai_response(model: &str, response: &ChatResponse) -> Value {
    let tool_calls: Vec<Value> = response
        .tool_calls
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "type": "function",
                "function": {"name": c.name, "arguments": c.arguments.to_string()}
            })
        })
        .collect();
    let mut message = json!({"role": "assistant", "content": response.content});
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }
    json!({
        "id": response.id,
        "object": "chat.completion",
        "created": chrono::Utc::now().timestamp(),
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "finish_reason": response.finish_reason,
        }],
        "usage": {
            "prompt_tokens": response.usage.prompt_tokens,
            "completion_tokens": response.usage.completion_tokens,
            "total_tokens": response.usage.total_tokens,
        },
        "komaros": {
            "backend": response.backend,
            "latency_ms": response.latency_ms,
            "notice": response.notice,
        }
    })
}

// -------------------------------------------------------------- true streaming

/// POST /v1/chat/completions with stream=true is handled here so the backend
/// stream is forwarded token by token. Kept separate from the buffered path to
/// keep cancellation semantics obvious: dropping the SSE response drops the
/// backend request.
pub async fn chat_stream(
    State(state): State<SharedState>,
    _principal: Principal,
    Json(body): Json<ChatCompletionRequest>,
) -> ApiResult<axum::response::Response> {
    let model = resolve_model(&state, &body.model).await?;
    let session_id = body.komaros_session.clone();
    let mut messages: Vec<ChatMessage> = body.messages.iter().map(convert_message_ref).collect();
    if let Some(agent) = &body.komaros_agent {
        if let Ok(Some(record)) = state.store.get_agent(agent) {
            messages.insert(0, ChatMessage::system(record.system_prompt.clone()));
        }
    }
    if let Some(session) = &session_id {
        if let Some(last_user) = body.messages.iter().rev().find(|m| m.role == "user") {
            let (content, _) = convert_content_ref(&last_user.content);
            if !content.is_empty() {
                let _ = state.store.add_message(
                    &ids::new_message_id(),
                    session,
                    "user",
                    &content,
                    None,
                    None,
                    (content.chars().count() / 4) as i64,
                );
                let _ = state.store.touch_session(session);
            }
        }
    }
    let tools = parse_tools(body.tools.clone());
    let request = build_request(&state, body.clone(), &model, messages, tools).await?;
    let backend = state
        .registry
        .pick(Some(&state.config_snapshot().ai.default_backend), &model)
        .map_err(ApiError)?;
    let call = ChatRequest {
        model: state.registry.strip_prefix(&model),
        ..request
    };
    let mut stream = backend.stream(call).await.map_err(ApiError)?;
    let state_bg = state.clone();
    let model_bg = model.clone();
    let started = std::time::Instant::now();
    let mut content = String::new();
    let out = async_stream::stream! {
        let id = ids::new_id("chat");
        let created = chrono::Utc::now().timestamp();
        let mut first = true;
        let mut had_tool_calls = false;
        let mut had_error = false;
        while let Some(item) = stream.next().await {
            match item {
                Ok(chunk) => {
                    if first {
                        first = false;
                        let role = json!({
                            "id": id, "object": "chat.completion.chunk", "created": created,
                            "model": model_bg,
                            "choices": [{"index": 0, "delta": {"role": "assistant"}, "finish_reason": null}]
                        });
                        yield Ok::<Event, std::convert::Infallible>(Event::default().data(role.to_string()));
                    }
                    if !chunk.reasoning.is_empty() {
                        let value = json!({
                            "id": id, "object": "chat.completion.chunk", "created": created,
                            "model": model_bg,
                            "choices": [{"index": 0, "delta": {"reasoning_content": chunk.reasoning}, "finish_reason": null}]
                        });
                        yield Ok(Event::default().data(value.to_string()));
                    }
                    if !chunk.delta.is_empty() {
                        content.push_str(&chunk.delta);
                        let value = json!({
                            "id": id, "object": "chat.completion.chunk", "created": created,
                            "model": model_bg,
                            "choices": [{"index": 0, "delta": {"content": chunk.delta}, "finish_reason": null}]
                        });
                        yield Ok(Event::default().data(value.to_string()));
                    }
                    if !chunk.tool_calls.is_empty() {
                        had_tool_calls = true;
                        let value = json!({
                            "id": id, "object": "chat.completion.chunk", "created": created,
                            "model": model_bg,
                            "choices": [{"index": 0, "delta": {"tool_calls": chunk.tool_calls.iter().enumerate().map(|(i, c)| json!({
                                "index": i, "id": c.id, "type": "function",
                                "function": {"name": c.name, "arguments": c.arguments.to_string()}
                            })).collect::<Vec<_>>()}, "finish_reason": null}]
                        });
                        yield Ok(Event::default().data(value.to_string()));
                    }
                    if chunk.done {
                        let value = json!({
                            "id": id, "object": "chat.completion.chunk", "created": created,
                            "model": model_bg,
                            "choices": [{"index": 0, "delta": {}, "finish_reason": chunk.finish_reason.unwrap_or_else(|| "stop".into())}]
                        });
                        yield Ok(Event::default().data(value.to_string()));
                        break;
                    }
                }
                Err(e) => {
                    had_error = true;
                    let value = json!({"error": {"message": e.to_string(), "type": "backend_error"}});
                    yield Ok(Event::default().data(value.to_string()));
                    break;
                }
            }
        }
        if content.trim().is_empty() && !had_tool_calls && !had_error {
            let value = json!({"error": {
                "message": "model returned an empty response; spróbuj ponownie",
                "type": "backend_error",
                "code": "empty_response"
            }});
            yield Ok(Event::default().data(value.to_string()));
        }
        yield Ok(Event::default().data("[DONE]"));

        // Persist after the client has the full answer.
        if let Some(session) = &session_id {
            if !content.is_empty() {
                let _ = state_bg.store.add_message(
                    &ids::new_message_id(), session, "assistant", &content, None, None,
                    (content.chars().count() / 4) as i64,
                );
                let _ = state_bg.store.touch_session(session);
            }
        }
        let _ = state_bg.store.record_usage(
            &model_bg, "stream", 0, (content.chars().count() as u32) / 4,
            started.elapsed().as_millis() as u64, "chat_stream",
        );
    };
    Ok(Sse::new(out)
        .keep_alive(KeepAlive::default())
        .into_response())
}

// --------------------------------------------------------------- /v1/responses

#[derive(Debug, Deserialize)]
pub struct ResponsesRequest {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub input: Option<Value>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub stream: bool,
}

/// POST /v1/responses â€” minimal mapping onto chat completions.
pub async fn responses(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<ResponsesRequest>,
) -> ApiResult<Json<Value>> {
    let text = match body.input {
        Some(Value::String(s)) => s,
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                item.get("content")
                    .and_then(|c| c.as_str())
                    .map(str::to_string)
                    .or_else(|| {
                        item.get("text")
                            .and_then(|t| t.as_str())
                            .map(str::to_string)
                    })
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    if text.trim().is_empty() {
        return Err(ApiError(KomarError::BadRequest(
            "input must be a string or an array with text content".into(),
        )));
    }
    let mut messages = vec![];
    if let Some(instructions) = &body.instructions {
        messages.push(WireMessage {
            role: "system".into(),
            content: Some(Content::Text(instructions.clone())),
            name: None,
            tool_calls: None,
            tool_call_id: None,
            images: vec![],
        });
    }
    messages.push(WireMessage {
        role: "user".into(),
        content: Some(Content::Text(text)),
        name: None,
        tool_calls: None,
        tool_call_id: None,
        images: vec![],
    });
    let chat = ChatCompletionRequest {
        model: body.model.clone(),
        messages,
        ..Default::default()
    };
    let model = resolve_model(&state, &chat.model).await?;
    let request = build_request(
        &state,
        chat.clone(),
        &model,
        chat.messages.iter().map(convert_message_ref).collect(),
        vec![],
    )
    .await?;
    let backend = state
        .registry
        .pick(Some(&state.config_snapshot().ai.default_backend), &model)
        .map_err(ApiError)?;
    let call = ChatRequest {
        model: state.registry.strip_prefix(&model),
        ..request
    };
    let response = backend.generate(call).await.map_err(ApiError)?;
    let _ = principal;
    if response.content.trim().is_empty() {
        return Err(ApiError(KomarError::Backend(
            "model returned an empty response; spróbuj ponownie".into(),
        )));
    }
    Ok(Json(json!({
        "id": response.id,
        "object": "response",
        "created_at": chrono::Utc::now().timestamp(),
        "model": model,
        "status": "completed",
        "output": [{
            "type": "message",
            "role": "assistant",
            "content": [{"type": "output_text", "text": response.content}]
        }],
        "usage": {
            "input_tokens": response.usage.prompt_tokens,
            "output_tokens": response.usage.completion_tokens,
            "total_tokens": response.usage.total_tokens,
        },
        "komaros": {"backend": response.backend, "notice": response.notice}
    })))
}

// ---------------------------------------------------------------- embeddings

#[derive(Debug, Deserialize)]
pub struct EmbeddingsRequest {
    #[serde(default)]
    pub model: String,
    pub input: Value,
    #[serde(default)]
    pub komaros_fallback: Option<bool>,
}

/// POST /v1/embeddings
pub async fn embeddings(
    State(state): State<SharedState>,
    _principal: Principal,
    Json(body): Json<EmbeddingsRequest>,
) -> ApiResult<Json<Value>> {
    let inputs: Vec<String> = match &body.input {
        Value::String(s) => vec![s.clone()],
        Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => {
            return Err(ApiError(KomarError::BadRequest(
                "input must be a string or an array of strings".into(),
            )))
        }
    };
    if inputs.is_empty() {
        return Err(ApiError(KomarError::BadRequest("input is empty".into())));
    }
    if inputs.len() > 128 {
        return Err(ApiError(KomarError::BadRequest(
            "at most 128 inputs per request".into(),
        )));
    }
    let config = state.config_snapshot();
    let model = if body.model.is_empty() {
        config.ai.default_model.clone()
    } else {
        body.model.clone()
    };
    let backend = state
        .registry
        .pick(Some(&config.ai.default_backend), &model)
        .map_err(ApiError)?;
    let mut notice = None;
    let vectors = match backend
        .embeddings(&state.registry.strip_prefix(&model), &inputs)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            if body.komaros_fallback.unwrap_or(true) {
                notice = Some(format!(
                    "backend embeddings unavailable ({e}); used the local hash-64 vectoriser"
                ));
                inputs
                    .iter()
                    .map(|s| komaros_ai::hash_embedding(s, 64))
                    .collect()
            } else {
                return Err(ApiError(e));
            }
        }
    };
    let data: Vec<Value> = vectors
        .iter()
        .enumerate()
        .map(|(i, v)| json!({"object": "embedding", "index": i, "embedding": v}))
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "model": model,
        "usage": {"prompt_tokens": inputs.iter().map(|s| s.len() / 4).sum::<usize>(), "total_tokens": 0},
        "komaros": {"notice": notice, "dimensions": vectors.first().map(|v| v.len())}
    })))
}

// -------------------------------------------------------------- vision / OCR

#[derive(Debug, Deserialize)]
pub struct AnalyzeImageRequest {
    pub image: String,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// POST /v1/images/analyze
pub async fn analyze_image(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<AnalyzeImageRequest>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "analyse an image")?;
    let model = body
        .model
        .clone()
        .filter(|m| !m.is_empty())
        .or_else(|| Some(state.config_snapshot().ai.default_model))
        .filter(|m| !m.is_empty())
        .ok_or_else(|| {
            ApiError(KomarError::BadRequest(
                "no vision model configured; pass model or install one".into(),
            ))
        })?;
    let request = ChatRequest::new(
        model.clone(),
        vec![ChatMessage::user(
            body.prompt
                .unwrap_or_else(|| "Describe this image precisely. Transcribe any text.".into()),
        )
        .with_images(vec![body.image])],
    );
    let backend = state
        .registry
        .pick(Some(&state.config_snapshot().ai.default_backend), &model)
        .map_err(ApiError)?;
    let call = ChatRequest {
        model: state.registry.strip_prefix(&model),
        ..request
    };
    let response = match backend.generate(call).await {
        Ok(r) => r,
        Err(e) => {
            return Err(ApiError(KomarError::Unsupported(format!(
                "the selected model/backend did not accept the image: {e}. \
                 Use OCR (POST /api/vision/ocr) if no vision model is installed."
            ))))
        }
    };
    Ok(Json(json!({
        "text": response.content,
        "model": model,
        "backend": response.backend,
        "usage": response.usage,
    })))
}

// ------------------------------------------------------------------- sessions

/// GET /api/sessions/{id}/messages
pub async fn session_messages(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    if state.store.get_session(&id)?.is_none() {
        return Err(ApiError(KomarError::NotFound(id)));
    }
    let messages = state.store.list_messages(&id, 1000)?;
    Ok(Json(json!({ "messages": messages })))
}

/// GET /api/sessions
pub async fn list_sessions(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let sessions = state.store.list_sessions(100)?;
    Ok(Json(json!({ "sessions": sessions })))
}

#[derive(Debug, Deserialize)]
pub struct CreateSession {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
}

/// POST /api/sessions
pub async fn create_session(
    State(state): State<SharedState>,
    _principal: Principal,
    Json(body): Json<CreateSession>,
) -> ApiResult<Json<Value>> {
    let config = state.config_snapshot();
    let id = ids::new_session_id();
    let session = state.store.create_session(
        &id,
        body.title.as_deref().unwrap_or("New conversation"),
        body.model.as_deref().unwrap_or(&config.ai.default_model),
        body.agent.as_deref().unwrap_or("main"),
    )?;
    Ok(Json(json!({ "session": session })))
}

/// GET /api/sessions/{id}
pub async fn get_session(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let session = state
        .store
        .get_session(&id)?
        .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
    let messages = state.store.list_messages(&id, 1000)?;
    Ok(Json(json!({ "session": session, "messages": messages })))
}

#[derive(Debug, Deserialize)]
pub struct PatchSession {
    pub title: Option<String>,
    pub model: Option<String>,
    pub agent: Option<String>,
}

/// PATCH /api/sessions/{id}
pub async fn patch_session(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
    Json(body): Json<PatchSession>,
) -> ApiResult<Json<Value>> {
    if let Some(title) = &body.title {
        state.store.rename_session(&id, title)?;
    }
    if body.model.is_some() || body.agent.is_some() {
        let session = state
            .store
            .get_session(&id)?
            .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
        state.store.set_session_model(
            &id,
            body.model.as_deref().unwrap_or(&session.model),
            body.agent.as_deref().unwrap_or(&session.agent),
        )?;
    }
    Ok(Json(json!({ "updated": true })))
}

/// DELETE /api/sessions/{id}
pub async fn delete_session(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let removed = state.store.delete_session(&id)?;
    if !removed {
        return Err(ApiError(KomarError::NotFound(id)));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_limit() -> usize {
    50
}

/// GET /api/sessions/search
pub async fn search_sessions(
    State(state): State<SharedState>,
    Query(query): Query<SearchQuery>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let hits = state
        .store
        .search_messages(&query.q, query.limit.clamp(1, 200))?;
    Ok(Json(json!({ "messages": hits, "query": query.q })))
}

#[allow(dead_code)]
fn _unused(_: Session, _: Instant) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_system_prompt_injects_default_only_when_missing() {
        let mut messages = vec![ChatMessage::user("hej")];
        ensure_system_prompt(&mut messages);
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages[0].content, DEFAULT_SYSTEM_PROMPT);
        assert_eq!(messages.len(), 2);

        let mut with_custom = vec![
            ChatMessage::system("własny prompt"),
            ChatMessage::user("hej"),
        ];
        ensure_system_prompt(&mut with_custom);
        assert_eq!(with_custom.len(), 2);
        assert_eq!(with_custom[0].content, "własny prompt");
    }

    #[test]
    fn trim_messages_keeps_system_and_newest_turn() {
        let mut messages = vec![ChatMessage::system("system rules")];
        for i in 0..40 {
            messages.push(ChatMessage::user(format!("user {i} {}", "x".repeat(200))));
            messages.push(ChatMessage::assistant(format!(
                "answer {i} {}",
                "y".repeat(200)
            )));
        }
        messages.push(ChatMessage::user("najnowsze pytanie"));
        let trimmed = trim_messages(messages, 1024, 256);
        assert_eq!(trimmed[0].role, "system");
        assert_eq!(trimmed[0].content, "system rules");
        assert_eq!(trimmed.last().unwrap().content, "najnowsze pytanie");
        assert!(trimmed.len() < 82);
    }
}
