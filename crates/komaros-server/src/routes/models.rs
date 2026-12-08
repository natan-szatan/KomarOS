use axum::extract::{Path, Query, State};
use axum::Json;
use futures_util::StreamExt;
use komaros_ai::types::ModelInfo;
use komaros_core::permissions::AccessLevel;
use komaros_core::{ids, KomarError};
use komaros_store::ModelRecord;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

fn to_openai(model: &ModelInfo, created: i64) -> serde_json::Value {
    json!({
        "id": if model.backend.is_empty() || model.name.contains('/') {
            model.name.clone()
        } else {
            model.name.clone()
        },
        "object": "model",
        "created": created,
        "owned_by": if model.backend.is_empty() { "komaros" } else { &model.backend },
        "backend": model.backend,
        "context_length": model.context,
        "capabilities": model.capabilities,
        "size_bytes": model.size_bytes,
        "quantization": model.quant,
    })
}

/// GET /v1/models â€” OpenAI-compatible list.
pub async fn v1_models(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    let models = state.models_cached().await;
    let created = chrono::Utc::now().timestamp();
    let data: Vec<serde_json::Value> = models.iter().map(|m| to_openai(m, created)).collect();
    Ok(Json(json!({ "object": "list", "data": data })))
}

/// GET /api/models â€” detailed view with local files and stored records.
pub async fn list_models(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    let local = state.models.scan().unwrap_or_default();
    let runtime = state.models_cached().await;
    let stored = state.store.list_models()?;
    let mut backends = state.registry.refresh().await;
    backends.sort_by(|a, b| a.id.cmp(&b.id));
    let config = state.config_snapshot();
    let active_model = config.ai.default_model.clone();
    let mut merged: Vec<Value> = runtime
        .iter()
        .map(|m| {
            json!({
                "name": m.name,
                "id": m.name,
                "backend": m.backend,
                "context": m.context,
                "quant": m.quant,
                "size_bytes": m.size_bytes,
                "capabilities": m.capabilities,
                "license": m.license,
                "behaviour": m.behaviour,
                "path": m.path,
                "local": false,
                "loaded": m.name == active_model,
            })
        })
        .collect();
    for file in &local {
        if merged.iter().any(|m| m["name"] == file.info.name) {
            continue;
        }
        merged.push(json!({
            "name": file.info.name,
            "id": file.info.name,
            "backend": "local",
            "context": file.info.context,
            "quant": file.info.quant,
            "size_bytes": file.info.size_bytes,
            "capabilities": file.info.capabilities,
            "license": file.info.license,
            "path": file.info.path,
            "local": true,
            "loaded": file.info.name == active_model,
        }));
    }
    Ok(Json(json!({
        "models": merged,
        "local": local,
        "runtime": runtime,
        "stored": stored,
        "backends": backends,
        "profiles": config.ai.profiles,
        "active": { "model": config.ai.default_model, "backend": config.ai.default_backend },
        "models_dir": state.paths.models_dir.display().to_string(),
    })))
}

#[derive(Deserialize)]
pub struct ImportRequest {
    pub path: String,
    #[serde(default)]
    pub link: bool,
}

/// POST /api/models/import
pub async fn import_model(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<ImportRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "import a model")?;
    let model = state
        .models
        .import(std::path::Path::new(&request.path), request.link)?;
    let record = ModelRecord {
        id: String::new(),
        name: model.info.name.clone(),
        backend: "local".into(),
        path: model.info.path.clone(),
        format: model.info.format.clone(),
        size_bytes: model.info.size_bytes as i64,
        sha256: String::new(),
        license: model.info.license.clone(),
        source: model.info.source.clone(),
        context: model.info.context as i64,
        ram_mb: model.info.ram_mb as i64,
        vram_mb: model.info.vram_mb as i64,
        quant: model.info.quant.clone(),
        capabilities: model.info.capabilities.clone(),
        behaviour: model.info.behaviour.clone(),
        verified: false,
    };
    state.store.upsert_model(&record)?;
    let manifest = state.models.write_manifest(&model).ok();
    state.invalidate_models();
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "model.import",
        model.info.name.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({
        "model": model,
        "manifest": manifest.map(|p| p.display().to_string()),
        "sha256": "run POST /api/models/{name}/verify to hash the file",
    })))
}

#[derive(Deserialize)]
pub struct PullRequest {
    #[serde(alias = "name")]
    pub model: String,
    #[serde(default)]
    pub backend: Option<String>,
}

/// POST /api/models/pull â€” starts a job and returns immediately.
pub async fn pull_model(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<PullRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::User, "download a model")?;
    let config = state.config_snapshot();
    let backend_id = request
        .backend
        .unwrap_or_else(|| config.ai.default_backend.clone());
    let backend = state
        .registry
        .get(&backend_id)
        .ok_or_else(|| ApiError(KomarError::NotFound(format!("backend {backend_id}"))))?;
    let job_id = ids::new_job_id();
    let job = komaros_store::JobRecord {
        id: job_id.clone(),
        kind: "model_pull".into(),
        status: "queued".into(),
        priority: 5,
        agent: String::new(),
        session: String::new(),
        parent: None,
        input: json!({ "model": request.model, "backend": backend_id }),
        output: String::new(),
        error: None,
        progress: 0.0,
        stage: "queued".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        started_at: None,
        finished_at: None,
    };
    state.store.create_job(&job)?;
    let job_id_bg = job_id.clone();
    let state_bg = state.clone();
    let model = request.model.clone();
    tokio::spawn(async move {
        let _ = state_bg.store.job_started(&job_id_bg);
        state_bg
            .events
            .publish(komaros_core::events::SystemEvent::JobProgress {
                job: job_id_bg.clone(),
                progress: 0.0,
                stage: "pulling".into(),
            });
        match backend.pull(&model).await {
            Ok(mut stream) => {
                while let Some(item) = stream.next().await {
                    if state_bg.is_cancelled(&job_id_bg) {
                        let _ = state_bg.store.job_finished(
                            &job_id_bg,
                            "cancelled",
                            "",
                            Some("cancelled by operator"),
                        );
                        return;
                    }
                    match item {
                        Ok(progress) => {
                            let pct = progress.percent() as f64;
                            let _ = state_bg
                                .store
                                .job_progress(&job_id_bg, pct, &progress.status);
                            state_bg.events.publish(
                                komaros_core::events::SystemEvent::JobProgress {
                                    job: job_id_bg.clone(),
                                    progress: pct as f32,
                                    stage: progress.status.clone(),
                                },
                            );
                            let _ = state_bg.store.add_job_event(
                                &job_id_bg,
                                "pull_progress",
                                &json!({
                                    "status": progress.status,
                                    "completed_bytes": progress.completed_bytes,
                                    "total_bytes": progress.total_bytes,
                                }),
                            );
                        }
                        Err(e) => {
                            let _ = state_bg.store.job_finished(
                                &job_id_bg,
                                "failed",
                                "",
                                Some(&e.to_string()),
                            );
                            state_bg
                                .events
                                .notice("error", format!("model pull failed: {e}"));
                            return;
                        }
                    }
                }
                let _ = state_bg.store.job_finished(
                    &job_id_bg,
                    "done",
                    &format!("{model} is available in backend {}", backend_id),
                    None,
                );
                state_bg.invalidate_models();
                state_bg
                    .events
                    .publish(komaros_core::events::SystemEvent::ModelLoaded {
                        model: model.clone(),
                        backend: backend_id.clone(),
                    });
            }
            Err(e) => {
                let _ = state_bg
                    .store
                    .job_finished(&job_id_bg, "failed", "", Some(&e.to_string()));
                state_bg
                    .events
                    .notice("error", format!("cannot pull {model}: {e}"));
            }
        }
    });
    Ok(Json(json!({ "job": job_id, "status": "queued" })))
}

#[derive(Deserialize, Default)]
pub struct DeleteQuery {
    #[serde(default)]
    pub file: bool,
}

/// DELETE /api/models/{name}
pub async fn delete_model(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Query(query): Query<DeleteQuery>,
    principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "delete a model")?;
    let mut removed_file = None;
    let mut removed_backend = None;
    if query.file {
        if let Ok(path) = state.models.remove(&name) {
            removed_file = Some(path.display().to_string());
        }
    }
    // Ollama keeps its own blobs; try the default backend's delete.
    let config = state.config_snapshot();
    if let Some(backend) = state.registry.get(&config.ai.default_backend) {
        if backend.delete_model(&name).await.is_ok() {
            removed_backend = Some(config.ai.default_backend.clone());
        }
    }
    let removed_record = state.store.delete_model(&name)?;
    if removed_file.is_none() && removed_backend.is_none() && !removed_record {
        return Err(ApiError(KomarError::NotFound(name)));
    }
    state.invalidate_models();
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "model.delete",
        name.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({
        "deleted": true,
        "record": removed_record,
        "file": removed_file,
        "backend": removed_backend,
    })))
}

/// POST /api/models/{name}/verify
pub async fn verify_model(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::User, "verify a model file")?;
    let path = state
        .models
        .resolve(&name)
        .ok_or_else(|| ApiError(KomarError::NotFound(name.clone())))?;
    // Hashing a multi-gigabyte file is blocking; keep it off the async runtime.
    let manager = komaros_ai::ModelManager::new(&state.paths.models_dir);
    let expected = state
        .store
        .get_model(&name)?
        .map(|m| m.sha256)
        .filter(|s| !s.is_empty());
    let path_clone = path.clone();
    let result =
        tokio::task::spawn_blocking(move || manager.verify(&path_clone, expected.as_deref()))
            .await
            .map_err(|e| ApiError(KomarError::Internal(format!("verify task: {e}"))))??;
    if result.ok {
        if let Some(mut record) = state.store.get_model(&name)? {
            record.sha256 = result.actual.clone();
            record.verified = true;
            state.store.upsert_model(&record)?;
        }
    }
    Ok(Json(json!({ "verification": result })))
}

#[derive(Deserialize)]
pub struct LoadRequest {
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// POST /api/models/{name}/load
pub async fn load_model(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
    body: Option<Json<LoadRequest>>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::User, "load a model")?;
    let config = state.config_snapshot();
    let backend_id = body
        .as_ref()
        .and_then(|b| b.backend.clone())
        .unwrap_or(config.ai.default_backend);
    let backend = state
        .registry
        .get(&backend_id)
        .ok_or_else(|| ApiError(KomarError::NotFound(format!("backend {backend_id}"))))?;
    backend.load(&name).await.map_err(ApiError)?;
    state.invalidate_models();
    state
        .events
        .publish(komaros_core::events::SystemEvent::ModelLoaded {
            model: name.clone(),
            backend: backend_id.clone(),
        });
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "model.load",
        name.clone(),
        AccessLevel::User,
        true,
    ));
    Ok(Json(json!({ "loaded": name, "backend": backend_id })))
}

/// POST /api/models/{name}/unload
pub async fn unload_model(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::User, "unload a model")?;
    let config = state.config_snapshot();
    let mut unloaded = vec![];
    for backend in state.registry.list() {
        if backend.unload(&name).await.is_ok() {
            unloaded.push(backend.id().to_string());
        }
    }
    state.invalidate_models();
    state
        .events
        .publish(komaros_core::events::SystemEvent::ModelUnloaded {
            model: name.clone(),
            reason: "requested".into(),
        });
    Ok(Json(json!({
        "unloaded": name,
        "backends": unloaded,
        "default_backend": config.ai.default_backend
    })))
}

#[derive(Deserialize)]
pub struct ActivateRequest {
    #[serde(alias = "name")]
    pub model: String,
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
}

/// POST /api/models/activate
pub async fn activate(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<ActivateRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::User, "activate a model")?;
    let mut config = state.config_snapshot();
    if let Some(backend) = &request.backend {
        if state.registry.get(backend).is_none() {
            return Err(ApiError(KomarError::NotFound(format!("backend {backend}"))));
        }
        config.ai.default_backend = backend.clone();
    }
    if let Some(profile) = &request.profile {
        let profile = config
            .ai
            .profiles
            .iter()
            .find(|p| p.id == *profile)
            .ok_or_else(|| ApiError(KomarError::NotFound(format!("profile {profile}"))))?;
        config.ai.temperature = profile.temperature;
        config.ai.max_tokens = profile.max_tokens;
    }
    config.ai.default_model = request.model.clone();
    state.update_config(config)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "model.activate",
        request.model.clone(),
        AccessLevel::User,
        true,
    ));
    Ok(Json(json!({
        "model": request.model,
        "backend": state.config_snapshot().ai.default_backend,
    })))
}

/// GET /api/models/profiles
pub async fn profiles(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let config = state.config_snapshot();
    Ok(Json(json!({
        "profiles": config.ai.profiles,
        "compute_mode": config.ai.compute_mode,
        "note": "A profile only changes sampling defaults; it never changes which model is loaded."
    })))
}

/// GET /api/backends
pub async fn backends(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let statuses = state.registry.refresh().await;
    Ok(Json(json!({ "backends": statuses })))
}
