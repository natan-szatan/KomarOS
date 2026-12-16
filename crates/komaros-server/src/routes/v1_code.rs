//! Sandboxed code execution for Server Edition.
//!
//! Every run happens in a fresh `bubblewrap` namespace with no network, a
//! read-only system, a private `/tmp` and a per-job working directory. The
//! runner refuses to execute on the host if `bwrap` is unavailable.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use axum::extract::{Path as AxumPath, State};
use axum::Json;
use base64::Engine;
use komaros_core::permissions::AccessLevel;
use komaros_core::{ids, KomarError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

const MAX_CODE_BYTES: usize = 256 * 1024;
const MAX_ZIP_BYTES: usize = 20 * 1024 * 1024;
const MAX_ZIP_FILES: usize = 500;
const MAX_OUTPUT_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct TestCase {
    #[serde(default)]
    pub stdin: String,
    #[serde(default)]
    pub expect_contains: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CodeRequest {
    pub language: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub zip_base64: Option<String>,
    #[serde(default)]
    pub stdin: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub memory_mb: Option<u64>,
    #[serde(default)]
    pub tests: Vec<TestCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeJob {
    pub id: String,
    pub language: String,
    pub sandbox: String,
    pub status: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: u128,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub memory_limit_mb: u64,
    pub timeout_secs: u64,
    pub test_report: Value,
    pub error: Option<String>,
}

fn jobs_dir(state: &SharedState) -> PathBuf {
    state.paths.home.join("code-jobs")
}

fn save_job_sync(state: &SharedState, job: &CodeJob) -> Result<(), String> {
    let dir = jobs_dir(state);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{}.json.tmp", job.id));
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(job).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(tmp, dir.join(format!("{}.json", job.id))).map_err(|e| e.to_string())
}

pub async fn load_job(state: &SharedState, id: &str) -> Option<Value> {
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    let path = jobs_dir(state).join(format!("{id}.json"));
    let raw = tokio::fs::read_to_string(path).await.ok()?;
    serde_json::from_str(&raw).ok()
}

fn source_name(language: &str) -> Option<(&'static str, &'static str)> {
    match language.to_ascii_lowercase().as_str() {
        "python" | "py" => Some(("main.py", "python3")),
        "bash" | "sh" | "shell" => Some(("main.sh", "bash")),
        "javascript" | "js" | "node" => Some(("main.js", "node")),
        "c" => Some(("main.c", "gcc")),
        "cpp" | "c++" | "cxx" => Some(("main.cpp", "g++")),
        "rust" | "rs" => Some(("main.rs", "rustc")),
        _ => None,
    }
}

fn language_command(language: &str, args: &[String]) -> Option<String> {
    let quoted_args: Vec<String> = args
        .iter()
        .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
        .collect();
    let extra = if quoted_args.is_empty() {
        String::new()
    } else {
        format!(" {}", quoted_args.join(" "))
    };
    Some(match language.to_ascii_lowercase().as_str() {
        "python" | "py" => format!("python3 main.py{extra}"),
        "bash" | "sh" | "shell" => format!("bash main.sh{extra}"),
        "javascript" | "js" | "node" => format!("node main.js{extra}"),
        "c" => format!("gcc -O2 main.c -o /work/main && /work/main{extra}"),
        "cpp" | "c++" | "cxx" => {
            format!("g++ -O2 main.cpp -o /work/main && /work/main{extra}")
        }
        "rust" | "rs" => format!("rustc -O main.rs -o /work/main && /work/main{extra}"),
        _ => return None,
    })
}

fn bwrap_available() -> bool {
    Path::new("/usr/bin/bwrap").exists() || komaros_sys::util::command_exists("bwrap")
}

fn sandbox_args(workdir: &Path, command: &str, timeout: u64, memory_mb: u64) -> Vec<String> {
    let script = format!(
        "ulimit -v $(({memory_mb} * 1024)) 2>/dev/null || true; \
         ulimit -t {timeout} 2>/dev/null || true; \
         ulimit -u 128 2>/dev/null || true; \
         cd /work; {command}"
    );
    let mut args: Vec<String> = vec![
        "--die-with-parent".into(),
        "--unshare-all".into(),
        "--new-session".into(),
        "--proc".into(),
        "/proc".into(),
        "--dev".into(),
        "/dev".into(),
        "--tmpfs".into(),
        "/tmp".into(),
        "--ro-bind".into(),
        "/usr".into(),
        "/usr".into(),
        "--ro-bind".into(),
        "/bin".into(),
        "/bin".into(),
        "--ro-bind".into(),
        "/lib".into(),
        "/lib".into(),
        "--ro-bind".into(),
        "/lib64".into(),
        "/lib64".into(),
        "--bind".into(),
        workdir.display().to_string(),
        "/work".into(),
        "--chdir".into(),
        "/work".into(),
        "--setenv".into(),
        "HOME".into(),
        "/work".into(),
        "--setenv".into(),
        "PATH".into(),
        "/usr/local/bin:/usr/bin:/bin".into(),
        "--setenv".into(),
        "TMPDIR".into(),
        "/tmp".into(),
        "--uid".into(),
        "65534".into(),
        "--gid".into(),
        "65534".into(),
        "--".into(),
        "/bin/sh".into(),
        "-c".into(),
        script,
    ];
    // Some Debian containers have /lib64 or /lib as symlink to usr; bwrap
    // refuses missing sources only if the path does not exist.
    for p in ["/bin", "/lib", "/lib64"] {
        if !Path::new(p).exists() {
            let idx = args.iter().position(|a| a == p);
            if let Some(i) = idx {
                if i > 0 && args[i - 1] == "--ro-bind" && i + 1 < args.len() {
                    args.drain(i - 1..i + 2);
                }
            }
        }
    }
    args
}

fn truncate_output(bytes: &[u8]) -> String {
    let len = bytes.len().min(MAX_OUTPUT_BYTES);
    let mut s = String::from_utf8_lossy(&bytes[..len]).to_string();
    if bytes.len() > MAX_OUTPUT_BYTES {
        s.push_str("\n[output truncated]");
    }
    s
}

async fn execute_sandbox(
    workdir: &Path,
    language: &str,
    args: &[String],
    stdin: &str,
    timeout: u64,
    memory_mb: u64,
) -> Result<(Option<i32>, String, String, bool, u128, Option<String>), String> {
    let command = language_command(language, args)
        .ok_or_else(|| format!("unsupported language '{language}'"))?;
    let bargs = sandbox_args(workdir, &command, timeout, memory_mb);
    let started = Instant::now();
    let mut child = tokio::process::Command::new("bwrap")
        .args(&bargs)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("bubblewrap failed to start: {e}"))?;
    if !stdin.is_empty() {
        use tokio::io::AsyncWriteExt;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin.as_bytes()).await;
            let _ = pipe.shutdown().await;
        }
    } else {
        drop(child.stdin.take());
    }
    let output =
        match tokio::time::timeout(Duration::from_secs(timeout), child.wait_with_output()).await {
            Ok(Ok(out)) => out,
            Ok(Err(e)) => return Err(format!("sandbox wait failed: {e}")),
            Err(_) => {
                // Dropping the future drops the child; kill_on_drop terminates it.
                return Ok((
                    None,
                    String::new(),
                    "timeout".into(),
                    true,
                    started.elapsed().as_millis(),
                    Some("execution timed out".into()),
                ));
            }
        };
    let elapsed = started.elapsed().as_millis();
    Ok((
        output.status.code(),
        truncate_output(&output.stdout),
        truncate_output(&output.stderr),
        false,
        elapsed,
        None,
    ))
}

fn safe_extract_zip(zip_path: &Path, workdir: &Path) -> Result<Vec<String>, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid zip: {e}"))?;
    if archive.len() > MAX_ZIP_FILES {
        return Err(format!("zip has too many files ({})", archive.len()));
    }
    let mut total = 0usize;
    let mut written = vec![];
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err("zip contains a path traversal entry".into());
        };
        if enclosed.is_absolute() {
            return Err("zip contains an absolute path".into());
        }
        total += entry.size() as usize;
        if total > MAX_ZIP_BYTES {
            return Err("zip exceeds the uncompressed size limit".into());
        }
        let target = workdir.join(&enclosed);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::new();
        entry
            .take((MAX_ZIP_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        if buf.len() > MAX_ZIP_BYTES {
            return Err("zip entry exceeds the size limit".into());
        }
        std::fs::write(&target, buf).map_err(|e| e.to_string())?;
        written.push(enclosed.to_string_lossy().to_string());
    }
    Ok(written)
}

fn detect_project_language(files: &[String]) -> String {
    if files.iter().any(|f| f == "Cargo.toml") {
        "rust".into()
    } else if files.iter().any(|f| f == "package.json") {
        "javascript".into()
    } else if files.iter().any(|f| f.ends_with(".py")) {
        "python".into()
    } else if files.iter().any(|f| f.ends_with(".c")) {
        "c".into()
    } else if files
        .iter()
        .any(|f| f.ends_with(".cpp") || f.ends_with(".cc"))
    {
        "cpp".into()
    } else {
        "bash".into()
    }
}

async fn run_request(
    state: &SharedState,
    principal: &Principal,
    body: CodeRequest,
    test_mode: bool,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "execute code")?;
    if !bwrap_available() {
        return Err(ApiError(KomarError::Unsupported(
            "sandbox unavailable: bubblewrap (bwrap) is not installed; refusing to run code on the host".into(),
        )));
    }
    let timeout = body.timeout_secs.unwrap_or(10).clamp(1, 120);
    let memory_mb = body.memory_mb.unwrap_or(256).clamp(32, 2048);
    let id = ids::new_id("job");
    let dir = jobs_dir(state);
    let workdir = dir.join(format!("work-{id}"));
    std::fs::create_dir_all(&workdir)
        .map_err(|e| ApiError(KomarError::Internal(format!("workdir: {e}"))))?;

    let mut language = body.language.trim().to_ascii_lowercase();
    let mut zip_files = Vec::new();
    if let Some(zip_b64) = body.zip_base64.as_ref() {
        let raw = zip_b64
            .split_once("base64,")
            .map(|(_, b)| b)
            .unwrap_or(zip_b64);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(raw.trim())
            .map_err(|e| ApiError(KomarError::BadRequest(format!("invalid zip base64: {e}"))))?;
        if bytes.len() > MAX_ZIP_BYTES {
            return Err(ApiError(KomarError::BadRequest(
                "zip exceeds 20 MB limit".into(),
            )));
        }
        let zip_path = workdir.join(".upload.zip");
        std::fs::write(&zip_path, &bytes)?;
        zip_files = safe_extract_zip(&zip_path, &workdir)
            .map_err(|e| ApiError(KomarError::BadRequest(format!("zip rejected: {e}"))))?;
        let _ = std::fs::remove_file(&zip_path);
        if language.is_empty() || language == "auto" {
            language = detect_project_language(&zip_files);
        }
        if language.is_empty() {
            language = detect_project_language(&zip_files);
        }
    } else {
        if body.code.len() > MAX_CODE_BYTES {
            return Err(ApiError(KomarError::BadRequest(format!(
                "code exceeds {} KB limit",
                MAX_CODE_BYTES / 1024
            ))));
        }
        let (file, _compiler) = source_name(&language).ok_or_else(|| {
            ApiError(KomarError::BadRequest(format!(
                "unsupported language '{language}'; use python, bash, javascript, c, cpp or rust"
            )))
        })?;
        if language.is_empty() || body.code.is_empty() {
            return Err(ApiError(KomarError::BadRequest(
                "code must not be empty".into(),
            )));
        }
        std::fs::write(workdir.join(file), &body.code)?;
    }

    // For a zip project, choose a command based on the detected project.
    let (exit_code, stdout, stderr, timed_out, duration_ms, error) = if !zip_files.is_empty()
        && test_mode
    {
        let command = match language.as_str() {
            "rust" => "cargo test --offline".to_string(),
            "javascript" => "node --test".to_string(),
            "python" => "python3 -m pytest -q".to_string(),
            _ => language_command(&language, &[]).unwrap_or_else(|| "bash main.sh".into()),
        };
        let bargs = sandbox_args(&workdir, &command, timeout, memory_mb);
        let started = Instant::now();
        let child = tokio::process::Command::new("bwrap")
            .args(&bargs)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| ApiError(KomarError::Backend(format!("bwrap: {e}"))))?;
        match tokio::time::timeout(Duration::from_secs(timeout), child.wait_with_output()).await {
            Ok(Ok(out)) => (
                out.status.code(),
                truncate_output(&out.stdout),
                truncate_output(&out.stderr),
                false,
                started.elapsed().as_millis(),
                None,
            ),
            Ok(Err(e)) => return Err(ApiError(KomarError::Backend(format!("wait: {e}")))),
            Err(_) => (
                None,
                String::new(),
                "timeout".into(),
                true,
                started.elapsed().as_millis(),
                Some("execution timed out".into()),
            ),
        }
    } else if !test_mode || body.tests.is_empty() {
        let (c, o, e, t, d, err) = execute_sandbox(
            &workdir,
            &language,
            &body.args,
            &body.stdin,
            timeout,
            memory_mb,
        )
        .await
        .map_err(|e| ApiError(KomarError::Backend(e)))?;
        (c, o, e, t, d, err)
    } else {
        // Code tests: run each case and report pass/fail without hiding output.
        let mut passed = 0usize;
        let mut failures = Vec::new();
        let mut out_all = String::new();
        let mut err_all = String::new();
        let mut total_ms = 0u128;
        let mut last_code = Some(0);
        for (idx, case) in body.tests.iter().enumerate() {
            let (c, o, e, t, d, err) = execute_sandbox(
                &workdir,
                &language,
                &body.args,
                &case.stdin,
                timeout,
                memory_mb,
            )
            .await
            .map_err(|e| ApiError(KomarError::Backend(e)))?;
            total_ms += d;
            last_code = c;
            out_all.push_str(&format!("--- test {idx} stdout ---\n{o}"));
            err_all.push_str(&e);
            let ok = !t
                && c == Some(0)
                && (case.expect_contains.is_empty() || o.contains(&case.expect_contains));
            if ok {
                passed += 1;
            } else {
                failures.push(json!({"test": idx, "expected_contains": case.expect_contains, "exit_code": c, "timed_out": t, "stdout": o, "stderr": e, "error": err}));
            }
        }
        let report = json!({"total": body.tests.len(), "passed": passed, "failed": body.tests.len() - passed, "failures": failures});
        let job = CodeJob {
            id: id.clone(),
            language: language.clone(),
            sandbox: "bubblewrap".into(),
            status: if passed == body.tests.len() {
                "completed".into()
            } else {
                "failed".into()
            },
            started_at: chrono::Utc::now().to_rfc3339(),
            finished_at: Some(chrono::Utc::now().to_rfc3339()),
            duration_ms: total_ms,
            exit_code: last_code,
            stdout: truncate_output(out_all.as_bytes()),
            stderr: truncate_output(err_all.as_bytes()),
            timed_out: false,
            memory_limit_mb: memory_mb,
            timeout_secs: timeout,
            test_report: report.clone(),
            error: None,
        };
        let _ = save_job_sync(state, &job);
        let _ = std::fs::remove_dir_all(&workdir);
        return Ok(Json(json!({"job": job, "report": report})));
    };

    let status = if timed_out {
        "timeout"
    } else if exit_code == Some(0) {
        "completed"
    } else {
        "failed"
    };
    let job = CodeJob {
        id: id.clone(),
        language: language.clone(),
        sandbox: "bubblewrap".into(),
        status: status.into(),
        started_at: chrono::Utc::now().to_rfc3339(),
        finished_at: Some(chrono::Utc::now().to_rfc3339()),
        duration_ms,
        exit_code,
        stdout: stdout.clone(),
        stderr: stderr.clone(),
        timed_out,
        memory_limit_mb: memory_mb,
        timeout_secs: timeout,
        test_report: json!({}),
        error: error.clone(),
    };
    save_job_sync(state, &job).map_err(|e| ApiError(KomarError::Internal(e)))?;
    let _ = std::fs::remove_dir_all(&workdir);
    Ok(Json(json!({
        "job": job,
        "output": {"stdout": stdout, "stderr": stderr, "exit_code": exit_code},
    })))
}

/// POST /api/v1/code/run
pub async fn run_code(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<CodeRequest>,
) -> ApiResult<Json<Value>> {
    run_request(&state, &principal, body, false).await
}

/// POST /api/v1/code/test
pub async fn test_code(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<CodeRequest>,
) -> ApiResult<Json<Value>> {
    run_request(&state, &principal, body, true).await
}

/// GET /api/v1/code/jobs/{id}
pub async fn job_get(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let job = load_job(&state, &id)
        .await
        .ok_or_else(|| ApiError(KomarError::NotFound(format!("code job {id}"))))?;
    Ok(Json(json!({ "job": job })))
}
