use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use komaros_agents::memory::Scope;
use komaros_agents::skills;
use komaros_core::permissions::AccessLevel;
use komaros_core::KomarError;
use komaros_tools::search;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

// ------------------------------------------------------------------- memory

#[derive(Deserialize)]
pub struct MemoryQuery {
    #[serde(default = "default_scope")]
    pub scope: String,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_scope() -> String {
    "long".into()
}

fn default_limit() -> usize {
    50
}

/// GET /api/memory
pub async fn memory_list(
    State(state): State<SharedState>,
    Query(query): Query<MemoryQuery>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let scope = Scope::parse(&query.scope);
    let limit = query.limit.clamp(1, 200);
    let (items, hits) = match &query.q {
        Some(q) if !q.trim().is_empty() => {
            let hits = state.memory.search(&scope, q, limit)?;
            let items: Vec<Value> = hits
                .iter()
                .map(|h| serde_json::to_value(&h.record).unwrap_or(Value::Null))
                .collect();
            let hits_json: Vec<Value> = hits
                .into_iter()
                .map(|h| json!({"record": h.record, "score": h.score, "matched_by": h.matched_by}))
                .collect();
            (items, hits_json)
        }
        _ => {
            let records = state.memory.list(&scope, limit)?;
            let items: Vec<Value> = records
                .iter()
                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
                .collect();
            (items, vec![])
        }
    };
    let scopes: Vec<Value> = state
        .memory
        .scopes()?
        .into_iter()
        .map(|(name, count)| json!({"name": name, "scope": name, "count": count}))
        .collect();
    Ok(Json(json!({
        "scope": scope,
        "items": items,
        "hits": hits,
        "scopes": scopes,
    })))
}

/// GET /api/memory/scopes
pub async fn memory_scopes(State(state): State<SharedState>) -> ApiResult<Json<Value>> {
    let scopes: Vec<Value> = state
        .memory
        .scopes()?
        .into_iter()
        .map(|(name, count)| json!({"name": name, "scope": name, "count": count}))
        .collect();
    Ok(Json(json!({ "scopes": scopes })))
}

#[derive(Deserialize)]
pub struct MemoryWrite {
    #[serde(default = "default_scope")]
    pub scope: String,
    pub key: String,
    pub content: String,
    #[serde(default)]
    pub tags: Option<Value>,
    #[serde(default = "default_importance")]
    pub importance: f64,
}

fn default_importance() -> f64 {
    0.5
}

fn tags_of(value: Option<Value>) -> Vec<String> {
    match value {
        None => vec![],
        Some(Value::String(s)) => s
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => vec![],
    }
}

/// POST /api/memory
pub async fn memory_write(
    State(state): State<SharedState>,
    _principal: Principal,
    Json(body): Json<MemoryWrite>,
) -> ApiResult<Json<Value>> {
    if body.key.trim().is_empty() || body.content.trim().is_empty() {
        return Err(ApiError(KomarError::BadRequest(
            "key and content are required".into(),
        )));
    }
    let scope = Scope::parse(&body.scope);
    let tags = tags_of(body.tags);
    let tag_refs: Vec<&str> = tags.iter().map(String::as_str).collect();
    let id = state
        .memory
        .remember(&scope, &body.key, &body.content, &tag_refs, body.importance)?;
    Ok(Json(json!({ "id": id, "scope": scope })))
}

#[derive(Deserialize)]
pub struct MemoryDelete {
    pub scope: String,
    pub key: String,
}

/// DELETE /api/memory?scope=...&key=...
pub async fn memory_delete(
    State(state): State<SharedState>,
    Query(query): Query<MemoryDelete>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let scope = Scope::parse(&query.scope);
    let removed = state.memory.forget(&scope, &query.key)?;
    if !removed {
        return Err(ApiError(KomarError::NotFound(query.key)));
    }
    Ok(Json(json!({ "deleted": true })))
}

/// DELETE /api/memory/{id}
pub async fn memory_delete_by_id(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let removed = state.store.memory_delete_by_id(&id)?;
    if !removed {
        return Err(ApiError(KomarError::NotFound(id)));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct SummariseRequest {
    pub session: String,
}

/// POST /api/memory/summarise
pub async fn memory_summarise(
    State(state): State<SharedState>,
    _principal: Principal,
    Json(body): Json<SummariseRequest>,
) -> ApiResult<Json<Value>> {
    let summary = state.memory.summarise_session(&body.session)?;
    Ok(Json(json!({ "summary": summary })))
}

// ------------------------------------------------------------------- search

#[derive(Deserialize)]
pub struct WebSearch {
    pub query: String,
    #[serde(default = "default_results")]
    pub limit: usize,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub no_cache: bool,
}

fn default_results() -> usize {
    8
}

/// POST /api/search/web
pub async fn web_search(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<WebSearch>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "search the web")?;
    let config = state.config_snapshot();
    if !config.search.enabled {
        return Err(ApiError(KomarError::Unsupported(
            "web search is disabled in configuration".into(),
        )));
    }
    let provider = body
        .provider
        .unwrap_or_else(|| config.search.provider.clone());
    let limit = body.limit.clamp(1, 20);
    let mut hasher = Sha256::new();
    hasher.update(format!("{provider}|{}|{limit}", body.query.trim()).as_bytes());
    let cache_key = hex::encode(hasher.finalize());
    if !body.no_cache {
        if let Ok(Some(cached)) = state.store.cached_search(&cache_key, 3600) {
            return Ok(Json(json!({
                "query": body.query,
                "provider": provider,
                "results": cached,
                "cached": true,
            })));
        }
    }
    let results = search::search(
        &body.query,
        &provider,
        limit,
        config.search.allow_private_networks,
    )
    .await?;
    let value = serde_json::to_value(&results)?;
    let _ = state.store.cache_search(&cache_key, &provider, &value);
    Ok(Json(json!({
        "query": body.query,
        "provider": provider,
        "results": results,
        "cached": false,
    })))
}

#[derive(Deserialize)]
pub struct FetchRequest {
    pub url: String,
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

/// POST /api/search/fetch
pub async fn fetch_page(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<FetchRequest>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "fetch a page")?;
    let config = state.config_snapshot();
    let page = search::fetch(
        &body.url,
        config.search.allow_private_networks,
        body.max_bytes.unwrap_or(2 * 1024 * 1024),
    )
    .await?;
    Ok(Json(json!({ "page": page })))
}

// ------------------------------------------------------------------- skills

/// Enabled skills: discovery from disk filtered by the database flag.
pub fn enabled_skills(state: &SharedState) -> Vec<skills::Skill> {
    let discovered = skills::discover(&state.paths.skills_dir).unwrap_or_default();
    let stored = state.store.list_skills().unwrap_or_default();
    discovered
        .into_iter()
        .filter(|skill| {
            stored
                .iter()
                .find(|s| s.name == skill.name)
                .map(|s| s.enabled)
                .unwrap_or(true)
        })
        .collect()
}

/// GET /api/skills
pub async fn skills_list(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let discovered = skills::discover(&state.paths.skills_dir)?;
    let stored = state.store.list_skills()?;
    let items: Vec<Value> = discovered
        .iter()
        .map(|skill| {
            let record = stored.iter().find(|s| s.name == skill.name);
            json!({
                "name": skill.name,
                "description": skill.description,
                "source": record.map(|r| r.source.clone()).unwrap_or_else(|| skill.source.clone()),
                "enabled": record.map(|r| r.enabled).unwrap_or(true),
                "tags": skill.tags,
                "path": skill.path,
                "origin": skills::origin(std::path::Path::new(&skill.path)),
                "size": skill.body.len(),
            })
        })
        .collect();
    Ok(Json(json!({
        "skills": items,
        "skills_dir": state.paths.skills_dir.display().to_string(),
        "sources": skills::group_by_source(&discovered),
    })))
}

#[derive(Deserialize)]
pub struct SkillImport {
    pub path: String,
    #[serde(default)]
    pub only: Option<Vec<String>>,
}

/// POST /api/skills/import — imports ECC-format skills with attribution.
pub async fn skills_import(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<SkillImport>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "import skills")?;
    let source = std::path::Path::new(&body.path);
    let imported = if source.join("skills").is_dir() {
        skills::import_ecc(source, &state.paths.skills_dir, body.only.as_deref())?
    } else {
        // A single SKILL.md directory: copy it under its parsed name.
        let raw = std::fs::read_to_string(source.join("SKILL.md")).map_err(|e| {
            ApiError(KomarError::BadRequest(format!(
                "{} has neither skills/ nor SKILL.md: {e}",
                source.display()
            )))
        })?;
        let skill = skills::parse_skill_md(&raw, &source.join("SKILL.md"), "local")?;
        let target = state.paths.skills_dir.join(&skill.name);
        std::fs::create_dir_all(&target)?;
        std::fs::copy(source.join("SKILL.md"), target.join("SKILL.md"))?;
        vec![skill]
    };
    for skill in &imported {
        state.store.upsert_skill(&komaros_store::SkillRecord {
            id: komaros_core::ids::new_id("skl"),
            name: skill.name.clone(),
            path: skill.path.clone(),
            description: skill.description.clone(),
            source: skill.source.clone(),
            enabled: true,
            tags: skill.tags.join(","),
            content_hash: skill.content_hash.clone(),
            installed_at: chrono::Utc::now().to_rfc3339(),
        })?;
    }
    state.audit.record(
        &komaros_core::audit::AuditRecord::new(
            principal.name,
            "skills.import",
            body.path,
            AccessLevel::Admin,
            true,
        )
        .with_detail(format!("{} skill(s)", imported.len())),
    );
    Ok(Json(json!({
        "imported": imported.iter().map(|s| json!({
            "name": s.name, "source": s.source, "description": s.description
        })).collect::<Vec<_>>(),
        "count": imported.len(),
    })))
}

#[derive(Deserialize)]
pub struct SkillCreate {
    pub name: String,
    pub description: String,
    pub body: String,
}

/// POST /api/skills/create
pub async fn skills_create(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<SkillCreate>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "create a skill")?;
    let skill = skills::create(
        &state.paths.skills_dir,
        &body.name,
        &body.description,
        &body.body,
    )?;
    state.store.upsert_skill(&komaros_store::SkillRecord {
        id: komaros_core::ids::new_id("skl"),
        name: skill.name.clone(),
        path: skill.path.clone(),
        description: skill.description.clone(),
        source: "user".into(),
        enabled: true,
        tags: String::new(),
        content_hash: skill.content_hash.clone(),
        installed_at: chrono::Utc::now().to_rfc3339(),
    })?;
    Ok(Json(json!({ "skill": skill })))
}

#[derive(Deserialize)]
pub struct SkillPatch {
    pub enabled: bool,
}

/// PATCH /api/skills/{name}
pub async fn skills_patch(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
    Json(body): Json<SkillPatch>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "toggle a skill")?;
    state.store.set_skill_enabled(&name, body.enabled)?;
    Ok(Json(json!({ "name": name, "enabled": body.enabled })))
}

/// DELETE /api/skills/{name}
pub async fn skills_delete(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "delete a skill")?;
    let dir = state.paths.skills_dir.join(&name);
    let canonical_root = std::fs::canonicalize(&state.paths.skills_dir)?;
    if let Ok(canonical) = std::fs::canonicalize(&dir) {
        if canonical.starts_with(&canonical_root) {
            std::fs::remove_dir_all(canonical)?;
        } else {
            return Err(ApiError(KomarError::PermissionDenied(
                "skill path is outside the skills directory".into(),
            )));
        }
    }
    state.store.delete_skill(&name)?;
    Ok(Json(json!({ "deleted": true })))
}

/// GET /api/skills/{name}
pub async fn skills_get(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let path = state.paths.skills_dir.join(&name).join("SKILL.md");
    let raw =
        std::fs::read_to_string(&path).map_err(|_| ApiError(KomarError::NotFound(name.clone())))?;
    let skill = skills::parse_skill_md(&raw, &path, "local")?;
    Ok(Json(json!({ "skill": skill })))
}

// ----------------------------------------------------------------- settings

/// GET /api/settings
pub async fn settings_get(
    State(state): State<SharedState>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "read settings")?;
    let config = state.config_snapshot();
    Ok(Json(json!({
        "config": config,
        "paths": {
            "home": state.paths.home.display().to_string(),
            "config": state.paths.config_file.display().to_string(),
            "models": state.paths.models_dir.display().to_string(),
            "workspace": state.paths.workspace_dir.display().to_string(),
            "logs": state.paths.logs_dir.display().to_string(),
        },
        "secret_keys": state.secrets.list_keys(),
        "product": komaros_core::PRODUCT,
        "version": komaros_core::VERSION,
        "edition": state.edition.as_str(),
    })))
}

/// PUT /api/settings — accepts either the bare config object or the `{config:…}`
/// wrapper that the panel round-trips.
pub async fn settings_put(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "change settings")?;
    let config_value = body
        .get("config")
        .or_else(|| body.get("settings"))
        .cloned()
        .unwrap_or(body);
    let mut config: komaros_core::config::Config =
        serde_json::from_value(config_value).map_err(|e| {
            ApiError(KomarError::BadRequest(format!(
                "invalid configuration: {e}"
            )))
        })?;
    config.edition = state.config_snapshot().edition;
    state.update_config(config)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "settings.update",
        "komaros.toml",
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({
        "saved": true,
        "note": "some changes (bind address, backends) require a restart"
    })))
}

#[derive(Deserialize)]
pub struct SecretSet {
    pub key: String,
    pub value: String,
}

/// POST /api/settings/secret
pub async fn secret_set(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<SecretSet>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "store a secret")?;
    if body.key.trim().is_empty() || body.value.is_empty() {
        return Err(ApiError(KomarError::BadRequest(
            "key and value are required".into(),
        )));
    }
    state.secrets.set(body.key.trim(), &body.value)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "secret.set",
        body.key,
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(
        json!({ "saved": true, "keys": state.secrets.list_keys() }),
    ))
}

/// DELETE /api/settings/secret/{key}
pub async fn secret_delete(
    State(state): State<SharedState>,
    Path(key): Path<String>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "delete a secret")?;
    let removed = state.secrets.remove(&key)?;
    Ok(Json(json!({ "removed": removed })))
}

// ------------------------------------------------------------------- users

/// GET /api/users
pub async fn users(
    State(state): State<SharedState>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "list users")?;
    let users: Vec<Value> = state
        .store
        .list_users()?
        .into_iter()
        .map(|u| {
            json!({
                "id": u.id,
                "username": u.username,
                "role": u.role,
                "created_at": u.created_at,
                "last_login": u.last_login,
                "failed_attempts": u.failed_attempts,
            })
        })
        .collect();
    Ok(Json(json!({ "users": users })))
}

// ----------------------------------------------------------------- openapi

/// GET /openapi.json
pub async fn openapi() -> ApiResult<Json<Value>> {
    let paths = json!({
        "/v1/models": {"get": {"summary": "List models (OpenAI compatible)", "security": [{"bearer": []}]}},
        "/v1/chat/completions": {"post": {"summary": "Chat completion, SSE when stream=true", "security": [{"bearer": []}]}},
        "/v1/responses": {"post": {"summary": "Responses API subset", "security": [{"bearer": []}]}},
        "/v1/embeddings": {"post": {"summary": "Embeddings with local hash fallback", "security": [{"bearer": []}]}},
        "/v1/images/analyze": {"post": {"summary": "Analyse an image with a vision model", "security": [{"bearer": []}]}},
        "/v1/files": {"get": {"summary": "List files"}, "post": {"summary": "Upload JSON base64 file"}},
        "/v1/files/{id}": {"delete": {"summary": "Delete a file"}},
        "/v1/tools": {"get": {"summary": "Tool catalog and installation state"}},
        "/v1/tools/execute": {"post": {"summary": "Execute a tool with permission and audit"}},
        "/v1/agents": {"get": {"summary": "Agent roster"}},
        "/v1/agents/run": {"post": {"summary": "Run a multi-agent task"}},
        "/v1/jobs": {"get": {"summary": "Job list"}},
        "/v1/jobs/{id}": {"get": {"summary": "Job detail with events"}},
        "/v1/system/status": {"get": {"summary": "System status"}},
        "/v1/system/hardware": {"get": {"summary": "Hardware snapshot and compute plan"}},
        "/v1/system/power": {"get": {"summary": "Battery and power profile"}},
        "/v1/system/network": {"get": {"summary": "Interfaces and Tailscale"}},
        "/v1/system/benchmark": {"get": {"summary": "CPU, memory and disk benchmark"}},
        "/api/auth/login": {"post": {"summary": "Obtain a session token"}},
        "/api/models": {"get": {"summary": "Detailed model inventory"}},
        "/api/code/map": {"post": {"summary": "Build a four-lane architecture map"}},
        "/api/code/impact": {"post": {"summary": "Change impact analysis"}},
        "/api/search/web": {"post": {"summary": "Web search with SSRF protection"}},
        "/api/memory": {"get": {"summary": "Search memory"}, "post": {"summary": "Store a memory"}},
        "/api/skills": {"get": {"summary": "Installed skills"}},
        "/api/plugins": {"get": {"summary": "Installed plugins"}},
        "/ws": {"get": {"summary": "WebSocket event stream"}}
    });
    Ok(Json(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "KomarOS API",
            "version": komaros_core::VERSION,
            "description": "Local-first AI system API. OpenAI-compatible endpoints live under /v1; management endpoints under /api."
        },
        "servers": [{"url": "http://127.0.0.1:8080"}],
        "components": {
            "securitySchemes": {
                "bearer": {"type": "http", "scheme": "bearer",
                           "description": "API token from POST /api/tokens or a session token from /api/auth/login"}
            }
        },
        "paths": paths,
    })))
}

/// GET /healthz
pub async fn healthz(State(state): State<SharedState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "product": komaros_core::PRODUCT,
        "version": komaros_core::VERSION,
        "edition": state.edition.as_str(),
        "database": state.store.health().is_ok(),
        "uptime_secs": state.started_at.elapsed().as_secs(),
    }))
}

#[allow(dead_code)]
fn _unused(_: Arc<crate::state::AppState>) {}
