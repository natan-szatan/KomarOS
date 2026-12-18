//! Server Edition API under `/api/v1` and `/api/v1/openapi.json`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use base64::Engine;
use futures_util::StreamExt;
use komaros_ai::types::{ChatMessage, ChatRequest, SamplingParams};
use komaros_core::permissions::AccessLevel;
use komaros_core::KomarError;
use komaros_sys::server_power::{
    load_policy, read_battery_full, save_policy, BatteryController, BatteryLevel, BatteryPolicy,
    BatteryReading,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::chat::{engine_loading_reason, ensure_system_prompt, fit_messages_to_context};
use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

fn run_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("KOMAROS_RUN_DIR") {
        return PathBuf::from(dir);
    }
    let preferred = PathBuf::from("/run/komaros");
    if preferred.exists() || std::fs::create_dir_all(&preferred).is_ok() {
        preferred
    } else {
        std::env::temp_dir().join("komaros-run")
    }
}

fn gpu_engine_state() -> Value {
    let path = run_dir().join("ai-gpu-state.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            json!({
                "engine": "gpu",
                "acceleration": "unverified",
                "device": null,
                "vulkan": null,
                "note": "engine state file missing; acceleration is not claimed"
            })
        })
}

fn cpu_engine_state() -> Value {
    let path = run_dir().join("ai-cpu-state.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            json!({
                "engine": "cpu",
                "acceleration": "cpu",
                "model": "qwen2.5-1.5b-instruct",
                "threads": 4
            })
        })
}

// ---------------------------------------------------------------- chat API

#[derive(Debug, Deserialize)]
pub struct V1ChatMessage {
    pub role: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct V1ChatRequest {
    #[serde(default)]
    pub model: Option<String>,
    pub messages: Vec<V1ChatMessage>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub stream: Option<bool>,
}

async fn chat_for(
    state: &SharedState,
    principal: &Principal,
    backend_id: &str,
    body: V1ChatRequest,
) -> ApiResult<Response> {
    principal.require(AccessLevel::User, "chat")?;
    if body.messages.is_empty() {
        return Err(ApiError(KomarError::BadRequest(
            "messages must not be empty".into(),
        )));
    }
    let config = state.config_snapshot();
    let backend = state.registry.get(backend_id).ok_or_else(|| {
        ApiError(KomarError::Backend(format!(
            "AI backend '{backend_id}' is not configured; check /etc/komaros/server.toml"
        )))
    })?;
    let model = body
        .model
        .clone()
        .filter(|m| !m.trim().is_empty())
        .or_else(|| {
            let m = config.ai.default_model.clone();
            (!m.is_empty()).then_some(m)
        })
        .ok_or_else(|| {
            ApiError(KomarError::BadRequest(
                "no model selected; pass model or set ai.default_model".into(),
            ))
        })?;
    let mut messages: Vec<ChatMessage> = body
        .messages
        .into_iter()
        .map(|m| match m.role.as_str() {
            "system" => ChatMessage::system(m.content),
            "assistant" => ChatMessage::assistant(m.content),
            _ => ChatMessage::user(m.content),
        })
        .collect();
    ensure_system_prompt(&mut messages);
    let max_tokens = body
        .max_tokens
        .unwrap_or(config.ai.max_tokens)
        .min(config.ai.max_tokens.max(1));
    if let Some(reason) = engine_loading_reason(backend_id) {
        return Err(ApiError(KomarError::Unavailable(reason)));
    }
    let backend_model = state.registry.strip_prefix(&model);
    let messages = fit_messages_to_context(
        backend.as_ref(),
        &backend_model,
        messages,
        config.ai.context_tokens,
        max_tokens,
    )
    .await
    .map_err(|e| ApiError(KomarError::BadRequest(e)))?;
    let mut request = ChatRequest::new(backend_model, messages);
    request.sampling = SamplingParams {
        temperature: body.temperature.unwrap_or(config.ai.temperature),
        max_tokens,
        ..SamplingParams::default()
    };
    let engine = if backend_id == "gpu" {
        gpu_engine_state()
    } else {
        cpu_engine_state()
    };
    let acceleration = engine
        .get("acceleration")
        .and_then(Value::as_str)
        .unwrap_or(if backend_id == "gpu" {
            "unverified"
        } else {
            "cpu"
        })
        .to_string();

    if body.stream == Some(true) {
        let backend_name = backend_id.to_string();
        let model_name = model.clone();
        let mut stream = backend.stream(request).await.map_err(ApiError)?;
        let out = async_stream::stream! {
            let mut emitted_content = false;
            let mut had_error = false;
            while let Some(item) = stream.next().await {
                match item {
                    Ok(chunk) => {
                        if !chunk.delta.is_empty() || chunk.done {
                            if !chunk.delta.is_empty() {
                                emitted_content = true;
                            }
                            let delta = if chunk.delta.is_empty() {
                                json!({})
                            } else {
                                json!({"content": chunk.delta})
                            };
                            let finish_reason = if chunk.done {
                                chunk.finish_reason.clone().map(Value::String).unwrap_or(Value::Null)
                            } else {
                                Value::Null
                            };
                            let value = json!({
                                "object": "chat.completion.chunk",
                                "backend": backend_name.clone(),
                                "model": model_name.clone(),
                                "acceleration": acceleration.clone(),
                                "engine": engine.clone(),
                                "choices": [{
                                    "index": 0,
                                    "delta": delta,
                                    "finish_reason": finish_reason
                                }]
                            });
                            yield Ok::<_, std::convert::Infallible>(
                                Event::default().data(value.to_string())
                            );
                        }
                        if chunk.done {
                            break;
                        }
                    }
                    Err(e) => {
                        had_error = true;
                        let value = json!({
                            "error": {
                                "message": e.to_string(),
                                "type": "backend",
                                "code": "backend_error"
                            }
                        });
                        yield Ok(Event::default().data(value.to_string()));
                        break;
                    }
                }
            }
            if !emitted_content && !had_error {
                let value = json!({
                    "error": {
                        "message": "model returned an empty response; spróbuj ponownie",
                        "type": "backend",
                        "code": "empty_response"
                    }
                });
                yield Ok(Event::default().data(value.to_string()));
            }
            yield Ok(Event::default().data("[DONE]"));
        };
        return Ok(Sse::new(out)
            .keep_alive(KeepAlive::default())
            .into_response());
    }

    let started = std::time::Instant::now();
    let response = backend.generate(request).await.map_err(ApiError)?;
    if response.content.trim().is_empty() {
        return Err(ApiError(KomarError::Backend(
            "model returned an empty response; spróbuj ponownie".into(),
        )));
    }
    Ok(Json(json!({
        "object": "chat.completion",
        "backend": backend_id,
        "model": model,
        "acceleration": acceleration,
        "engine": engine,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": response.content},
            "finish_reason": "stop"
        }],
        "usage": response.usage,
        "latency_ms": started.elapsed().as_millis(),
        "timestamp": chrono::Utc::now().to_rfc3339(),
    }))
    .into_response())
}

/// POST /api/v1/chat/gpu
pub async fn chat_gpu(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<V1ChatRequest>,
) -> ApiResult<Response> {
    chat_for(&state, &principal, "gpu", body).await
}

/// POST /api/v1/chat/cpu
pub async fn chat_cpu(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<V1ChatRequest>,
) -> ApiResult<Response> {
    chat_for(&state, &principal, "cpu", body).await
}

// --------------------------------------------------------------- images API

/// POST /api/v1/images/generate — honest capability response.
pub async fn images_generate(
    principal: Principal,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "generate an image")?;
    let _ = body;
    Err(ApiError(KomarError::Unsupported(
        "UNSUPPORTED_CAPABILITY: local image generation is not available on this hardware. \
         A small diffusion model does not fit safely in 8 GB together with the chat models. \
         Configure an external image server and use its API instead."
            .into(),
    )))
}

/// GET /api/v1/images/models
pub async fn images_models(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let models = state.models_cached().await;
    let vision: Vec<Value> = models
        .iter()
        .filter(|m| {
            m.capabilities
                .iter()
                .any(|c| c == "vision" || c == "image" || c == "multimodal")
        })
        .map(|m| json!({"name": m.name, "backend": m.backend, "capabilities": m.capabilities}))
        .collect();
    Ok(Json(json!({
        "vision_models": vision,
        "image_generation": {
            "supported": false,
            "reason": "no local generation model is bundled for 8 GB RAM; external server may be used",
            "capability": "UNSUPPORTED_CAPABILITY"
        }
    })))
}

// --------------------------------------------------------------- system API

/// GET /api/v1/system
pub async fn system_status(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    let config = state.config_snapshot();
    Ok(Json(json!({
        "product": komaros_core::PRODUCT,
        "version": komaros_core::VERSION,
        "edition": "server",
        "hostname": snap.hostname,
        "os": snap.os,
        "kernel": snap.kernel,
        "uptime_secs": snap.uptime_secs,
        "cpu": snap.cpu,
        "memory": snap.memory,
        "gpus": snap.gpus,
        "battery": snap.battery,
        "storage": snap.disks,
        "network": snap.network,
        "load_average": snap.load_average,
        "api": {"bind": config.server.bind, "port": config.server.port, "auth_required": config.security.require_auth},
        "engines": {
            "cpu": cpu_engine_state(),
            "gpu": gpu_engine_state(),
        },
        "jobs": crate::job_monitor::build_snapshot(&state),
        "taken_at": snap.taken_at,
    })))
}

/// GET /api/v1/system/cpu
pub async fn system_cpu(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    Ok(Json(json!({
        "cpu": snap.cpu,
        "load_average": snap.load_average,
        "temperature_c": snap.cpu.temperature_c,
        "threads": snap.cpu.logical_cores,
    })))
}

/// GET /api/v1/system/ram
pub async fn system_ram(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    Ok(Json(json!({ "memory": snap.memory })))
}

/// GET /api/v1/system/gpu
pub async fn system_gpu(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    let detection = komaros_sys::gpu::detect();
    Ok(Json(json!({
        "gpus": snap.gpus,
        "probes": detection.probes,
        "notes": detection.notes,
        "engine": gpu_engine_state(),
        "vulkaninfo": komaros_sys::util::run_command("vulkaninfo", &["--summary"], Duration::from_secs(5)).stdout.lines().take(20).collect::<Vec<_>>(),
        "rocm": std::path::Path::new("/opt/rocm").exists()
    })))
}

/// GET /api/v1/system/temperatures
pub async fn system_temperatures(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    let gpu_temps: Vec<Value> = snap
        .gpus
        .iter()
        .map(|g| json!({"index": g.index, "name": g.name, "temperature_c": g.temperature_c}))
        .collect();
    Ok(Json(json!({
        "cpu_temperature_c": snap.cpu.temperature_c,
        "gpu": gpu_temps,
        "max_c": snap.hottest_celsius(),
        "battery_temperature_c": snap.battery.temperature_c,
    })))
}

/// GET /api/v1/system/storage
pub async fn system_storage(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    let io = komaros_sys::util::run_command("cat", &["/proc/diskstats"], Duration::from_secs(2));
    Ok(Json(json!({
        "disks": snap.disks,
        "diskstats_available": io.success,
    })))
}

/// GET /api/v1/system/network
pub async fn system_network_api(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let snap = state.snapshot();
    Ok(Json(json!({
        "hostname": snap.hostname,
        "interfaces": snap.network.interfaces,
        "tailscale": snap.network.tailscale,
    })))
}

// -------------------------------------------------------------- battery API

fn read_events(limit: usize) -> Vec<Value> {
    let path = run_dir().join("battery-events.jsonl");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return vec![];
    };
    let mut events: Vec<Value> = raw
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    if events.len() > limit {
        events.drain(0..events.len() - limit);
    }
    events
}

fn battery_snapshot() -> Value {
    let state_path = run_dir().join("battery-state.json");
    if let Ok(raw) = std::fs::read_to_string(&state_path) {
        if let Ok(mut value) = serde_json::from_str::<Value>(&raw) {
            if let Some(obj) = value.as_object_mut() {
                obj.insert("events_total".into(), json!(read_events(usize::MAX).len()));
            }
            return value;
        }
    }
    let mut reading = read_battery_full();
    let policy = load_policy(&crate::battery::policy_file(&run_dir()));
    let mut controller = BatteryController::new(policy.clone());
    let decision = controller.update(&reading);
    reading.unavailable_fields();
    json!({
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "manager_running": false,
        "battery": reading,
        "level": decision.level,
        "level_label": decision.level.profile_label(),
        "previous_level": decision.previous,
        "next_threshold": policy.next_threshold(decision.level),
        "policy": policy,
        "shutdown_scheduled": false,
        "shutdown_deadline": null,
        "services": [],
        "events_total": 0,
        "note": "komaros-battery-manager.service is not writing state; live reading shown"
    })
}

/// GET /api/v1/battery
pub async fn battery_get(
    State(_state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    Ok(Json(battery_snapshot()))
}

/// GET /api/v1/battery/policy
pub async fn battery_policy_get(
    State(_state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let policy = load_policy(&crate::battery::policy_file(&run_dir()));
    Ok(Json(json!({ "policy": policy })))
}

/// PUT /api/v1/battery/policy
pub async fn battery_policy_put(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<BatteryPolicy>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "change battery policy")?;
    body.validate()
        .map_err(|e| ApiError(KomarError::BadRequest(e)))?;
    let run = run_dir();
    std::fs::create_dir_all(&run)
        .map_err(|e| ApiError(KomarError::Internal(format!("run dir: {e}"))))?;
    crate::battery::write_policy_override(&run, &body)
        .map_err(|e| ApiError(KomarError::Internal(format!("policy write: {e}"))))?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "battery.policy.update",
        "battery.toml",
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "saved": true, "policy": body })))
}

/// POST /api/v1/battery/actions
pub async fn battery_actions(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "control battery actions")?;
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let allowed = [
        "stop_gpu",
        "start_gpu",
        "restart_services",
        "apply_policy",
        "cancel_shutdown",
        "shutdown_now",
    ];
    if !allowed.contains(&action.as_str()) {
        return Err(ApiError(KomarError::BadRequest(format!(
            "unknown battery action '{action}'; allowed: {}",
            allowed.join(", ")
        ))));
    }
    let run = run_dir();
    std::fs::create_dir_all(&run)
        .map_err(|e| ApiError(KomarError::Internal(format!("run dir: {e}"))))?;
    let request = json!({
        "action": action,
        "requested_at": chrono::Utc::now().to_rfc3339(),
        "requested_by": principal.name,
    });
    std::fs::write(
        run.join("battery-action.json"),
        serde_json::to_vec_pretty(&request)?,
    )?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "battery.action",
        action.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "queued": true, "action": action })))
}

/// GET /api/v1/battery/events
pub async fn battery_events(
    Query(query): Query<HashMap<String, String>>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let limit = query
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 1000);
    let events = read_events(limit);
    Ok(Json(json!({ "events": events, "count": events.len() })))
}

/// WS /api/v1/battery/stream
pub async fn battery_stream(
    ws: WebSocketUpgrade,
    State(_state): State<SharedState>,
    _principal: Principal,
) -> impl IntoResponse {
    ws.on_upgrade(run_battery_stream)
}

async fn run_battery_stream(mut socket: WebSocket) {
    loop {
        let state = battery_snapshot();
        let events = read_events(50);
        let msg = json!({
            "type": "battery.status",
            "state": state,
            "events": events,
        });
        if socket
            .send(Message::Text(msg.to_string().into()))
            .await
            .is_err()
        {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

// --------------------------------------------------------------- agents API

fn systemctl_active(unit: &str) -> bool {
    komaros_sys::util::run_command("systemctl", &["is-active", unit], Duration::from_secs(3))
        .stdout
        .trim()
        == "active"
}

fn agent_status(state: &SharedState, backend: &str) -> Value {
    let unit = format!("komaros-agent-{backend}.service");
    let active = systemctl_active(&unit);
    let heartbeat_path = run_dir().join("agents").join(format!("{backend}.json"));
    let heartbeat: Value = std::fs::read_to_string(&heartbeat_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let model = if backend == "gpu" {
        gpu_engine_state()
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("qwen3-1.7b-instruct")
            .to_string()
    } else {
        cpu_engine_state()
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("qwen3-1.7b-instruct")
            .to_string()
    };
    let jobs = crate::job_monitor::backend_snapshot(state, backend);
    let field = |key: &str, default: Value| jobs.get(key).cloned().unwrap_or(default);
    json!({
        "agent": backend,
        "service": unit,
        "status": if active { "running" } else { "stopped" },
        "active": active,
        "model": model,
        "heartbeat": heartbeat,
        "queue": field("queue", json!(0)),
        "running": field("running", json!(0)),
        "current_task": field("current_task", json!("")),
        "current_job": field("current_job", json!("")),
        "current_stage": field("current_stage", json!("")),
        "current_progress": field("current_progress", json!(0.0)),
        "jobs": jobs,
        "engine": if backend == "gpu" { gpu_engine_state() } else { cpu_engine_state() },
    })
}

/// GET /api/v1/agents
pub async fn agents_all(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "agents": [agent_status(&state, "gpu"), agent_status(&state, "cpu")]
    })))
}

/// GET /api/v1/agents/gpu
pub async fn agent_gpu(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    Ok(Json(agent_status(&state, "gpu")))
}

/// GET /api/v1/agents/cpu
pub async fn agent_cpu(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    Ok(Json(agent_status(&state, "cpu")))
}

/// GET /api/v1/agents/{backend}
pub async fn agent_one(
    Path(backend): Path<String>,
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    if backend != "gpu" && backend != "cpu" {
        return Err(ApiError(KomarError::NotFound(format!(
            "agent {backend}; use gpu or cpu"
        ))));
    }
    Ok(Json(agent_status(&state, &backend)))
}

/// GET /api/v1/agents/tasks
pub async fn agents_tasks(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let jobs = state.store.list_jobs(None, 200)?;
    let snapshot = crate::job_monitor::build_snapshot(&state);
    Ok(Json(json!({
        "tasks": jobs,
        "queue": snapshot.get("queue").cloned().unwrap_or(json!(0)),
        "running": snapshot.get("running").cloned().unwrap_or(json!(0)),
        "current": snapshot.get("current").cloned().unwrap_or(Value::Null),
        "current_task": snapshot.get("current_task").cloned().unwrap_or(json!("")),
        "by_backend": snapshot.get("by_backend").cloned().unwrap_or(json!({})),
    })))
}

async fn agent_control(state: &SharedState, backend: &str, action: &str) -> ApiResult<Json<Value>> {
    if backend != "gpu" && backend != "cpu" {
        return Err(ApiError(KomarError::NotFound(format!(
            "agent {backend}; use gpu or cpu"
        ))));
    }
    let unit = format!("komaros-agent-{backend}.service");
    let verb = if action == "start" { "start" } else { "stop" };
    let (unit2, verb2) = (unit.clone(), verb.to_string());
    let out = tokio::task::spawn_blocking(move || {
        komaros_sys::util::run_command(
            "systemctl",
            &[&verb2, &unit2, "--no-block"],
            Duration::from_secs(8),
        )
    })
    .await
    .map_err(|e| ApiError(KomarError::Internal(format!("systemctl task: {e}"))))?;
    Ok(Json(json!({
        "agent": backend,
        "action": action,
        "service": unit,
        "ok": out.success,
        "detail": out.stderr.trim(),
        "status": agent_status(state, backend),
    })))
}

pub async fn agent_gpu_start(
    State(state): State<SharedState>,
    _p: Principal,
) -> ApiResult<Json<Value>> {
    agent_control(&state, "gpu", "start").await
}
pub async fn agent_gpu_stop(
    State(state): State<SharedState>,
    _p: Principal,
) -> ApiResult<Json<Value>> {
    agent_control(&state, "gpu", "stop").await
}
pub async fn agent_cpu_start(
    State(state): State<SharedState>,
    _p: Principal,
) -> ApiResult<Json<Value>> {
    agent_control(&state, "cpu", "start").await
}
pub async fn agent_cpu_stop(
    State(state): State<SharedState>,
    _p: Principal,
) -> ApiResult<Json<Value>> {
    agent_control(&state, "cpu", "stop").await
}

// ---------------------------------------------------------------- files API

/// POST /api/v1/files/upload
pub async fn files_upload(
    State(state): State<SharedState>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    principal: Principal,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "upload a file")?;
    let content_type = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if content_type.contains("application/json") {
        let parsed: Value = serde_json::from_slice(&body)
            .map_err(|e| ApiError(KomarError::BadRequest(format!("invalid JSON: {e}"))))?;
        let name = parsed
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("upload.bin");
        let data = parsed
            .get("data_base64")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError(KomarError::BadRequest("data_base64 is required".into())))?;
        let raw = data.split_once("base64,").map(|(_, b)| b).unwrap_or(data);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(raw.trim())
            .map_err(|e| ApiError(KomarError::BadRequest(format!("invalid base64: {e}"))))?;
        let record = super::files::store_file(&state, name, &bytes)?;
        return Ok(Json(json!({ "file": record })));
    }
    let name = query
        .get("name")
        .cloned()
        .or_else(|| {
            headers
                .get("x-file-name")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "upload.bin".into());
    let record = super::files::store_file(&state, &name, &body)?;
    Ok(Json(json!({ "file": record })))
}

// ---------------------------------------------------------------- tools API

#[derive(Deserialize)]
pub struct ToolPath {
    #[serde(default)]
    pub name: Option<String>,
}

/// GET /api/v1/tools/{name}
pub async fn tool_get(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let tools = state.tools.statuses(true);
    let tool = tools
        .into_iter()
        .find(|t| t.id == name || t.name == name || t.binary == name)
        .ok_or_else(|| ApiError(KomarError::NotFound(format!("tool {name}"))))?;
    Ok(Json(json!({ "tool": tool })))
}

/// GET /api/v1/tools/jobs/{id}
pub async fn tool_job(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    if let Some(job) = super::v1_code::load_job(&state, &id).await {
        return Ok(Json(json!({ "job": job, "kind": "code" })));
    }
    if let Some(job) = state.store.get_job(&id)? {
        return Ok(Json(json!({ "job": job, "kind": "agent" })));
    }
    Err(ApiError(KomarError::NotFound(id)))
}

// -------------------------------------------------------------- OpenAPI/docs

/// GET /api/v1/openapi.json
pub async fn openapi_v1() -> Json<Value> {
    let bearer = json!({"bearer": []});
    let mut paths = serde_json::Map::new();
    let mut add = |path: &str, method: &str, summary: &str, auth: bool| {
        let entry = paths.entry(path.to_string()).or_insert_with(|| json!({}));
        let mut op = json!({"summary": summary, "responses": {"200": {"description": "ok"}}});
        if auth {
            op["security"] = json!([bearer.clone()]);
        }
        entry[method] = op;
    };
    add("/api/v1/chat/gpu", "post", "GPU Chat completion", true);
    add("/api/v1/chat/cpu", "post", "CPU Chat completion", true);
    add(
        "/api/v1/images/analyze",
        "post",
        "Analyse an image with a vision model",
        true,
    );
    add(
        "/api/v1/images/generate",
        "post",
        "Generate an image (UNSUPPORTED_CAPABILITY on this hardware)",
        true,
    );
    add(
        "/api/v1/images/models",
        "get",
        "Vision and image models",
        true,
    );
    add("/api/v1/system", "get", "Full live system status", true);
    add("/api/v1/system/cpu", "get", "CPU status", true);
    add("/api/v1/system/ram", "get", "RAM status", true);
    add(
        "/api/v1/system/gpu",
        "get",
        "GPU detection and acceleration status",
        true,
    );
    add("/api/v1/system/temperatures", "get", "Temperatures", true);
    add("/api/v1/system/storage", "get", "Storage", true);
    add("/api/v1/system/network", "get", "Network", true);
    add("/api/v1/agents", "get", "List independent agents", true);
    add("/api/v1/agents/gpu", "get", "GPU agent status", true);
    add("/api/v1/agents/cpu", "get", "CPU agent status", true);
    add("/api/v1/agents/tasks", "get", "Agent tasks and jobs", true);
    add(
        "/api/v1/agents/gpu/start",
        "post",
        "Start the GPU agent service",
        true,
    );
    add(
        "/api/v1/agents/gpu/stop",
        "post",
        "Stop the GPU agent service",
        true,
    );
    add(
        "/api/v1/agents/cpu/start",
        "post",
        "Start the CPU agent service",
        true,
    );
    add(
        "/api/v1/agents/cpu/stop",
        "post",
        "Stop the CPU agent service",
        true,
    );
    add(
        "/api/v1/files/upload",
        "post",
        "Upload a file (raw or JSON base64)",
        true,
    );
    add("/api/v1/files/{id}", "get", "File metadata", true);
    add("/api/v1/files/{id}", "delete", "Delete a file", true);
    add(
        "/api/v1/code/run",
        "post",
        "Run code in a bubblewrap sandbox",
        true,
    );
    add(
        "/api/v1/code/test",
        "post",
        "Run tests in a bubblewrap sandbox",
        true,
    );
    add("/api/v1/code/jobs/{id}", "get", "Code job result", true);
    add(
        "/api/v1/battery",
        "get",
        "Battery reading, level and services",
        true,
    );
    add("/api/v1/battery/policy", "get", "Read battery policy", true);
    add(
        "/api/v1/battery/policy",
        "put",
        "Update battery policy",
        true,
    );
    add(
        "/api/v1/battery/actions",
        "post",
        "Queue a battery action",
        true,
    );
    add("/api/v1/battery/events", "get", "Battery events", true);
    add(
        "/api/v1/battery/stream",
        "get",
        "WebSocket battery status stream",
        true,
    );
    add("/api/v1/tools", "get", "Tools and installation state", true);
    add("/api/v1/tools/{name}", "get", "Tool detail", true);
    add(
        "/api/v1/tools/install",
        "post",
        "Install a tool (admin confirmation)",
        true,
    );
    add(
        "/api/v1/tools/run",
        "post",
        "Run a tool with permissions and audit",
        true,
    );
    add(
        "/api/v1/tools/jobs/{id}",
        "get",
        "Tool/code job result",
        true,
    );
    add("/api/v1/openapi.json", "get", "This document", false);
    add("/api/v1/docs", "get", "Interactive API reference", false);
    Json(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "KomarOS Server Edition API",
            "version": komaros_core::VERSION,
            "description": "LAN API for the headless KomarOS server. Authentication is a bearer API token or session token. Anonymous callers cannot execute code or tools."
        },
        "servers": [{"url": "/"}],
        "components": {
            "securitySchemes": {
                "bearer": {"type": "http", "scheme": "bearer"}
            }
        },
        "paths": Value::Object(paths),
    }))
}

/// GET /api/v1/docs — self-contained HTML reference (no external JS/CDN).
pub async fn docs_html() -> Html<&'static str> {
    Html(
        r#"<!doctype html><html lang="pl"><head><meta charset="utf-8">
<title>KomarOS Server API</title>
<style>
body{font-family:system-ui,sans-serif;background:#0b0f12;color:#e6edf3;margin:0;padding:32px;line-height:1.5}
h1{color:#5ad1a5} code{background:#161e24;padding:2px 6px;border-radius:4px}
table{border-collapse:collapse;width:100%;max-width:1000px}td,th{border:1px solid #22303a;padding:8px;text-align:left}
th{background:#12181d;color:#8b9aa6} a{color:#7aa2ff}.note{max-width:1000px;color:#8b9aa6}
</style></head><body>
<h1>KomarOS Server Edition API</h1>
<p class="note">Pełna specyfikacja: <a href="/api/v1/openapi.json">/api/v1/openapi.json</a>.
Autoryzacja: nagłówek <code>Authorization: Bearer &lt;token&gt;</code>. Token utwórz przez
<code>POST /api/tokens</code> po zalogowaniu lub w raporcie pierwszego uruchomienia.</p>
<table><thead><tr><th>Metoda</th><th>Ścieżka</th><th>Opis</th></tr></thead><tbody>
<tr><td>POST</td><td>/api/v1/chat/gpu</td><td>GPU Chat (Vulkan gdy potwierdzony, inaczej uczciwy fallback CPU)</td></tr>
<tr><td>POST</td><td>/api/v1/chat/cpu</td><td>CPU Chat (Qwen2.5-1.5B-Instruct, strumieniowanie SSE, osobny endpoint)</td></tr>
<tr><td>POST</td><td>/api/v1/images/analyze</td><td>Analiza obrazu / OCR</td></tr>
<tr><td>POST</td><td>/api/v1/images/generate</td><td>UNSUPPORTED_CAPABILITY na tym sprzęcie</td></tr>
<tr><td>GET</td><td>/api/v1/system/*</td><td>System, CPU, RAM, GPU, temperatury, storage, sieć</td></tr>
<tr><td>GET/POST</td><td>/api/v1/battery*</td><td>Bateria, polityka, akcje, zdarzenia, WebSocket</td></tr>
<tr><td>GET/POST</td><td>/api/v1/agents/*</td><td>Dwa niezależne agenty GPU i CPU (status, kolejka, aktualne zadanie)</td></tr>
<tr><td>POST/GET/DELETE</td><td>/api/v1/files/*</td><td>Upload, metadane, usuwanie plików</td></tr>
<tr><td>POST/GET</td><td>/api/v1/code/*</td><td>Sandbox bubblewrap, uruchamianie i testy</td></tr>
<tr><td>GET/POST</td><td>/api/v1/tools*</td><td>Katalog narzędzi, instalacja, uruchamianie</td></tr>
</tbody></table></body></html>"#,
    )
}

// Re-export helper for route tests.
pub fn default_battery_reading() -> BatteryReading {
    read_battery_full()
}

pub fn default_policy() -> BatteryPolicy {
    let policy = BatteryPolicy::default();
    let _ = save_policy; // keep the helper linked for tests
    let _ = BatteryLevel::Normal;
    policy
}
