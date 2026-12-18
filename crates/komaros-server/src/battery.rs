//! Server Edition background roles run by the same binary with `--role`.
//!
//! * `battery-manager` owns the battery policy, service control and shutdown;
//! * `hardware-monitor` writes the 1-second status snapshot used by the TUI;
//! * `agent` maintains a heartbeat for the two separate agent services.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use komaros_core::error::KomarError;
use komaros_sys::server_power::{
    load_policy, read_battery_full, save_policy, BatteryController, BatteryEvent, BatteryLevel,
    BatteryPolicy, BatteryReading,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Mutex;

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

fn dry_run() -> bool {
    std::env::var("KOMAROS_BATTERY_DRY_RUN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn poll_secs() -> u64 {
    std::env::var("KOMAROS_BATTERY_POLL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2)
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

pub fn policy_file(run: &Path) -> PathBuf {
    let override_path = run.join("battery-policy.toml");
    if override_path.exists() {
        return override_path;
    }
    std::env::var_os("KOMAROS_BATTERY_POLICY")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/komaros/battery.toml"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryServiceStatus {
    pub name: String,
    pub active: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryState {
    pub timestamp: String,
    pub manager_running: bool,
    pub battery: BatteryReading,
    pub level: BatteryLevel,
    pub level_label: String,
    pub previous_level: BatteryLevel,
    pub next_threshold: u8,
    pub policy: BatteryPolicy,
    pub shutdown_scheduled: bool,
    pub shutdown_deadline: Option<String>,
    pub services: Vec<BatteryServiceStatus>,
    pub events_total: u64,
}

fn systemctl(command: &str, unit: &str) -> BatteryServiceStatus {
    if dry_run() {
        return BatteryServiceStatus {
            name: unit.to_string(),
            active: command == "start" || command == "restart",
            detail: format!("dry-run: systemctl {command} {unit}"),
        };
    }
    let out = komaros_sys::util::run_command(
        "systemctl",
        &[command, unit, "--no-block"],
        Duration::from_secs(8),
    );
    let active = out.success && if command == "stop" { true } else { true };
    BatteryServiceStatus {
        name: unit.to_string(),
        active,
        detail: if out.success {
            format!("systemctl {command} ok")
        } else {
            format!(
                "systemctl {command} failed: {}",
                out.stderr.trim().chars().take(200).collect::<String>()
            )
        },
    }
}

fn service_active(unit: &str) -> BatteryServiceStatus {
    if dry_run() {
        return BatteryServiceStatus {
            name: unit.to_string(),
            active: true,
            detail: "dry-run".into(),
        };
    }
    let out =
        komaros_sys::util::run_command("systemctl", &["is-active", unit], Duration::from_secs(4));
    BatteryServiceStatus {
        name: unit.to_string(),
        active: out.success && out.stdout.trim() == "active",
        detail: out.stdout.trim().to_string(),
    }
}

async fn schedule_poweroff(handle: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>, seconds: u64) {
    let mut slot = handle.lock().await;
    if let Some(old) = slot.take() {
        old.abort();
    }
    let dry = dry_run();
    let task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        if dry {
            tracing::warn!("battery dry-run: would power off now");
            return;
        }
        let out = komaros_sys::util::run_command(
            "systemctl",
            &["poweroff", "--no-block"],
            Duration::from_secs(10),
        );
        if !out.success {
            tracing::error!(stderr = %out.stderr, "battery poweroff failed");
        }
    });
    *slot = Some(task);
}

async fn cancel_poweroff(handle: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>) {
    let mut slot = handle.lock().await;
    if let Some(old) = slot.take() {
        old.abort();
    }
    if !dry_run() {
        let _ = tokio::task::spawn_blocking(|| {
            komaros_sys::util::run_command("shutdown", &["-c"], Duration::from_secs(5));
        })
        .await;
    }
}

#[derive(Debug, Deserialize)]
struct ActionRequest {
    #[serde(default)]
    action: String,
}

fn handle_action(
    action: &str,
    controller: &mut BatteryController,
    service_log: &mut Vec<BatteryServiceStatus>,
) {
    let dry = dry_run();
    match action {
        "apply_policy" => {
            tracing::info!("battery action: policy reload requested");
        }
        "shutdown_now" => {
            tracing::warn!("battery action: scheduled immediate shutdown");
            if !dry {
                let _ = komaros_sys::util::run_command(
                    "systemctl",
                    &["poweroff", "--no-block"],
                    Duration::from_secs(10),
                );
            }
        }
        "stop_gpu" => {
            let unit = controller.policy().gpu_service.clone();
            service_log.push(systemctl("stop", &unit));
        }
        "start_gpu" => {
            let unit = controller.policy().gpu_service.clone();
            service_log.push(systemctl("start", &unit));
        }
        "restart_services" => {
            let policy = controller.policy().clone();
            service_log.push(systemctl("start", &policy.cpu_service));
            if controller.level().allowed_gpu() {
                service_log.push(systemctl("start", &policy.gpu_service));
            }
            if controller.level() == BatteryLevel::Normal {
                for unit in &policy.background_services {
                    service_log.push(systemctl("start", unit));
                }
            }
        }
        other => tracing::warn!(action = other, "unknown battery action"),
    }
}

/// Run the standalone battery manager loop. Writes state and events into the
/// runtime directory; the main API reads them and proxies requests.
pub async fn run_battery_manager() -> Result<(), KomarError> {
    let run = run_dir();
    std::fs::create_dir_all(&run)?;
    let state_path = run.join("battery-state.json");
    let events_path = run.join("battery-events.jsonl");
    let action_path = run.join("battery-action.json");
    let mut policy = load_policy(&policy_file(&run));
    let mut controller = BatteryController::new(policy.clone());
    let shutdown_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let mut services: Vec<BatteryServiceStatus> = Vec::new();
    let mut events_total: u64 = 0;
    let mut last_action_id = String::new();

    tracing::info!(dir = %run.display(), "battery manager starting");
    loop {
        // Reload policy when the file changes; the API writes an override in
        // the runtime directory.
        let reloaded = load_policy(&policy_file(&run));
        if reloaded != policy {
            policy = reloaded;
            controller.set_policy(policy.clone());
            tracing::info!("battery policy reloaded");
        }

        let mut reading = read_battery_full();
        let decision = controller.update(&reading);
        let mut actions = decision.actions.clone();
        for event in &decision.events {
            append_event(&events_path, event);
            events_total += 1;
        }

        if decision.changed || !decision.events.is_empty() || services.is_empty() {
            let p = controller.policy().clone();
            // Keep the actual service state visible even when no action ran.
            let gpu = service_active(&p.gpu_service);
            let cpu = service_active(&p.cpu_service);
            let mut refreshed = vec![gpu, cpu];
            for action in actions.clone() {
                match action.as_str() {
                    "stop_gpu" => {
                        refreshed.push(systemctl("stop", &p.gpu_service));
                        for unit in &p.background_services {
                            refreshed.push(systemctl("stop", unit));
                        }
                    }
                    "start_gpu" => {
                        refreshed.push(systemctl("start", &p.gpu_service));
                    }
                    "start_cpu" => {
                        refreshed.push(systemctl("start", &p.cpu_service));
                    }
                    "start_background" => {
                        for unit in &p.background_services {
                            refreshed.push(systemctl("start", unit));
                        }
                    }
                    "schedule_shutdown" => {
                        let secs = controller
                            .shutdown_deadline()
                            .map(|d| (d - chrono::Utc::now()).num_seconds().max(0) as u64)
                            .unwrap_or(controller.policy().emergency_shutdown_secs);
                        schedule_poweroff(&shutdown_task, secs).await;
                    }
                    "cancel_shutdown" => {
                        cancel_poweroff(&shutdown_task).await;
                    }
                    "prepare_shutdown" => {
                        if !dry_run() {
                            let _ =
                                komaros_sys::util::run_command("sync", &[], Duration::from_secs(5));
                        }
                    }
                    _ => {}
                }
            }
            if decision.changed && decision.level > BatteryLevel::Critical {
                refreshed.push(BatteryServiceStatus {
                    name: "policy".into(),
                    active: false,
                    detail: format!("CPU restricted: {}", decision.level.as_str()),
                });
            }
            services = refreshed;
            actions.clear();
        }

        // External action requests from the API.
        if let Ok(raw) = std::fs::read_to_string(&action_path) {
            if let Ok(request) = serde_json::from_str::<ActionRequest>(&raw) {
                let stamp = format!(
                    "{:?}",
                    std::fs::metadata(&action_path)
                        .and_then(|m| m.modified())
                        .ok()
                );
                if stamp != last_action_id && !request.action.is_empty() {
                    last_action_id = stamp;
                    let mut ctl = controller.clone_for_action();
                    handle_action(&request.action, &mut ctl, &mut services);
                    match request.action.as_str() {
                        "cancel_shutdown" => {
                            controller.mark_shutdown(None);
                            cancel_poweroff(&shutdown_task).await;
                        }
                        "shutdown_now" => {
                            controller.mark_shutdown(Some(chrono::Utc::now()));
                        }
                        _ => {}
                    }
                    let _ = std::fs::remove_file(&action_path);
                }
            }
        }

        let now = chrono::Utc::now();
        if controller.shutdown_scheduled() {
            if let Some(deadline) = controller.shutdown_deadline() {
                if deadline <= now {
                    schedule_poweroff(&shutdown_task, 0).await;
                }
            }
        }

        // Keep the current level label and readings in the state file.
        reading.unavailable_fields();
        let p = controller.policy().clone();
        let state = BatteryState {
            timestamp: now.to_rfc3339(),
            manager_running: true,
            battery: reading.clone(),
            level: controller.level(),
            level_label: controller.level().profile_label().to_string(),
            previous_level: decision.previous,
            next_threshold: p.next_threshold(controller.level()),
            policy: p.clone(),
            shutdown_scheduled: controller.shutdown_scheduled(),
            shutdown_deadline: controller.shutdown_deadline().map(|d| d.to_rfc3339()),
            services: services.clone(),
            events_total,
        };
        if let Ok(bytes) = serde_json::to_vec_pretty(&state) {
            let _ = write_atomic(&state_path, &bytes);
        }
        if let Ok(mut status) = serde_json::to_value(&decision.events) {
            if let Some(arr) = status.as_array_mut() {
                for e in arr {
                    if let Some(obj) = e.as_object_mut() {
                        obj.insert("status".into(), json!("executed"));
                    }
                }
            }
        }

        // Lightweight system report for the display service.
        tokio::time::sleep(Duration::from_secs(poll_secs())).await;
    }
}

trait ControllerActionClone {
    fn clone_for_action(&self) -> BatteryController;
}

impl ControllerActionClone for BatteryController {
    fn clone_for_action(&self) -> BatteryController {
        let mut c = BatteryController::new(self.policy().clone());
        c.mark_shutdown(None);
        c
    }
}

fn append_event(path: &Path, event: &BatteryEvent) {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = std::fs::rename(path, path.with_extension("jsonl.1"));
        }
    }
    if let Ok(line) = serde_json::to_string(event) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareState {
    pub timestamp: String,
    pub snapshot: komaros_core::resources::ResourceSnapshot,
    pub gpu_detection: serde_json::Value,
}

/// Write a lightweight status snapshot for the framebuffer/TTY panel.
pub async fn run_hardware_monitor() -> Result<(), KomarError> {
    let run = run_dir();
    std::fs::create_dir_all(&run)?;
    let path = run.join("hardware-state.json");
    let interval = std::env::var("KOMAROS_MONITOR_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(2);
    tracing::info!(path = %path.display(), "hardware monitor starting");
    loop {
        let snap = tokio::task::spawn_blocking(komaros_sys::snapshot)
            .await
            .map_err(|e| KomarError::Internal(format!("hardware monitor task: {e}")))?;
        let state = json!({
            "timestamp": chrono::Utc::now().to_rfc3339(),
            "snapshot": snap,
        });
        if let Ok(bytes) = serde_json::to_vec(&state) {
            let _ = write_atomic(&path, &bytes);
        }
        tokio::time::sleep(Duration::from_secs(interval.max(1))).await;
    }
}

/// Heartbeat for one of the two independent agent services.
pub async fn run_agent_worker(backend: &str) -> Result<(), KomarError> {
    let run = run_dir();
    let dir = run.join("agents");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{backend}.json"));
    tracing::info!(backend, "agent worker starting");
    let mut started = std::time::Instant::now();
    loop {
        let engine_state =
            crate::job_monitor::read_json_file(&run.join(format!("ai-{backend}-state.json")));
        let model = engine_state
            .as_ref()
            .and_then(|s| s.get("model"))
            .and_then(Value::as_str)
            .filter(|m| !m.trim().is_empty())
            .unwrap_or("qwen3-1.7b-instruct");
        let snapshot = crate::job_monitor::read_snapshot_fresh(Duration::from_secs(15));
        let per_backend = snapshot
            .as_ref()
            .and_then(|s| s.get("by_backend"))
            .and_then(|b| b.get(backend));
        let queue = per_backend
            .and_then(|b| b.get("queue"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let running_jobs = per_backend
            .and_then(|b| b.get("running"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let current_task = per_backend
            .and_then(|b| b.get("current_task"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let current_job = per_backend
            .and_then(|b| b.get("current_job"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let current_stage = per_backend
            .and_then(|b| b.get("current_stage"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let current_progress = per_backend
            .and_then(|b| b.get("current_progress"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let global_queue = snapshot
            .as_ref()
            .and_then(|s| s.get("queue"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let state = json!({
            "backend": backend,
            "status": "running",
            "model": model,
            "pid": std::process::id(),
            "uptime_secs": started.elapsed().as_secs(),
            "updated_at": chrono::Utc::now().to_rfc3339(),
            "queue": queue,
            "running": running_jobs,
            "current_task": current_task,
            "current_job": current_job,
            "current_stage": current_stage,
            "current_progress": current_progress,
            "global_queue": global_queue,
        });
        if let Ok(bytes) = serde_json::to_vec_pretty(&state) {
            let _ = write_atomic(&path, &bytes);
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        if started.elapsed().as_secs() > 600 {
            started = std::time::Instant::now();
        }
    }
}

/// Expose the policy save path helper for the API.
pub fn write_policy_override(run: &Path, policy: &BatteryPolicy) -> Result<(), String> {
    save_policy(&run.join("battery-policy.toml"), policy)
}
