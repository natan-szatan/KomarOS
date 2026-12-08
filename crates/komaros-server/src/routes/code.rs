use std::path::PathBuf;

use axum::extract::{Query, State};
use axum::Json;
use komaros_code::{edit, git, impact, index, map, testrun};
use komaros_core::permissions::AccessLevel;
use komaros_core::{ids, KomarError};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

#[derive(Deserialize)]
pub struct MapRequest {
    pub path: String,
    #[serde(default = "default_true")]
    pub write: bool,
}

fn default_true() -> bool {
    true
}

/// POST /api/code/map
pub async fn build_map(
    State(_state): State<SharedState>,
    _principal: Principal,
    Json(body): Json<MapRequest>,
) -> ApiResult<Json<Value>> {
    let root = PathBuf::from(&body.path);
    let index = tokio::task::spawn_blocking({
        let root = root.clone();
        move || index::index(&root)
    })
    .await
    .map_err(|e| ApiError(KomarError::Internal(format!("index task: {e}"))))??;
    let arch = map::build(&root, &index)?;
    let issues = map::validate(&arch);
    let mut paths = None;
    if body.write {
        match map::write(&root, &arch) {
            Ok((json_path, html_path)) => {
                paths = Some(json!({
                    "json": json_path.display().to_string(),
                    "html": html_path.display().to_string(),
                }))
            }
            Err(e) => tracing::warn!(error = %e, "cannot persist repomap"),
        }
    }
    let arch_value = serde_json::to_value(&arch)?;
    let nodes = arch_value
        .get("nodes")
        .cloned()
        .unwrap_or(Value::Array(vec![]));
    let edges = arch_value
        .get("edges")
        .cloned()
        .unwrap_or(Value::Array(vec![]));
    Ok(Json(json!({
        "map": arch_value,
        "nodes": nodes,
        "edges": edges,
        "graph": {
            "nodes": nodes,
            "edges": edges,
        },
        "validation": issues,
        "files": paths,
        "index": {
            "files": index.stats.files,
            "lines": index.stats.lines,
            "symbols": index.symbols.len(),
            "imports": index.imports.len(),
        }
    })))
}

#[derive(Deserialize)]
pub struct ImpactRequest {
    pub path: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default = "default_depth")]
    pub depth: usize,
}

fn default_depth() -> usize {
    4
}

/// POST /api/code/impact
pub async fn analyse_impact(
    _principal: Principal,
    Json(body): Json<ImpactRequest>,
) -> ApiResult<Json<Value>> {
    let given = PathBuf::from(&body.path);
    let (root, mut files) = if given.is_file() {
        let root = given
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let name = given
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        (root, vec![name])
    } else {
        (given, body.files.clone())
    };
    let index = tokio::task::spawn_blocking({
        let root = root.clone();
        move || index::index(&root)
    })
    .await
    .map_err(|e| ApiError(KomarError::Internal(format!("index task: {e}"))))??;
    if files.is_empty() {
        files = git::current_changes(&root).unwrap_or_default();
    }
    if let Some(symbol) = &body.symbol {
        let hits: Vec<Value> = index
            .symbols
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(symbol))
            .map(|s| json!({"file": s.file, "line": s.line, "kind": s.kind, "name": s.name}))
            .collect();
        if !hits.is_empty() {
            files = hits
                .iter()
                .filter_map(|h| h["file"].as_str().map(str::to_string))
                .collect::<Vec<_>>();
            files.sort();
            files.dedup();
        }
    }
    let report = impact::analyse(&index, &files, body.depth.clamp(1, 10));
    Ok(Json(
        json!({ "impact": report, "root": root.display().to_string() }),
    ))
}

#[derive(Deserialize)]
pub struct SearchRequest {
    pub path: String,
    pub query: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_limit() -> usize {
    50
}

/// POST /api/code/search
pub async fn search(
    _principal: Principal,
    Json(body): Json<SearchRequest>,
) -> ApiResult<Json<Value>> {
    let index = tokio::task::spawn_blocking({
        let root = PathBuf::from(&body.path);
        move || index::index(&root)
    })
    .await
    .map_err(|e| ApiError(KomarError::Internal(format!("index task: {e}"))))??;
    let symbols = index.search_symbols(&body.query, body.limit.clamp(1, 200));
    let files: Vec<&str> = index
        .files
        .iter()
        .filter(|f| {
            f.path
                .to_ascii_lowercase()
                .contains(&body.query.to_ascii_lowercase())
        })
        .take(50)
        .map(|f| f.path.as_str())
        .collect();
    let results: Vec<Value> = symbols
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "symbol": s.name,
                "kind": s.kind,
                "path": s.file,
                "file": s.file,
                "line": s.line,
            })
        })
        .collect();
    Ok(Json(json!({
        "symbols": symbols,
        "results": results,
        "matches": results,
        "files": files,
        "indexed_files": index.stats.files,
    })))
}

#[derive(Deserialize)]
pub struct ReadRequest {
    pub path: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub start_line: usize,
    #[serde(default)]
    pub max_lines: usize,
}

/// POST /api/code/read
pub async fn read(_principal: Principal, Json(body): Json<ReadRequest>) -> ApiResult<Json<Value>> {
    if let Some(file) = body.file.as_deref().filter(|f| !f.trim().is_empty()) {
        let text = index::read_file(
            &PathBuf::from(&body.path),
            file,
            body.start_line,
            body.max_lines,
        )?;
        return Ok(Json(json!({ "file": file, "text": text })));
    }
    // The UI sends the absolute file path directly. Read it, but never follow it
    // outside the stated path and cap the size.
    let path = std::fs::canonicalize(&body.path)
        .map_err(|e| ApiError(KomarError::NotFound(format!("{}: {e}", body.path))))?;
    if !path.is_file() {
        return Err(ApiError(KomarError::BadRequest(format!(
            "{} is not a file",
            path.display()
        ))));
    }
    let meta = std::fs::metadata(&path)?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err(ApiError(KomarError::BadRequest(
            "file is larger than 4 MB; use search or a bounded slice".into(),
        )));
    }
    let content = std::fs::read_to_string(&path)?;
    let text = if body.max_lines == 0 {
        content
    } else {
        content
            .lines()
            .skip(body.start_line.saturating_sub(1))
            .take(body.max_lines.min(4000))
            .enumerate()
            .map(|(i, line)| format!("{:>5}  {}", body.start_line + i, line))
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Json(json!({
        "file": path.display().to_string(),
        "path": body.path,
        "text": text,
        "lines": text.lines().count(),
    })))
}

#[derive(Deserialize)]
pub struct EditRequest {
    pub path: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub old: Option<String>,
    #[serde(default)]
    pub new: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub confirmation: Option<String>,
    #[serde(default)]
    pub confirm: Option<bool>,
}

/// POST /api/code/edit — two shapes:
/// * `{path, file, old, new}` replaces exactly one occurrence;
/// * `{path, content}` rewrites a whole file (the path names the file).
/// Both keep a backup and require explicit confirmation.
pub async fn apply_edit(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<EditRequest>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "edit a project file")?;
    let confirmed =
        body.confirmation.as_deref() == Some("APPLY-EDIT") || body.confirm == Some(true);
    if !confirmed {
        return Err(ApiError(KomarError::PermissionDenied(
            "editing requires confirmation (confirm:true or confirmation:\"APPLY-EDIT\")".into(),
        )));
    }
    let (root, file, result) = if let Some(content) = body.content {
        let target = PathBuf::from(&body.path);
        let explicit_root = body.file.as_ref().map(|_| PathBuf::from(&body.path));
        if let Some(root) = explicit_root {
            let file = body.file.clone().unwrap_or_default();
            let result = edit::write_file(&root, &file, &content)?;
            (root, file, json!(result))
        } else {
            let canonical = std::fs::canonicalize(&target).map_err(|e| {
                ApiError(KomarError::NotFound(format!("{}: {e}", target.display())))
            })?;
            let root = canonical
                .parent()
                .map(|p| p.to_path_buf())
                .ok_or_else(|| ApiError(KomarError::BadRequest("file has no parent".into())))?;
            let name = canonical
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let result = edit::write_file(&root, &name, &content)?;
            (root, name, json!(result))
        }
    } else {
        let root = PathBuf::from(&body.path);
        let file = body
            .file
            .clone()
            .ok_or_else(|| ApiError(KomarError::BadRequest("file is required".into())))?;
        let old = body
            .old
            .clone()
            .ok_or_else(|| ApiError(KomarError::BadRequest("old text is required".into())))?;
        let new = body
            .new
            .clone()
            .ok_or_else(|| ApiError(KomarError::BadRequest("new text is required".into())))?;
        let result = edit::replace(&root, &file, &old, &new)?;
        (root, file, json!(result))
    };
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "code.edit",
        format!("{}/{}", root.display(), file),
        AccessLevel::Admin,
        true,
    ));
    state.events.notice("info", format!("edited {file}"));
    Ok(Json(json!({ "edit": result })))
}

#[derive(Deserialize)]
pub struct WriteFileRequest {
    pub path: String,
    pub file: String,
    pub content: String,
    #[serde(default)]
    pub confirmation: String,
}

/// POST /api/code/write
pub async fn write_file(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<WriteFileRequest>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "write a project file")?;
    if body.confirmation != "APPLY-EDIT" {
        return Err(ApiError(KomarError::PermissionDenied(
            "writing requires confirmation APPLY-EDIT".into(),
        )));
    }
    let result = edit::write_file(&PathBuf::from(&body.path), &body.file, &body.content)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "code.write",
        format!("{}/{}", body.path, body.file),
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "write": result })))
}

#[derive(Deserialize)]
pub struct RevertRequest {
    pub path: String,
    pub file: String,
    pub backup: String,
    #[serde(default)]
    pub confirmation: String,
}

/// POST /api/code/revert
pub async fn revert(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<RevertRequest>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "revert a file")?;
    if body.confirmation != "REVERT-EDIT" {
        return Err(ApiError(KomarError::PermissionDenied(
            "revert requires confirmation REVERT-EDIT".into(),
        )));
    }
    let message = edit::revert(&PathBuf::from(&body.path), &body.file, &body.backup)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "code.revert",
        body.file,
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "message": message })))
}

#[derive(Deserialize)]
pub struct PathRequest {
    pub path: String,
}

/// POST /api/code/backups
pub async fn backups(
    _principal: Principal,
    Json(body): Json<PathRequest>,
) -> ApiResult<Json<Value>> {
    let list = edit::list_backups(&PathBuf::from(&body.path))?;
    Ok(Json(json!({ "backups": list })))
}

#[derive(Deserialize)]
pub struct TestRequest {
    pub path: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default = "default_test_timeout")]
    pub timeout_secs: u64,
}

fn default_test_timeout() -> u64 {
    900
}

/// POST /api/code/test
pub async fn run_tests(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<TestRequest>,
) -> ApiResult<Json<Value>> {
    let root = PathBuf::from(&body.path);
    let plans = testrun::detect(&root);
    let kind = body
        .kind
        .or_else(|| plans.iter().find(|p| p.available).map(|p| p.kind.clone()))
        .ok_or_else(|| {
            ApiError(KomarError::Unsupported(
                "no supported test runner detected in this project".into(),
            ))
        })?;
    let run = testrun::run(&root, &kind, body.timeout_secs).await?;
    state.audit.record(
        &komaros_core::audit::AuditRecord::new(
            principal.name,
            "code.tests",
            body.path.clone(),
            AccessLevel::User,
            true,
        )
        .with_detail(format!("{} success={}", run.command, run.success)),
    );
    state.events.notice(
        "info",
        format!(
            "tests: {} ({})",
            run.command,
            if run.success { "passed" } else { "failed" }
        ),
    );
    Ok(Json(json!({ "tests": run, "plans": plans })))
}

/// GET /api/code/projects
pub async fn projects(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let root = &state.paths.workspace_dir;
    let mut entries = vec![];
    if let Ok(read) = std::fs::read_dir(root) {
        for entry in read.flatten().take(200) {
            let path = entry.path();
            if path.is_dir() {
                entries.push(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "path": path.display().to_string(),
                    "is_git": path.join(".git").exists(),
                    "has_cargo": path.join("Cargo.toml").exists(),
                    "has_package": path.join("package.json").exists(),
                }));
            }
        }
    }
    Ok(Json(json!({
        "workspace": root.display().to_string(),
        "projects": entries,
        "note": "place repositories under the workspace directory to give agents a project root",
    })))
}

#[derive(Deserialize)]
pub struct GitQuery {
    pub path: String,
    #[serde(default)]
    pub limit: usize,
}

/// POST /api/code/git/status
pub async fn git_status(
    _principal: Principal,
    Json(body): Json<PathRequest>,
) -> ApiResult<Json<Value>> {
    let root = PathBuf::from(&body.path);
    if !git::is_repo(&root) {
        return Ok(Json(json!({ "is_repo": false })));
    }
    let status = git::status(&root)?;
    let diff = git::diff_stat(&root).unwrap_or_default();
    Ok(Json(
        json!({ "is_repo": true, "status": status, "diff_stat": diff }),
    ))
}

/// POST /api/code/git/log
pub async fn git_log(_principal: Principal, Json(body): Json<GitQuery>) -> ApiResult<Json<Value>> {
    let log = git::log(&PathBuf::from(&body.path), body.limit.max(1))?;
    Ok(Json(json!({ "log": log })))
}

#[derive(Deserialize)]
pub struct CommitRequest {
    pub path: String,
    pub message: String,
    #[serde(default)]
    pub confirmation: String,
    #[serde(default)]
    pub files: Vec<String>,
}

/// POST /api/code/git/commit
pub async fn git_commit(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<CommitRequest>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "create a git commit")?;
    let root = PathBuf::from(&body.path);
    let staged = git::stage(&root, &body.files)?;
    let result = git::commit(&root, &body.message, &body.confirmation)?;
    state.audit.record(
        &komaros_core::audit::AuditRecord::new(
            principal.name,
            "git.commit",
            body.path,
            AccessLevel::Admin,
            true,
        )
        .with_detail(format!("{} {}", staged, result.hash)),
    );
    Ok(Json(json!({ "commit": result, "staged": staged })))
}

#[derive(Deserialize)]
pub struct NewProject {
    pub name: String,
    pub description: Option<String>,
}

/// POST /api/code/project — create a scratch project directory.
pub async fn create_project(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<NewProject>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "create a project folder")?;
    let name = body.name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError(KomarError::BadRequest(
            "project name must be alphanumeric with - or _".into(),
        )));
    }
    let root = state.paths.workspace_dir.join(name);
    if root.exists() {
        return Err(ApiError(KomarError::Conflict(format!(
            "{} already exists",
            root.display()
        ))));
    }
    std::fs::create_dir_all(&root)?;
    if let Some(description) = body.description {
        std::fs::write(
            root.join("README.md"),
            format!("# {name}\n\n{}\n", description.trim()),
        )?;
    }
    let index = index::index(&root)?;
    let arch = map::build(&root, &index)?;
    map::write(&root, &arch).ok();
    Ok(Json(json!({
        "project": {
            "name": name,
            "path": root.display().to_string(),
            "id": ids::new_id("prj"),
        },
        "map_nodes": arch.nodes.len(),
    })))
}

/// GET /v1/system/…. Small helper reused by the UI.
pub fn project_summary(root: &std::path::Path) -> Value {
    match index::index(root) {
        Ok(idx) => json!({
            "root": root.display().to_string(),
            "files": idx.stats.files,
            "lines": idx.stats.lines,
            "languages": idx.stats.languages,
            "symbols": idx.symbols.len(),
        }),
        Err(e) => json!({"root": root.display().to_string(), "error": e.to_string()}),
    }
}

#[allow(dead_code)]
fn _query_helper(_: Query<PathRequest>) {}
