use axum::extract::{Path, Query, State};
use axum::Json;
use komaros_core::permissions::{check, AccessLevel};
use komaros_core::KomarError;
use komaros_tools::catalog::{self, Category};
use komaros_tools::manager::{ExecutionRequest, InstallPlan};
use komaros_tools::plugins;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

#[derive(Deserialize)]
pub struct ToolQuery {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub versions: bool,
}

/// GET /v1/tools
pub async fn list(
    State(state): State<SharedState>,
    Query(query): Query<ToolQuery>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let mut tools = state.tools.statuses(query.versions);
    if let Some(category) = query.category {
        tools.retain(|t| t.category == category);
    }
    let categories: Vec<Value> = [
        Category::InformationGathering,
        Category::Web,
        Category::Network,
        Category::Wireless,
        Category::ReverseEngineering,
        Category::Forensics,
        Category::Password,
        Category::Fuzzing,
        Category::Vulnerability,
        Category::System,
    ]
    .into_iter()
    .map(|c| json!({"id": c.id(), "label": c.label(), "metapackage": c.kali_metapackage()}))
    .collect();
    Ok(Json(json!({
        "tools": tools,
        "categories": categories,
        "installed": tools.iter().filter(|t| t.installed).count(),
        "note": "Availability is probed on PATH; installation is a separate confirmed action."
    })))
}

#[derive(Deserialize)]
pub struct ExecuteBody {
    #[serde(default, alias = "name")]
    pub tool: Option<String>,
    #[serde(default)]
    pub command: Option<Vec<String>>,
    #[serde(default)]
    pub args: Option<Value>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub confirmation: Option<String>,
    #[serde(default)]
    pub confirm: Option<bool>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub sandbox: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
}

/// Convert the panel's `{param: value}` object (or a plain string / array) into
/// argv in the catalog's declared parameter order.
fn args_to_argv(tool: Option<&str>, args: Option<Value>) -> Vec<String> {
    let value = match args {
        None | Some(Value::Null) => return vec![],
        Some(Value::Array(items)) => {
            return items
                .into_iter()
                .filter_map(|v| match v {
                    Value::String(s) => Some(s),
                    Value::Number(n) => Some(n.to_string()),
                    Value::Bool(b) => b.then(|| "true".to_string()),
                    _ => None,
                })
                .collect()
        }
        Some(Value::String(s)) => return s.split_whitespace().map(str::to_string).collect(),
        Some(Value::Number(n)) => return vec![n.to_string()],
        Some(Value::Bool(b)) => return if b { vec!["true".into()] } else { vec![] },
        Some(Value::Object(map)) => map,
    };
    let order: Vec<String> = tool
        .and_then(catalog::by_id)
        .map(|spec| spec.args.iter().map(|a| a.name.to_string()).collect())
        .unwrap_or_else(|| value.keys().cloned().collect());
    let mut argv = vec![];
    for name in order {
        let Some(item) = value.get(&name) else {
            continue;
        };
        match item {
            Value::String(s) if !s.trim().is_empty() => argv.push(s.clone()),
            Value::Number(n) => argv.push(n.to_string()),
            Value::Bool(true) => argv.push(format!("--{name}")),
            Value::Array(items) => {
                for v in items {
                    if let Some(s) = v.as_str() {
                        argv.push(s.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    argv
}

/// POST /v1/tools/execute (also /v1/tools/run)
pub async fn execute(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<ExecuteBody>,
) -> ApiResult<Json<Value>> {
    let requested = body
        .level
        .as_deref()
        .map(|l| l.parse::<AccessLevel>())
        .transpose()?
        .unwrap_or(AccessLevel::User);
    // Never let a caller claim more rights than the principal holds.
    let effective = if requested > principal.level {
        principal.level
    } else {
        requested
    };
    let confirmation = body.confirmation.clone().or_else(|| {
        (body.confirm == Some(true))
            .then(|| {
                body.tool
                    .as_deref()
                    .map(komaros_tools::ToolManager::confirmation_for)
            })
            .flatten()
    });
    let args = args_to_argv(body.tool.as_deref(), body.args);
    let tools = state.tools.clone();
    let actor = principal.name.clone();
    let request = ExecutionRequest {
        tool: body.tool.clone(),
        command: body.command.clone(),
        args,
        level: effective,
        confirmation,
        timeout_secs: body.timeout_secs,
        sandbox: body.sandbox,
        image: body.image,
    };
    let outcome = tokio::task::spawn_blocking(move || tools.execute(&actor, request))
        .await
        .map_err(|e| ApiError(KomarError::Internal(format!("tool task: {e}"))))?;
    match outcome {
        Ok(result) => {
            state
                .events
                .notice("info", format!("tool {} finished", result.tool));
            Ok(Json(json!({ "result": result })))
        }
        Err(e) => Err(ApiError(e)),
    }
}

/// POST /v1/tools/{tool}/run — the panel's fallback shape.
pub async fn execute_named(
    State(state): State<SharedState>,
    Path(tool): Path<String>,
    principal: Principal,
    Json(mut body): Json<ExecuteBody>,
) -> ApiResult<Json<Value>> {
    if body.tool.is_none() {
        body.tool = Some(tool);
    }
    execute(State(state), principal, Json(body)).await
}

/// GET /api/tools/confirmation/{tool}
pub async fn confirmation(Path(tool): Path<String>) -> ApiResult<Json<Value>> {
    let required = match catalog::by_id(&tool) {
        Some(spec) => spec.level,
        None => AccessLevel::Root,
    };
    Ok(Json(json!({
        "tool": tool,
        "required_level": required,
        "confirmation": komaros_tools::ToolManager::confirmation_for(&tool),
    })))
}

/// GET /api/tools/profiles
pub async fn profiles() -> ApiResult<Json<Value>> {
    let profiles: Vec<Value> = catalog::profiles()
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "label": p.label,
                "description": p.description,
                "tools": p.tools,
                "metapackages": p.metapackages,
            })
        })
        .collect();
    Ok(Json(json!({ "profiles": profiles })))
}

/// GET /api/tools/kali/categories
pub async fn kali_categories() -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "categories": catalog::kali_categories(),
        "note": "Kali metapackages are only installable on Kali/Debian-based systems; other distributions get individual packages."
    })))
}

#[derive(Deserialize)]
pub struct InstallBody {
    pub profile: String,
    #[serde(default)]
    pub confirmation: Option<String>,
    #[serde(default = "default_true")]
    pub dry_run: bool,
}

fn default_true() -> bool {
    true
}

/// POST /api/tools/install
pub async fn install(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<InstallBody>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "install tool packages")?;
    let plan: InstallPlan = state.tools.install_plan(&body.profile)?;
    if body.dry_run {
        return Ok(Json(json!({ "plan": plan, "executed": false })));
    }
    let confirmation = body.confirmation.ok_or_else(|| {
        ApiError(KomarError::PermissionDenied(
            "confirmation token required".into(),
        ))
    })?;
    let results = state.tools.install(&principal.name, &plan, &confirmation)?;
    Ok(Json(json!({
        "plan": plan,
        "executed": true,
        "results": results.iter().map(|(pkg, ok, out)| json!({
            "package": pkg, "success": ok, "output": out
        })).collect::<Vec<_>>(),
    })))
}

/// GET /api/tools/history
pub async fn history(
    State(state): State<SharedState>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "read tool history")?;
    let runs = state.tools.history();
    Ok(Json(json!({ "runs": runs })))
}

/// GET /api/plugins
pub async fn plugins_list(
    State(state): State<SharedState>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "list plugins")?;
    let installed = plugins::list(&state.paths.plugins_dir)?;
    Ok(Json(json!({
        "plugins": installed.iter().map(|p| json!({
            "name": p.manifest.name,
            "version": p.manifest.version,
            "author": p.manifest.author,
            "license": p.manifest.license,
            "description": p.manifest.description,
            "kind": p.manifest.kind,
            "enabled": p.enabled,
            "permissions": p.manifest.permissions,
            "tools": p.manifest.tools,
            "dir": p.dir,
        })).collect::<Vec<_>>(),
        "plugins_dir": state.paths.plugins_dir.display().to_string(),
    })))
}

#[derive(Deserialize)]
pub struct PluginInstall {
    pub path: String,
}

/// POST /api/plugins/install
pub async fn plugins_install(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<PluginInstall>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "install a plugin")?;
    let installed = plugins::install(&state.paths.plugins_dir, std::path::Path::new(&body.path))?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "plugin.install",
        installed.manifest.name.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({
        "installed": installed.manifest,
        "enabled": false,
        "note": "review the permissions, then enable the plugin explicitly"
    })))
}

#[derive(Deserialize)]
pub struct EnableBody {
    pub enabled: bool,
}

/// PATCH /api/plugins/{name}
pub async fn plugins_enable(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
    Json(body): Json<EnableBody>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "enable a plugin")?;
    plugins::set_enabled(&state.paths.plugins_dir, &name, body.enabled)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "plugin.enable",
        name,
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "enabled": body.enabled })))
}

/// DELETE /api/plugins/{name}
pub async fn plugins_remove(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "remove a plugin")?;
    plugins::remove(&state.paths.plugins_dir, &name)?;
    Ok(Json(json!({ "removed": true })))
}

#[derive(Deserialize)]
pub struct PluginCall {
    pub tool: String,
    #[serde(default)]
    pub arguments: Value,
}

/// POST /api/plugins/{name}/call
pub async fn plugins_call(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
    Json(body): Json<PluginCall>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "call a plugin")?;
    let result = plugins::call(&state.paths.plugins_dir, &name, &body.tool, body.arguments).await?;
    state.audit.record(
        &komaros_core::audit::AuditRecord::new(
            principal.name,
            "plugin.call",
            format!("{name}:{}", body.tool),
            AccessLevel::User,
            true,
        )
        .with_detail(format!("{} ms", result.duration_ms)),
    );
    Ok(Json(json!({ "result": result })))
}

/// Helper for tests: whether a principal can run a catalog tool.
pub fn can_run(level: AccessLevel, tool: &str) -> bool {
    catalog::by_id(tool)
        .map(|spec| check(level, spec.level).allowed)
        .unwrap_or(false)
}
