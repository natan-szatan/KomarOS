use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use komaros_core::permissions::AccessLevel;
use komaros_core::KomarError;
use komaros_sys::{backup, benchmark, driver, power, services, tailscale, updates};
use serde::Deserialize;
use serde_json::json;

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

#[derive(Deserialize)]
pub struct LimitQuery {
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub status: Option<String>,
}

fn default_limit() -> usize {
    100
}

/// GET /v1/system/status
pub async fn status(
    State(state): State<SharedState>,
    principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    let config = state.config_snapshot();
    let snapshot = state.snapshot();
    let backends = state.registry.cached_statuses();
    let jobs = state.store.list_jobs(None, 200)?;
    let job_snapshot = crate::job_monitor::build_snapshot(&state);
    let running = jobs
        .iter()
        .filter(|j| j.status == "running" || j.status == "cancelling")
        .count();
    let queued = jobs.iter().filter(|j| j.status == "queued").count();
    let power = state.power.lock().unwrap_or_else(|e| e.into_inner());
    let db_ok = state.store.health().is_ok();
    Ok(Json(json!({
        "product": komaros_core::PRODUCT,
        "version": komaros_core::VERSION,
        "edition": state.edition.as_str(),
        "uptime_secs": state.started_at.elapsed().as_secs(),
        "principal": principal,
        "api": { "ok": true, "auth_required": config.security.require_auth },
        "database": { "ok": db_ok, "path": state.store.path() },
        "model": {
            "active": config.ai.default_model,
            "backend": config.ai.default_backend,
            "compute_mode": config.ai.compute_mode,
        },
        "active_model": config.ai.default_model,
        "active_backend": config.ai.default_backend,
        "compute_mode": config.ai.compute_mode,
        "context_tokens": config.ai.context_tokens,
        "version": komaros_core::VERSION,
        "hostname": snapshot.hostname,
        "os": snapshot.os,
        "kernel": snapshot.kernel,
        "cpu": snapshot.cpu,
        "memory": snapshot.memory,
        "gpus": snapshot.gpus,
        "battery": snapshot.battery,
        "network": snapshot.network,
        "backends": backends,
        "jobs": {
            "running": running,
            "queued": queued,
            "total": jobs.len(),
            "current_task": job_snapshot.get("current_task").cloned().unwrap_or(json!("")),
            "current": job_snapshot.get("current").cloned().unwrap_or(serde_json::Value::Null),
            "by_backend": job_snapshot.get("by_backend").cloned().unwrap_or(json!({})),
        },
        "power": {
            "profile": power.profile(),
            "battery": power.last_battery(),
            "thresholds": power.thresholds,
        },
        "tailscale": snapshot.network.tailscale,
        "hardware": komaros_sys::hardware::summary(&snapshot),
        "tools": {
            "installed": state.tools.statuses(false).iter().filter(|t| t.installed).count(),
            "total": komaros_tools::CATALOG.len(),
        },
        "services": services::detect(),
        "taken_at": chrono::Utc::now().to_rfc3339(),
    })))
}

/// GET /v1/system/hardware
pub async fn hardware(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let snapshot = state.snapshot();
    let config = state.config_snapshot();
    let need = komaros_ai::ModelRequirement::new(
        config.ai.default_model.clone(),
        snapshot.memory.used_mb.min(4096),
        snapshot.usable_vram_mb().min(4096),
    );
    let plan = komaros_ai::plan(
        config
            .ai
            .compute_mode
            .parse()
            .unwrap_or(komaros_ai::ComputeMode::Auto),
        &snapshot,
        &need,
        &komaros_ai::PlannerPolicy {
            reserve_ram_mb: config.hardware.reserve_ram_mb,
            max_temperature_c: config.hardware.max_temperature_c as f32,
            max_threads: config.hardware.cpu_threads,
            keep_ui_responsive: true,
        },
    );
    // Flatten the snapshot at the top level so dashboards can read cpu/memory/
    // gpus directly, while keeping the nested form for API clients.
    let mut value = serde_json::to_value(&snapshot)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("snapshot".into(), serde_json::to_value(&snapshot)?);
        map.insert("plan".into(), serde_json::to_value(&plan)?);
        map.insert("usable_vram_mb".into(), json!(snapshot.usable_vram_mb()));
    }
    Ok(Json(value))
}

/// GET /v1/system/network
pub async fn network(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let snapshot = state.snapshot();
    Ok(Json(json!({
        "interfaces": snapshot.network.interfaces,
        "tailscale": snapshot.network.tailscale,
        "hostname": snapshot.hostname,
        "os": snapshot.os,
    })))
}

/// GET /v1/system/power
pub async fn power_get(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let reading = power::read_battery();
    let mut manager = state.power.lock().unwrap_or_else(|e| e.into_inner());
    let decision = manager.update(reading.clone());
    Ok(Json(json!({
        "battery": reading,
        "profile": decision.profile,
        "previous": decision.previous,
        "changed": decision.changed,
        "actions": decision.actions,
        "reasons": decision.reasons,
        "thresholds": decision.thresholds,
        "last_change": manager.last_change(),
        "shutdown_recommended": manager.should_shutdown(&reading),
        "description": power::describe_profile(decision.profile),
        "notes": [
            "Automatic wake-up after connecting the charger depends on BIOS/UEFI support; KomarOS cannot do it while the machine is off."
        ]
    })))
}

#[derive(Deserialize)]
pub struct PowerUpdate {
    pub normal: Option<u8>,
    pub saver: Option<u8>,
    pub conserve: Option<u8>,
    pub critical: Option<u8>,
    pub shutdown: Option<u8>,
}

/// PUT /api/system/power
pub async fn power_put(
    State(state): State<SharedState>,
    principal: Principal,
    Json(update): Json<PowerUpdate>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "change power thresholds")?;
    let mut config = state.config_snapshot();
    let p = &mut config.power;
    if let Some(v) = update.normal {
        p.normal_percent = v;
    }
    if let Some(v) = update.saver {
        p.saver_percent = v;
    }
    if let Some(v) = update.conserve {
        p.conserve_percent = v;
    }
    if let Some(v) = update.critical {
        p.critical_percent = v;
    }
    if let Some(v) = update.shutdown {
        p.shutdown_percent = v;
    }
    state.update_config(config)?;
    let config = state.config_snapshot();
    let mut manager = state.power.lock().unwrap_or_else(|e| e.into_inner());
    *manager = komaros_sys::PowerManager::new(komaros_sys::Thresholds::from(&config.power));
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "power.thresholds",
        "config",
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "thresholds": manager.thresholds })))
}

/// GET /v1/system/logs
pub async fn logs(
    State(state): State<SharedState>,
    Query(query): Query<LimitQuery>,
    _principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    let lines = komaros_core::logging::tail_logs(&state.paths, query.limit.clamp(1, 2000));
    Ok(Json(json!({ "lines": lines, "count": lines.len() })))
}

/// GET /v1/system/audit
pub async fn audit(
    State(state): State<SharedState>,
    Query(query): Query<LimitQuery>,
    principal: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "read audit log")?;
    let records = state.store.list_audit(query.limit.clamp(1, 1000))?;
    Ok(Json(json!({ "records": records })))
}

/// GET /v1/system/gpu
pub async fn gpu(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let detection = komaros_sys::gpu::detect();
    Ok(Json(json!({
        "gpus": detection.gpus,
        "probes": detection.probes,
        "notes": detection.notes,
        "usable_vram_mb": state.snapshot().usable_vram_mb(),
    })))
}

#[derive(Deserialize)]
pub struct GpuPlanRequest {
    pub vendor: String,
    #[serde(default)]
    pub action: Option<String>,
}

/// POST /v1/system/gpu/plan Ă˘â‚¬â€ť planning only; execution needs a separate call.
pub async fn gpu_plan(Json(request): Json<GpuPlanRequest>) -> ApiResult<Json<serde_json::Value>> {
    let vendor = match request.vendor.to_ascii_lowercase().as_str() {
        "nvidia" => komaros_core::resources::GpuVendor::Nvidia,
        "amd" => komaros_core::resources::GpuVendor::Amd,
        "intel" => komaros_core::resources::GpuVendor::Intel,
        "apple" => komaros_core::resources::GpuVendor::Apple,
        other => {
            return Err(ApiError(komaros_core::KomarError::BadRequest(format!(
                "unknown vendor {other}"
            ))))
        }
    };
    let plan = driver::plan(vendor);
    Ok(Json(json!({
        "plan": plan,
        "note": "Nothing was installed. POST /api/system/gpu/driver with the confirmation token to execute an automated plan.",
    })))
}

#[derive(Deserialize)]
pub struct DriverRunRequest {
    pub vendor: String,
    pub confirmation: String,
    #[serde(default = "default_true")]
    pub dry_run: bool,
}

fn default_true() -> bool {
    true
}

/// POST /api/system/gpu/driver
pub async fn gpu_driver(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<DriverRunRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "install a GPU driver")?;
    let vendor = match request.vendor.to_ascii_lowercase().as_str() {
        "nvidia" => komaros_core::resources::GpuVendor::Nvidia,
        "amd" => komaros_core::resources::GpuVendor::Amd,
        "intel" => komaros_core::resources::GpuVendor::Intel,
        _ => {
            return Err(ApiError(komaros_core::KomarError::BadRequest(
                "vendor must be nvidia, amd or intel".into(),
            )))
        }
    };
    let plan = driver::plan(vendor);
    let result = driver::execute(&plan, &request.confirmation, request.dry_run);
    state.audit.record(
        &komaros_core::audit::AuditRecord::new(
            principal.name,
            "gpu.driver",
            plan.vendor.clone(),
            AccessLevel::Admin,
            result.success || request.dry_run,
        )
        .with_detail(format!(
            "dry_run={} steps={}",
            request.dry_run,
            plan.steps.len()
        )),
    );
    Ok(Json(json!({ "plan": plan, "execution": result })))
}

/// GET /v1/system/tailscale
pub async fn tailscale_info() -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(json!({
        "status": tailscale::status(),
        "plan": tailscale::install_plan(),
    })))
}

/// POST /api/system/tailscale/install Ă˘â‚¬â€ť returns the plan, never runs it.
pub async fn tailscale_install(principal: Principal) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "install Tailscale")?;
    Ok(Json(tailscale::install_plan()))
}

#[derive(Deserialize)]
pub struct TailscaleUpRequest {
    #[serde(default)]
    pub auth_key: Option<String>,
}

/// POST /api/system/tailscale/up
pub async fn tailscale_up(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<TailscaleUpRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "join the tailnet")?;
    let config = state.config_snapshot();
    let hostname = config.tailscale.hostname.clone();
    let key = request
        .auth_key
        .or_else(|| state.secrets.get("tailscale.auth_key"));
    let result = tailscale::up(&hostname, key.as_deref());
    state.audit.record(
        &komaros_core::audit::AuditRecord::new(
            principal.name,
            "tailscale.up",
            hostname.clone(),
            AccessLevel::Admin,
            result.is_ok(),
        )
        .with_detail(result.as_ref().err().cloned().unwrap_or_default()),
    );
    match result {
        Ok(text) => Ok(Json(
            json!({ "ok": true, "output": text, "status": tailscale::status() }),
        )),
        Err(e) => Err(ApiError(komaros_core::KomarError::Backend(e))),
    }
}

/// GET /v1/system/services
pub async fn services_list() -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(json!({ "services": services::detect() })))
}

#[derive(Deserialize)]
pub struct ServiceAction {
    pub action: String,
}

/// POST /api/system/services/{name}/action
pub async fn service_action(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
    Json(request): Json<ServiceAction>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "control a service")?;
    let message = services::control(&name, &request.action).map_err(|e| {
        if e.contains("systemd") || e.contains("controllable") {
            ApiError(komaros_core::KomarError::Unsupported(e))
        } else {
            ApiError(komaros_core::KomarError::Backend(e))
        }
    })?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        format!("service.{}", request.action),
        name.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "ok": true, "message": message })))
}

/// GET /v1/system/updates
pub async fn updates_get(state: State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let config = state.config_snapshot();
    let update_config = config.updates.clone();
    // The feed check uses a blocking HTTP client, so it must not run on an
    // async worker (dropping its runtime there aborts the request).
    let result = tokio::task::spawn_blocking(move || {
        updates::check_with_config(komaros_core::VERSION, &update_config)
    })
    .await
    .map_err(|e| ApiError(KomarError::Internal(format!("update task: {e}"))))??;
    let info = result.info.clone();
    let info_json = serde_json::to_value(&info)?;
    Ok(Json(json!({
        "current": info.current,
        "latest": info.latest,
        "available": info.available,
        "notes": info.notes,
        "url": info.download_url,
        "channel": info.channel,
        "signature_verified": result.signed,
        "update": info_json,
    })))
}

/// POST /v1/system/update/check
pub async fn updates_check(state: State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let config = state.config_snapshot();
    let update_config = config.updates.clone();
    let result = tokio::task::spawn_blocking(move || {
        updates::check_with_config(komaros_core::VERSION, &update_config)
    })
    .await
    .map_err(|e| ApiError(KomarError::Internal(format!("update task: {e}"))))??;
    let info = result.info.clone();
    let info_json = serde_json::to_value(&info)?;
    Ok(Json(json!({
        "current": info.current,
        "latest": info.latest,
        "available": info.available,
        "notes": info.notes,
        "url": info.download_url,
        "signature_verified": result.signed,
        "update": info_json,
    })))
}

#[derive(Deserialize, Default)]
pub struct BackupRequest {
    #[serde(default)]
    pub include_models: bool,
    #[serde(default)]
    pub destination: Option<String>,
}

/// POST /api/system/backup
pub async fn backup_create(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<BackupRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "create a backup")?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let dest = request
        .destination
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| state.paths.backups_dir.join(format!("komaros-{stamp}.zip")));
    let info = backup::create(&state.paths, &dest, request.include_models)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "backup.create",
        info.path.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({
        "backup": info,
        "path": info.path,
        "size_bytes": info.size_bytes,
    })))
}

#[derive(Deserialize)]
pub struct RestoreRequest {
    pub path: String,
    #[serde(default)]
    pub confirmation: Option<String>,
    #[serde(default)]
    pub confirm: Option<bool>,
}

/// POST /api/system/restore
pub async fn backup_restore(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<RestoreRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "restore a backup")?;
    let token = request
        .confirmation
        .clone()
        .or_else(|| {
            request
                .confirm
                .unwrap_or(false)
                .then(|| "RESTORE-KOMAROS".to_string())
        })
        .unwrap_or_default();
    let archive = std::path::PathBuf::from(&request.path);
    let info = backup::restore(&archive, &state.paths, &token)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "backup.restore",
        request.path,
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({
        "restore": info,
        "notice": "restart komarosd to reload configuration and database state"
    })))
}

#[derive(Deserialize)]
pub struct BenchmarkQuery {
    #[serde(default = "default_true")]
    pub quick: bool,
}

/// GET /v1/system/benchmark
pub async fn benchmark_run(
    State(state): State<SharedState>,
    Query(query): Query<BenchmarkQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let paths = state.paths.clone();
    let quick = query.quick;
    let report = tokio::task::spawn_blocking(move || benchmark::run(&paths, quick))
        .await
        .map_err(|e| ApiError(KomarError::Internal(format!("benchmark task: {e}"))))?;
    Ok(Json(json!({ "benchmark": report })))
}

/// GET /api/system/compute-mode
pub async fn compute_mode_get(
    State(state): State<SharedState>,
) -> ApiResult<Json<serde_json::Value>> {
    let config = state.config_snapshot();
    Ok(Json(json!({
        "mode": config.ai.compute_mode,
        "modes": ["CPU_ONLY", "GPU_ONLY", "HYBRID", "AUTO"],
        "note": "AUTO picks GPU when the model fits in free VRAM, otherwise hybrid or CPU.",
    })))
}

#[derive(Deserialize)]
pub struct ComputeModeRequest {
    pub mode: String,
}

/// PUT /api/system/compute-mode
pub async fn compute_mode_put(
    State(state): State<SharedState>,
    principal: Principal,
    Json(request): Json<ComputeModeRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    principal.require(AccessLevel::User, "change compute mode")?;
    let mode: komaros_ai::ComputeMode = request.mode.parse()?;
    let mut config = state.config_snapshot();
    config.ai.compute_mode = mode.as_str().to_string();
    state.update_config(config)?;
    Ok(Json(json!({ "mode": mode.as_str() })))
}

/// GET /v1/system/summary Ă˘â‚¬â€ť the compact payload the dashboard polls.
pub async fn summary(State(state): State<SharedState>) -> ApiResult<Json<serde_json::Value>> {
    let snapshot = state.snapshot();
    let jobs = state.store.list_jobs(None, 20)?;
    let power = state.power.lock().unwrap_or_else(|e| e.into_inner());
    Ok(Json(json!({
        "hardware": komaros_sys::hardware::summary(&snapshot),
        "power": { "profile": power.profile(), "battery": power.last_battery() },
        "jobs": jobs,
        "backends": state.registry.cached_statuses(),
        "at": chrono::Utc::now().to_rfc3339(),
    })))
}

/// Small helper used by tests and the CLI: describe the running product.
pub fn product_line(edition: &str) -> String {
    format!(
        "{} {} ({})",
        komaros_core::PRODUCT,
        komaros_core::VERSION,
        edition
    )
}

#[allow(dead_code)]
fn _assert_arc_send_sync(state: &Arc<crate::state::AppState>) {
    fn assert_send_sync<T: Send + Sync>(_: &T) {}
    assert_send_sync(state);
}
