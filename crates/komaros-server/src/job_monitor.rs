//! Live job queue snapshot shared by the TTY monitor, agent workers and API.
//!
//! The API is the only process that mutates the `jobs` table. A background
//! writer publishes a fresh `/run/komaros/jobs-state.json` every second; the
//! per-engine agent workers merge the backend-specific queue and current task
//! into their heartbeats so the physical monitor can show real progress.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use komaros_store::JobRecord;
use serde_json::{json, Map, Value};

use crate::state::AppState;

pub fn run_dir() -> PathBuf {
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

pub fn snapshot_path() -> PathBuf {
    run_dir().join("jobs-state.json")
}

/// Map a model reference / explicit backend to the CPU or GPU engine.
pub fn backend_for_model(model: &str, default_backend: &str) -> String {
    let m = model.trim().to_ascii_lowercase();
    if m.starts_with("gpu/") || m.starts_with("gpu:") {
        return "gpu".into();
    }
    if m.starts_with("cpu/") || m.starts_with("cpu:") {
        return "cpu".into();
    }
    match default_backend.trim().to_ascii_lowercase().as_str() {
        "gpu" => "gpu".into(),
        "cpu" | "" => "cpu".into(),
        other => other.to_string(),
    }
}

pub fn job_backend(job: &JobRecord, default_backend: &str) -> String {
    if let Some(backend) = job.input.get("backend").and_then(Value::as_str) {
        let b = backend.trim().to_ascii_lowercase();
        if b == "gpu" || b == "cpu" {
            return b;
        }
    }
    let model = job
        .input
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default();
    backend_for_model(model, default_backend)
}

pub fn truncate_chars(text: &str, max: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max {
        return clean;
    }
    let mut out: String = clean.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Short human-readable description of what a job is doing.
pub fn job_task(job: &JobRecord) -> String {
    let raw = if let Some(task) = job
        .input
        .get("task")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        task.to_string()
    } else if let Some(model) = job.input.get("model").and_then(Value::as_str) {
        format!("{}: {}", job.kind, model)
    } else {
        format!("{} {}", job.kind, job.id)
    };
    truncate_chars(&raw, 220)
}

fn job_entry(job: &JobRecord, default_backend: &str) -> Value {
    json!({
        "id": job.id,
        "kind": job.kind,
        "status": job.status,
        "agent": job.agent,
        "backend": job_backend(job, default_backend),
        "model": job.input.get("model").and_then(Value::as_str).unwrap_or(""),
        "task": job_task(job),
        "stage": job.stage,
        "progress": job.progress.clamp(0.0, 1.0),
        "created_at": job.created_at,
        "started_at": job.started_at,
    })
}

fn backend_bucket(running: &[Value], queued: &[Value], backend: &str) -> Value {
    let running_jobs: Vec<Value> = running
        .iter()
        .filter(|entry| entry.get("backend").and_then(Value::as_str) == Some(backend))
        .cloned()
        .collect();
    let queued_jobs: Vec<Value> = queued
        .iter()
        .filter(|entry| entry.get("backend").and_then(Value::as_str) == Some(backend))
        .cloned()
        .collect();
    let current = running_jobs.first().cloned();
    json!({
        "queue": queued_jobs.len(),
        "running": running_jobs.len(),
        "current_task": current
            .as_ref()
            .and_then(|c| c.get("task"))
            .cloned()
            .unwrap_or_else(|| json!("")),
        "current_job": current
            .as_ref()
            .and_then(|c| c.get("id"))
            .cloned()
            .unwrap_or_else(|| json!("")),
        "current_stage": current
            .as_ref()
            .and_then(|c| c.get("stage"))
            .cloned()
            .unwrap_or_else(|| json!("")),
        "current_progress": current
            .as_ref()
            .and_then(|c| c.get("progress"))
            .cloned()
            .unwrap_or_else(|| json!(0.0)),
        "current": current,
        "running_jobs": running_jobs,
        "queued_jobs": queued_jobs,
    })
}

/// Build the current queue snapshot directly from the jobs table.
pub fn build_snapshot(state: &AppState) -> Value {
    let config = state.config_snapshot();
    let default_backend = config.ai.default_backend.clone();
    let jobs = state.store.list_jobs(None, 200).unwrap_or_default();
    let mut running = Vec::new();
    let mut queued = Vec::new();
    for job in &jobs {
        match job.status.as_str() {
            "running" => running.push(job_entry(job, &default_backend)),
            "cancelling" if job.started_at.is_some() => {
                running.push(job_entry(job, &default_backend))
            }
            "queued" => queued.push(job_entry(job, &default_backend)),
            _ => {}
        }
    }
    running.sort_by(|a, b| {
        a.get("started_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(b.get("started_at").and_then(Value::as_str).unwrap_or(""))
    });
    queued.sort_by(|a, b| {
        a.get("created_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(b.get("created_at").and_then(Value::as_str).unwrap_or(""))
    });
    let current = running.first().cloned();
    let current_task = current
        .as_ref()
        .and_then(|c| c.get("task"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut by_backend = Map::new();
    let mut backends = vec!["cpu".to_string(), "gpu".to_string()];
    let default_lc = default_backend.to_ascii_lowercase();
    if !backends.contains(&default_lc) {
        backends.push(default_lc);
    }
    for backend in backends {
        by_backend.insert(backend.clone(), backend_bucket(&running, &queued, &backend));
    }
    json!({
        "updated_at": chrono::Utc::now().to_rfc3339(),
        "queue": queued.len(),
        "running": running.len(),
        "current": current,
        "current_task": current_task,
        "running_jobs": running,
        "queued_jobs": queued,
        "by_backend": Value::Object(by_backend),
    })
}

pub fn backend_snapshot(state: &AppState, backend: &str) -> Value {
    build_snapshot(state)
        .get("by_backend")
        .and_then(|by| by.get(backend))
        .cloned()
        .unwrap_or_else(|| {
            json!({
                "queue": 0,
                "running": 0,
                "current_task": "",
                "current_job": "",
                "current_stage": "",
                "current_progress": 0.0,
                "current": null,
                "running_jobs": [],
                "queued_jobs": [],
            })
        })
}

/// Publish the snapshot atomically so readers never see a partial file.
pub fn write_snapshot(state: &AppState) {
    let dir = run_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&build_snapshot(state)) else {
        return;
    };
    let path = dir.join("jobs-state.json");
    let tmp = dir.join(format!("jobs-state.json.tmp.{}", std::process::id()));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Background publisher for the live API process.
pub async fn writer_loop(state: Arc<AppState>) {
    loop {
        write_snapshot(&state);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Read the snapshot only when it is recent (prevents stale tasks after an API
/// crash or restart from being displayed indefinitely).
pub fn read_snapshot_fresh(max_age: Duration) -> Option<Value> {
    let path = snapshot_path();
    let meta = std::fs::metadata(&path).ok()?;
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age > max_age {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn read_json_file(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use komaros_core::config::Config;
    use komaros_core::paths::AppPaths;
    use tempfile::tempdir;

    fn job(id: &str, status: &str, task: &str, model: &str) -> JobRecord {
        JobRecord {
            id: id.into(),
            kind: "agent_task".into(),
            status: status.into(),
            priority: 5,
            agent: "main".into(),
            session: String::new(),
            parent: None,
            input: json!({"task": task, "model": model}),
            output: String::new(),
            error: None,
            progress: 0.0,
            stage: status.into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            started_at: if status == "running" {
                Some("2026-12-18T00:00:01Z".into())
            } else {
                None
            },
            finished_at: None,
        }
    }

    #[test]
    fn backend_mapping_uses_prefix_and_default() {
        assert_eq!(backend_for_model("gpu/qwen3-1.7b-instruct", "cpu"), "gpu");
        assert_eq!(backend_for_model("cpu:qwen3-1.7b-instruct", "gpu"), "cpu");
        assert_eq!(backend_for_model("qwen3-1.7b-instruct", "gpu"), "gpu");
        assert_eq!(backend_for_model("qwen3-1.7b-instruct", "cpu"), "cpu");
        assert_eq!(backend_for_model("qwen3-1.7b-instruct", ""), "cpu");
    }

    #[test]
    fn snapshot_reports_queue_and_current_task_per_backend() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::new(dir.path().join("home"));
        paths.ensure().unwrap();
        let mut config = Config::default();
        config.ai.default_backend = "cpu".into();
        let state = AppState::load(paths, config).unwrap();
        state
            .store
            .create_job(&job(
                "job_run",
                "running",
                "Analizuj projekt",
                "cpu/qwen3-1.7b-instruct",
            ))
            .unwrap();
        state
            .store
            .create_job(&job(
                "job_q",
                "queued",
                "Przygotuj raport",
                "cpu/qwen3-1.7b-instruct",
            ))
            .unwrap();
        state
            .store
            .create_job(&job(
                "job_gpu",
                "queued",
                "Opisz obraz",
                "gpu/qwen3-1.7b-instruct",
            ))
            .unwrap();
        let snap = build_snapshot(&state);
        assert_eq!(snap["running"], 1);
        assert_eq!(snap["queue"], 2);
        assert_eq!(snap["current_task"], "Analizuj projekt");
        assert_eq!(
            snap["by_backend"]["cpu"]["current_task"],
            "Analizuj projekt"
        );
        assert_eq!(snap["by_backend"]["cpu"]["queue"], 1);
        assert_eq!(snap["by_backend"]["gpu"]["current_task"], "");
        assert_eq!(snap["by_backend"]["gpu"]["queue"], 1);
    }

    #[test]
    fn task_label_is_single_line_and_bounded() {
        let text = format!("linia1\nlinia2\t{}", "x".repeat(500));
        let label = truncate_chars(&text, 40);
        assert!(label.chars().count() <= 40);
        assert!(!label.contains('\n'));
    }
}
