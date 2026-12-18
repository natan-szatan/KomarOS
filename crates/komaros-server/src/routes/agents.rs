use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use komaros_agents::orchestrator::{ProgressSink, TaskRequest};
use komaros_agents::{roles, Orchestrator, RegistryBrain};
use komaros_core::permissions::{check, AccessLevel};
use komaros_core::{ids, KomarError};
use komaros_store::{AgentRecord, JobRecord};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::{level_to_role, role_to_level, Principal};
use crate::error::{ApiError, ApiResult, SharedState};

/// GET /v1/agents
pub async fn list(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let stored = state.store.list_agents()?;
    let config = state.config_snapshot();
    let agents: Vec<Value> = stored
        .into_iter()
        .map(|a| {
            let spec = roles::find(&a.name);
            json!({
                "id": a.id,
                "name": a.name,
                "role": a.role,
                "model": if a.model.is_empty() { config.ai.default_model.clone() } else { a.model },
                "tools": a.tools,
                "level": a.level,
                "enabled": a.enabled,
                "description": spec.as_ref().map(|s| s.description.clone()).unwrap_or_default(),
            })
        })
        .collect();
    Ok(Json(json!({ "agents": agents, "object": "list" })))
}

/// GET /api/agents/roles
pub async fn role_catalog() -> ApiResult<Json<Value>> {
    let roster: Vec<Value> = roles::default_agents()
        .into_iter()
        .map(|a| {
            json!({
                "name": a.name,
                "role": a.role,
                "description": a.description,
                "tools": a.tools,
                "level": a.level,
                "model_hint": a.model_hint,
            })
        })
        .collect();
    Ok(Json(json!({ "roles": roster })))
}

#[derive(Deserialize)]
pub struct UpsertAgent {
    pub name: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// POST /api/agents
pub async fn create(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<UpsertAgent>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "create an agent")?;
    if body.name.trim().is_empty() || body.name.len() > 64 {
        return Err(ApiError(KomarError::BadRequest(
            "agent name must be 1-64 characters".into(),
        )));
    }
    let spec = roles::find(&body.name);
    let level = body
        .level
        .as_deref()
        .map(|l| l.parse::<AccessLevel>())
        .transpose()?
        .unwrap_or(spec.as_ref().map(|s| s.level).unwrap_or(AccessLevel::User));
    let config = state.config_snapshot();
    if level > config.security.max_agent_level {
        return Err(ApiError(KomarError::PermissionDenied(format!(
            "agents may not exceed {}",
            config.security.max_agent_level
        ))));
    }
    let record = AgentRecord {
        id: ids::new_agent_id(),
        name: body.name.clone(),
        role: body
            .role
            .or_else(|| spec.as_ref().map(|s| s.role.clone()))
            .unwrap_or_else(|| "assistant".into()),
        model: body.model.unwrap_or_default(),
        tools: body
            .tools
            .or_else(|| spec.as_ref().map(|s| s.tools.clone()))
            .unwrap_or_default(),
        level: level.as_str().into(),
        enabled: body.enabled.unwrap_or(true),
        system_prompt: body
            .system_prompt
            .or_else(|| spec.as_ref().map(|s| s.system_prompt.clone()))
            .unwrap_or_else(|| roles::default_agents()[0].system_prompt.clone()),
    };
    state.store.upsert_agent(&record)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "agent.upsert",
        body.name,
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "agent": record })))
}

#[derive(Deserialize)]
pub struct PatchAgent {
    pub model: Option<String>,
    pub level: Option<String>,
    pub enabled: Option<bool>,
    pub system_prompt: Option<String>,
    pub tools: Option<Vec<String>>,
}

/// PATCH /api/agents/{name}
pub async fn patch(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
    Json(body): Json<PatchAgent>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "edit an agent")?;
    let mut record = state
        .store
        .get_agent(&name)?
        .ok_or_else(|| ApiError(KomarError::NotFound(name.clone())))?;
    if let Some(model) = body.model {
        record.model = model;
    }
    if let Some(level) = body.level {
        let level: AccessLevel = level.parse()?;
        let config = state.config_snapshot();
        if level > config.security.max_agent_level {
            return Err(ApiError(KomarError::PermissionDenied(format!(
                "agents may not exceed {}",
                config.security.max_agent_level
            ))));
        }
        record.level = level.as_str().into();
    }
    if let Some(enabled) = body.enabled {
        record.enabled = enabled;
    }
    if let Some(prompt) = body.system_prompt {
        record.system_prompt = prompt;
    }
    if let Some(tools) = body.tools {
        record.tools = tools;
    }
    state.store.upsert_agent(&record)?;
    Ok(Json(json!({ "agent": record })))
}

/// DELETE /api/agents/{name}
pub async fn delete(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "delete an agent")?;
    if roles::find(&name).is_some() {
        // Built-in roles can be disabled but not removed, so a later update
        // cannot silently resurrect a deleted custom configuration.
        state.store.set_agent_enabled(&name, false)?;
        return Ok(Json(
            json!({ "disabled": true, "note": "built-in roles are disabled, not deleted" }),
        ));
    }
    let removed = state.store.delete_agent(&name)?;
    if !removed {
        return Err(ApiError(KomarError::NotFound(name)));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct RunRequest {
    pub task: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub agents: Vec<String>,
    /// Compatibility with the panel's single-agent selector.
    #[serde(default)]
    pub agent: Option<String>,
    /// Compatibility with the panel's team selector.
    #[serde(default)]
    pub team: Option<Vec<String>>,
    /// Optional explicit engine backend: "cpu" or "gpu".
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub run_tests: bool,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub session: Option<String>,
}

struct JobSink {
    state: Arc<crate::state::AppState>,
    job: String,
}

impl ProgressSink for JobSink {
    fn stage(&self, stage: &str, status: &str, detail: &str) {
        let _ = self.state.store.add_job_event(
            &self.job,
            "stage",
            &json!({"stage": stage, "status": status, "detail": detail}),
        );
        self.state
            .events
            .progress(&self.job, 0.0, format!("{stage}: {status}"));
    }

    fn progress(&self, value: f32, stage: &str) {
        let _ = self
            .state
            .store
            .job_progress(&self.job, value as f64, stage);
        self.state.events.progress(&self.job, value, stage);
    }
}

/// POST /v1/agents/run
pub async fn run(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<RunRequest>,
) -> ApiResult<Json<Value>> {
    if body.task.trim().is_empty() {
        return Err(ApiError(KomarError::BadRequest("task is required".into())));
    }
    let config = state.config_snapshot();
    if !config.agents.enabled {
        return Err(ApiError(KomarError::Unsupported(
            "the multi-agent system is disabled in configuration".into(),
        )));
    }
    let level = body
        .level
        .as_deref()
        .map(|l| l.parse::<AccessLevel>())
        .transpose()?
        .unwrap_or(config.security.agent_default_level);
    if !check(principal.level, level).allowed {
        return Err(ApiError(KomarError::PermissionDenied(format!(
            "cannot run agents at {level} with {} rights",
            principal.level
        ))));
    }
    if level > config.security.max_agent_level {
        return Err(ApiError(KomarError::PermissionDenied(format!(
            "agents may not run above {}",
            config.security.max_agent_level
        ))));
    }
    let model = body
        .model
        .clone()
        .filter(|m| !m.trim().is_empty())
        .unwrap_or(config.ai.default_model.clone());
    if model.trim().is_empty() {
        return Err(ApiError(KomarError::BadRequest(
            "no model configured for the agents".into(),
        )));
    }
    let requested_agents = if !body.agents.is_empty() {
        body.agents.clone()
    } else if let Some(team) = body.team.as_ref() {
        team.clone()
    } else if let Some(agent) = body.agent.as_ref() {
        vec![agent.clone()]
    } else {
        Vec::new()
    };
    let agent_label = requested_agents
        .first()
        .cloned()
        .unwrap_or_else(|| "orchestrator".into());
    let job_backend = match body
        .backend
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("gpu") => "gpu".to_string(),
        Some("cpu") => "cpu".to_string(),
        _ => crate::job_monitor::backend_for_model(&model, &config.ai.default_backend),
    };
    let job_id = ids::new_job_id();
    let job = JobRecord {
        id: job_id.clone(),
        kind: "agent_task".into(),
        status: "queued".into(),
        priority: 5,
        agent: agent_label,
        session: body.session.clone().unwrap_or_default(),
        parent: None,
        input: json!({
            "task": body.task.clone(),
            "model": model,
            "agents": requested_agents.clone(),
            "backend": job_backend.clone(),
            "level": level.as_str(),
            "workspace": body.workspace,
            "run_tests": body.run_tests,
        }),
        output: String::new(),
        error: None,
        progress: 0.0,
        stage: "queued".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        started_at: None,
        finished_at: None,
    };
    state.store.create_job(&job)?;
    crate::job_monitor::write_snapshot(&state);

    let state_bg: Arc<crate::state::AppState> = state.clone();
    let job_id_bg = job_id.clone();
    let task = body.task.clone();
    let agents = requested_agents;
    let workspace = body.workspace.clone();
    let run_tests = body.run_tests;
    let max_steps = body.max_steps.unwrap_or(6);
    let model_for_task = model.clone();
    let session = body.session.clone();
    let principal_name = principal.name.clone();

    tokio::spawn(async move {
        let slots = state_bg.agent_job_slots.clone();
        let _permit = match slots.acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => {
                let _ = state_bg.store.job_finished(
                    &job_id_bg,
                    "failed",
                    "",
                    Some("job queue is closed"),
                );
                crate::job_monitor::write_snapshot(&state_bg);
                return;
            }
        };
        if state_bg.is_cancelled(&job_id_bg) {
            let _ = state_bg.store.job_finished(
                &job_id_bg,
                "cancelled",
                "",
                Some("cancelled before start"),
            );
            crate::job_monitor::write_snapshot(&state_bg);
            return;
        }
        let _ = state_bg.store.job_started(&job_id_bg);
        crate::job_monitor::write_snapshot(&state_bg);
        let _ = state_bg.store.add_job_event(
            &job_id_bg,
            "start",
            &json!({"model": model_for_task, "agents": agents, "task": task}),
        );
        state_bg
            .events
            .publish(komaros_core::events::SystemEvent::AgentStarted {
                agent: "orchestrator".into(),
                job: job_id_bg.clone(),
            });
        let brain = Arc::new(RegistryBrain::new(
            state_bg.registry.clone(),
            job_backend.clone(),
        ));
        let skills =
            komaros_agents::skills::discover(&state_bg.paths.skills_dir).unwrap_or_default();
        let rules =
            komaros_agents::skills::load_rules(&state_bg.paths.home.join("rules"), None, 6000)
                .unwrap_or_default();
        let sink: Arc<dyn ProgressSink> = Arc::new(JobSink {
            state: state_bg.clone(),
            job: job_id_bg.clone(),
        });
        let orchestrator = Orchestrator::new(brain)
            .with_skills(skills)
            .with_rules(rules)
            .with_sink(sink)
            .with_parallelism(state_bg.config_snapshot().agents.max_parallel);
        let mut request = TaskRequest::new(task.clone());
        request.model = model_for_task.clone();
        request.agents = agents;
        request.level = level;
        request.workspace = workspace;
        request.run_tests = run_tests;
        request.max_steps = max_steps;
        request.session = session.unwrap_or_default();
        let started = std::time::Instant::now();
        let result = orchestrator.run(request).await;
        match result {
            Ok(report) => {
                let markdown = report.to_markdown();
                let _ = state_bg.store.add_job_event(
                    &job_id_bg,
                    "report",
                    &serde_json::to_value(&report).unwrap_or_default(),
                );
                let cancelled = state_bg.is_cancelled(&job_id_bg);
                let _ = state_bg.store.job_finished(
                    &job_id_bg,
                    if cancelled { "cancelled" } else { "done" },
                    &markdown,
                    None,
                );
                crate::job_monitor::write_snapshot(&state_bg);
                let _ = state_bg.store.record_usage(
                    &model_for_task,
                    "agents",
                    report.prompt_tokens,
                    report.completion_tokens,
                    started.elapsed().as_millis() as u64,
                    "agent_task",
                );
                state_bg
                    .events
                    .publish(komaros_core::events::SystemEvent::AgentFinished {
                        agent: "orchestrator".into(),
                        job: job_id_bg.clone(),
                        ok: !cancelled,
                        summary: report.synthesis.chars().take(300).collect(),
                    });
                state_bg.audit.record(
                    &komaros_core::audit::AuditRecord::new(
                        principal_name,
                        "agent.run",
                        job_id_bg.clone(),
                        level,
                        true,
                    )
                    .with_detail(format!(
                        "model={model_for_task} steps={}",
                        report.steps.len()
                    )),
                );
            }
            Err(e) => {
                let _ = state_bg
                    .store
                    .job_finished(&job_id_bg, "failed", "", Some(&e.to_string()));
                crate::job_monitor::write_snapshot(&state_bg);
                state_bg
                    .events
                    .publish(komaros_core::events::SystemEvent::AgentFinished {
                        agent: "orchestrator".into(),
                        job: job_id_bg.clone(),
                        ok: false,
                        summary: e.to_string(),
                    });
            }
        }
    });

    Ok(Json(json!({
        "job": job_id,
        "status": "queued",
        "note": "poll GET /v1/jobs/{id}; progress arrives over /ws as job_progress events"
    })))
}

/// GET /v1/jobs
pub async fn jobs(
    State(state): State<SharedState>,
    Query(query): Query<crate::routes::system::LimitQuery>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let jobs = state
        .store
        .list_jobs(query.status.as_deref(), query.limit.clamp(1, 500))?;
    Ok(Json(json!({ "jobs": jobs })))
}

/// GET /v1/jobs/{id}
pub async fn job(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let job = state
        .store
        .get_job(&id)?
        .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
    let events = state.store.list_job_events(&id)?;
    Ok(Json(json!({ "job": job, "events": events })))
}

/// POST /api/jobs/{id}/cancel
pub async fn cancel(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "cancel a job")?;
    let Some(job) = state.store.get_job(&id)? else {
        return Err(ApiError(KomarError::NotFound(id)));
    };
    state.cancel(&id);
    let _ = state.store.job_finished(
        &id,
        "cancelling",
        "",
        Some("cancel requested; the current model call may still finish"),
    );
    state
        .events
        .notice("warning", format!("job {} is being cancelled", job.id));
    Ok(Json(json!({
        "cancel_requested": true,
        "note": "the in-flight model call is stopped at the next step boundary"
    })))
}

/// Helper used by the settings page to expose safe limits.
pub fn agent_limits() -> Value {
    json!({
        "max_parallel_hint": 8,
        "roles": roles::default_agents().len(),
        "levels": ["READ_ONLY", "USER", "ADMIN"],
        "note": "ROOT is never granted to agents through the API"
    })
}

#[allow(dead_code)]
fn _role_helper(level: AccessLevel) -> &'static str {
    level_to_role(level)
}

#[allow(dead_code)]
fn _parse_helper(raw: &str) -> AccessLevel {
    role_to_level(raw)
}
