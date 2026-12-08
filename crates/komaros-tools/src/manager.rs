use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komaros_core::audit::{AuditRecord, AuditSink};
use komaros_core::error::{KomarError, Result};
use komaros_core::permissions::{check, AccessLevel};
use serde::{Deserialize, Serialize};

use crate::catalog::{self, Category, ToolSpec};
use crate::util;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolStatus {
    pub id: String,
    pub name: String,
    pub category: String,
    pub category_label: String,
    pub description: String,
    pub binary: String,
    pub level: String,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub examples: Vec<String>,
    pub args: Vec<serde_json::Value>,
    pub output: String,
    pub metapackage: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionRequest {
    /// Catalog tool to run. Exactly one of `tool` or `command` is required.
    pub tool: Option<String>,
    pub command: Option<Vec<String>>,
    pub args: Vec<String>,
    pub level: AccessLevel,
    pub confirmation: Option<String>,
    pub timeout_secs: Option<u64>,
    pub sandbox: Option<String>,
    /// Docker image when `sandbox = "docker"`.
    pub image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub id: String,
    pub tool: String,
    pub argv: Vec<String>,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
    pub truncated: bool,
    pub level: String,
    pub sandbox: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallStep {
    pub package: String,
    pub manager: String,
    pub command: String,
    pub already_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPlan {
    pub profile: String,
    pub manager: Option<String>,
    pub steps: Vec<InstallStep>,
    pub metapackages: Vec<String>,
    pub requires_root: bool,
    pub automated: bool,
    pub notes: Vec<String>,
    pub confirmation_token: String,
}

pub struct ToolManager {
    audit: Arc<dyn AuditSink>,
    max_output_bytes: usize,
    default_timeout_secs: u64,
    history: Mutex<VecDeque<ExecutionResult>>,
    workspace: PathBuf,
}

impl ToolManager {
    pub fn new(
        audit: Arc<dyn AuditSink>,
        workspace: PathBuf,
        max_output_bytes: usize,
        default_timeout_secs: u64,
    ) -> Self {
        Self {
            audit,
            max_output_bytes,
            default_timeout_secs,
            history: Mutex::new(VecDeque::new()),
            workspace,
        }
    }

    pub fn statuses(&self, include_versions: bool) -> Vec<ToolStatus> {
        catalog::CATALOG
            .iter()
            .map(|t| {
                let path = util::which(t.binary);
                let version = if include_versions {
                    path.as_ref().and_then(|_| probe_version(t.binary))
                } else {
                    None
                };
                ToolStatus {
                    id: t.id.into(),
                    name: t.name.into(),
                    category: t.category.id().into(),
                    category_label: t.category.label().into(),
                    description: t.description.into(),
                    binary: t.binary.into(),
                    level: t.level.as_str().into(),
                    installed: path.is_some(),
                    path: path.map(|p| p.display().to_string()),
                    version,
                    examples: t.examples.iter().map(|s| s.to_string()).collect(),
                    args: t
                        .args
                        .iter()
                        .map(|a| {
                            serde_json::json!({
                                "name": a.name,
                                "description": a.description,
                                "required": a.required,
                                "example": a.example
                            })
                        })
                        .collect(),
                    output: t.output.into(),
                    metapackage: t.category.kali_metapackage().map(str::to_string),
                }
            })
            .collect()
    }

    pub fn by_category(&self, category: Category) -> Vec<ToolStatus> {
        self.statuses(false)
            .into_iter()
            .filter(|t| t.category == category.id())
            .collect()
    }

    /// The confirmation string a caller must send for this tool.
    pub fn confirmation_for(tool: &str) -> String {
        format!("RUN-{}", tool.to_ascii_uppercase().replace([' ', '/'], "-"))
    }

    /// Validate, authorise, execute and audit one tool call. This is the only
    /// path through which a tool process is started.
    pub fn execute(&self, actor: &str, request: ExecutionRequest) -> Result<ExecutionResult> {
        let (program, argv, spec, required) = self.resolve(&request)?;
        let decision = check(request.level, required);
        if !decision.allowed {
            self.audit.record(
                &AuditRecord::new(actor, "tool.execute", program.clone(), required, false)
                    .with_detail(format!("denied: {decision:?}")),
            );
            return Err(KomarError::PermissionDenied(format!(
                "{required} required to run {program}"
            )));
        }
        if decision.requires_confirmation {
            let expected = match &spec {
                Some(s) => Self::confirmation_for(s.id),
                None => "RUN-RAW-COMMAND".to_string(),
            };
            if request.confirmation.as_deref() != Some(expected.as_str()) {
                self.audit.record(
                    &AuditRecord::new(actor, "tool.execute", program.clone(), required, false)
                        .with_detail("missing confirmation"),
                );
                return Err(KomarError::PermissionDenied(format!(
                    "this operation requires confirmation: {expected:?}"
                )));
            }
        }

        let (program, argv) = self.apply_sandbox(&request, program, argv)?;
        let timeout = Duration::from_secs(
            request
                .timeout_secs
                .unwrap_or(self.default_timeout_secs)
                .clamp(1, 3600),
        );
        let started_at = chrono::Utc::now().to_rfc3339();
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        let out = util::run_command(&program, &args, timeout);

        let mut stdout = out.stdout;
        let mut stderr = out.stderr;
        let mut truncated = false;
        if stdout.len() > self.max_output_bytes {
            stdout.truncate(self.max_output_bytes);
            truncated = true;
        }
        if stderr.len() > self.max_output_bytes {
            stderr.truncate(self.max_output_bytes);
            truncated = true;
        }

        let result = ExecutionResult {
            id: komaros_core::ids::new_id("run"),
            tool: spec
                .as_ref()
                .map(|s| s.id.to_string())
                .unwrap_or_else(|| program.clone()),
            argv: {
                let mut v = vec![program.clone()];
                v.extend(argv.clone());
                v
            },
            success: out.success,
            exit_code: out.exit_code,
            stdout,
            stderr,
            duration_ms: out.duration_ms,
            timed_out: out.timed_out,
            truncated,
            level: required.as_str().into(),
            sandbox: request.sandbox.clone().unwrap_or_else(|| "none".into()),
            started_at,
        };

        self.audit.record(
            &AuditRecord::new(actor, "tool.execute", result.tool.clone(), required, true)
                .with_detail(format!(
                    "argv={:?} exit={:?} duration_ms={}",
                    result.argv, result.exit_code, result.duration_ms
                ))
                .with_outcome(if result.success { "ok" } else { "failed" }),
        );

        let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        history.push_front(result.clone());
        history.truncate(200);
        Ok(result)
    }

    fn resolve(
        &self,
        request: &ExecutionRequest,
    ) -> Result<(String, Vec<String>, Option<&'static ToolSpec>, AccessLevel)> {
        if let Some(id) = &request.tool {
            let spec =
                catalog::by_id(id).ok_or_else(|| KomarError::NotFound(format!("tool {id}")))?;
            let path = util::which(spec.binary).ok_or_else(|| {
                KomarError::Unsupported(format!(
                    "{} is not installed; install package {} or a tool profile",
                    spec.name, spec.packages.apt
                ))
            })?;
            let mut argv: Vec<String> = vec![];
            for (index, arg) in request.args.iter().enumerate() {
                if arg.contains('\0') || arg.contains('\n') && spec.id != "nmap" {
                    return Err(KomarError::BadRequest(
                        "argument contains control characters".into(),
                    ));
                }
                let _ = index;
                argv.push(arg.clone());
            }
            return Ok((path.display().to_string(), argv, Some(spec), spec.level));
        }
        if let Some(command) = &request.command {
            if command.is_empty() {
                return Err(KomarError::BadRequest("empty command".into()));
            }
            let program = &command[0];
            if program.contains('/') || program.contains('\\') {
                // Absolute or relative paths are allowed only for binaries that
                // exist; no shell metacharacters are interpreted because we do
                // not spawn a shell.
                if !std::path::Path::new(program).is_file() {
                    return Err(KomarError::NotFound(program.clone()));
                }
            } else if util::which(program).is_none() {
                return Err(KomarError::NotFound(program.clone()));
            }
            let mut argv = command[1..].to_vec();
            argv.extend(request.args.iter().cloned());
            return Ok((program.clone(), argv, None, AccessLevel::Root));
        }
        Err(KomarError::BadRequest(
            "provide either tool or command".into(),
        ))
    }

    fn apply_sandbox(
        &self,
        request: &ExecutionRequest,
        program: String,
        argv: Vec<String>,
    ) -> Result<(String, Vec<String>)> {
        match request.sandbox.as_deref().unwrap_or("none") {
            "none" => Ok((program, argv)),
            "bwrap" => {
                if util::which("bwrap").is_none() {
                    return Err(KomarError::Unsupported(
                        "bwrap is not installed (package bubblewrap)".into(),
                    ));
                }
                let mut args: Vec<String> = vec![
                    "--ro-bind".into(),
                    "/usr".into(),
                    "/usr".into(),
                    "--ro-bind".into(),
                    "/lib".into(),
                    "/lib".into(),
                    "--ro-bind".into(),
                    "/bin".into(),
                    "/bin".into(),
                    "--bind".into(),
                    self.workspace.display().to_string(),
                    "/work".into(),
                    "--chdir".into(),
                    "/work".into(),
                    "--unshare-net".into(),
                    "--die-with-parent".into(),
                    "--".into(),
                    program,
                ];
                args.extend(argv);
                Ok(("bwrap".into(), args))
            }
            "docker" => {
                if util::which("docker").is_none() {
                    return Err(KomarError::Unsupported(
                        "docker is not installed; container isolation is optional".into(),
                    ));
                }
                let image = request.image.clone().ok_or_else(|| {
                    KomarError::BadRequest("sandbox=docker requires an image".into())
                })?;
                let mut args: Vec<String> = vec![
                    "run".into(),
                    "--rm".into(),
                    "-v".into(),
                    format!("{}:/work", self.workspace.display()),
                    "-w".into(),
                    "/work".into(),
                    image,
                    program,
                ];
                args.extend(argv);
                Ok(("docker".into(), args))
            }
            other => Err(KomarError::BadRequest(format!(
                "unknown sandbox {other}; expected none, bwrap or docker"
            ))),
        }
    }

    pub fn history(&self) -> Vec<ExecutionResult> {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// Build an installation plan for a profile. Nothing is installed here.
    pub fn install_plan(&self, profile_id: &str) -> Result<InstallPlan> {
        let profile = catalog::profile(profile_id)
            .ok_or_else(|| KomarError::NotFound(format!("profile {profile_id}")))?;
        let manager = detect_package_manager();
        let mut steps = vec![];
        let mut notes = vec![];
        let mut metapackages = profile.metapackages.clone();

        match manager {
            Some(PackageManager::Apt) => {
                // On Kali, metapackages are the intended way to install a group.
                let is_kali = std::fs::read_to_string("/etc/os-release")
                    .map(|s| s.to_ascii_lowercase().contains("kali"))
                    .unwrap_or(false);
                if is_kali && !metapackages.is_empty() {
                    for meta in &metapackages {
                        steps.push(InstallStep {
                            package: meta.to_string(),
                            manager: "apt".into(),
                            command: format!("apt-get install -y {meta}"),
                            already_installed: false,
                        });
                    }
                } else {
                    for id in &profile.tools {
                        if let Some(t) = catalog::by_id(id) {
                            let installed = util::which(t.binary).is_some();
                            steps.push(InstallStep {
                                package: t.packages.apt.to_string(),
                                manager: "apt".into(),
                                command: format!("apt-get install -y {}", t.packages.apt),
                                already_installed: installed,
                            });
                        }
                    }
                }
                if !is_kali {
                    notes.push(
                        "This is not Kali Linux; individual distribution packages are planned instead of Kali metapackages."
                            .into(),
                    );
                }
            }
            Some(PackageManager::Dnf) => {
                for id in &profile.tools {
                    if let Some(t) = catalog::by_id(id) {
                        steps.push(InstallStep {
                            package: t.packages.dnf.to_string(),
                            manager: "dnf".into(),
                            command: format!("dnf install -y {}", t.packages.dnf),
                            already_installed: util::which(t.binary).is_some(),
                        });
                    }
                }
            }
            Some(PackageManager::Pacman) => {
                for id in &profile.tools {
                    if let Some(t) = catalog::by_id(id) {
                        steps.push(InstallStep {
                            package: t.packages.pacman.to_string(),
                            manager: "pacman".into(),
                            command: format!(
                                "pacman -S --needed --noconfirm {}",
                                t.packages.pacman
                            ),
                            already_installed: util::which(t.binary).is_some(),
                        });
                    }
                }
            }
            None => {
                notes.push(
                    "No supported package manager found. Install the tools manually from the vendor's official source."
                        .into(),
                );
            }
        }
        metapackages.clear();
        let automated = steps.iter().any(|s| !s.already_installed)
            && manager.is_some()
            && cfg!(target_os = "linux");
        Ok(InstallPlan {
            profile: profile.id.into(),
            manager: manager.map(|m| m.as_str().to_string()),
            steps,
            metapackages: profile.metapackages.iter().map(|s| s.to_string()).collect(),
            requires_root: true,
            automated,
            notes,
            confirmation_token: "INSTALL-TOOLS".into(),
        })
    }

    /// Execute an install plan after explicit confirmation. Linux only; uses the
    /// distribution package manager, never a downloaded blob.
    pub fn install(
        &self,
        actor: &str,
        plan: &InstallPlan,
        confirmation: &str,
    ) -> Result<Vec<(String, bool, String)>> {
        if confirmation != plan.confirmation_token {
            return Err(KomarError::PermissionDenied(
                "installation requires confirmation INSTALL-TOOLS".into(),
            ));
        }
        if !plan.automated {
            return Err(KomarError::Unsupported(
                "this plan is not automated on this platform; follow the notes".into(),
            ));
        }
        let mut results = vec![];
        for step in plan.steps.iter().filter(|s| !s.already_installed) {
            let out = util::run_command("sh", &["-c", &step.command], Duration::from_secs(1800));
            self.audit.record(
                &AuditRecord::new(
                    actor,
                    "tool.install",
                    step.package.clone(),
                    AccessLevel::Admin,
                    true,
                )
                .with_detail(step.command.clone())
                .with_outcome(if out.success { "ok" } else { "failed" }),
            );
            results.push((
                step.package.clone(),
                out.success,
                util::truncate(&format!("{}{}", out.stdout, out.stderr), 1000),
            ));
            if !out.success {
                break;
            }
        }
        Ok(results)
    }

    pub fn history_audit(&self) -> Vec<String> {
        self.history()
            .into_iter()
            .map(|r| format!("{} {} exit={:?}", r.started_at, r.tool, r.exit_code))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    Apt,
    Dnf,
    Pacman,
}

impl PackageManager {
    pub fn as_str(self) -> &'static str {
        match self {
            PackageManager::Apt => "apt",
            PackageManager::Dnf => "dnf",
            PackageManager::Pacman => "pacman",
        }
    }
}

pub fn detect_package_manager() -> Option<PackageManager> {
    if cfg!(target_os = "linux") {
        if util::which("apt-get").is_some() {
            Some(PackageManager::Apt)
        } else if util::which("dnf").is_some() {
            Some(PackageManager::Dnf)
        } else if util::which("pacman").is_some() {
            Some(PackageManager::Pacman)
        } else {
            None
        }
    } else {
        None
    }
}

fn probe_version(binary: &str) -> Option<String> {
    let out = util::run_command(binary, &["--version"], Duration::from_secs(3));
    let text = if out.stdout.trim().is_empty() {
        out.stderr
    } else {
        out.stdout
    };
    let first = text.lines().next()?.trim().to_string();
    if first.is_empty() {
        None
    } else {
        Some(util::truncate(&first, 120))
    }
}

/// Free-form command execution for "run this exact command" requests. Never
/// used by the agent planner; kept for the admin panel.
pub fn shell(command: &str, cwd: &std::path::Path, timeout: Duration) -> util::CommandOutput {
    #[cfg(unix)]
    {
        let _ = cwd;
        util::run_command("sh", &["-c", command], timeout)
    }
    #[cfg(not(unix))]
    {
        let _ = (command, cwd, timeout);
        util::CommandOutput {
            command: command.into(),
            success: false,
            exit_code: None,
            stdout: String::new(),
            stderr: "free-form shell execution is only available on Linux".into(),
            timed_out: false,
            duration_ms: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komaros_core::audit::MemoryAudit;

    fn manager() -> (ToolManager, Arc<MemoryAudit>) {
        let audit = Arc::new(MemoryAudit::default());
        let dir = std::env::temp_dir().join("komaros-tools-test");
        std::fs::create_dir_all(&dir).unwrap();
        (ToolManager::new(audit.clone(), dir, 64 * 1024, 30), audit)
    }

    #[test]
    fn catalog_statuses_are_complete() {
        let (m, _) = manager();
        let statuses = m.statuses(false);
        assert_eq!(statuses.len(), catalog::CATALOG.len());
        assert!(statuses.iter().all(|s| !s.installed || s.path.is_some()));
    }

    #[test]
    fn unknown_tool_is_not_found() {
        let (m, _) = manager();
        let err = m
            .execute(
                "tester",
                ExecutionRequest {
                    tool: Some("does-not-exist".into()),
                    command: None,
                    args: vec![],
                    level: AccessLevel::Root,
                    confirmation: None,
                    timeout_secs: None,
                    sandbox: None,
                    image: None,
                },
            )
            .unwrap_err();
        assert!(matches!(err, KomarError::NotFound(_)));
    }

    #[test]
    fn read_only_cannot_execute_admin_tool() {
        let (m, audit) = manager();
        let err = m
            .execute(
                "tester",
                ExecutionRequest {
                    tool: Some("tcpdump".into()),
                    command: None,
                    args: vec![],
                    level: AccessLevel::ReadOnly,
                    confirmation: None,
                    timeout_secs: None,
                    sandbox: None,
                    image: None,
                },
            )
            .unwrap_err();
        // Either the tool is missing (unsupported) or the permission check fires;
        // both are correct refusals.
        assert!(
            matches!(
                err,
                KomarError::PermissionDenied(_) | KomarError::Unsupported(_)
            ),
            "{err:?}"
        );
        if matches!(err, KomarError::PermissionDenied(_)) {
            assert!(audit.snapshot().iter().any(|r| !r.allowed));
        }
    }

    #[test]
    fn admin_command_requires_confirmation_and_runs() {
        let (m, _audit) = manager();
        // `whoami` exists on Windows and Linux, so this tests the policy rather
        // than a missing binary.
        let request = ExecutionRequest {
            tool: None,
            command: Some(vec!["whoami".into()]),
            args: vec![],
            level: AccessLevel::Admin,
            confirmation: None,
            timeout_secs: Some(5),
            sandbox: None,
            image: None,
        };
        if crate::util::which("whoami").is_none() {
            return;
        }
        let denied = m.execute("tester", request.clone()).unwrap_err();
        assert!(
            matches!(denied, KomarError::PermissionDenied(_)),
            "{denied:?}"
        );

        // Raw commands are ROOT-level by policy.
        let denied = m
            .execute(
                "tester",
                ExecutionRequest {
                    level: AccessLevel::Admin,
                    confirmation: Some("RUN-RAW-COMMAND".into()),
                    ..request.clone()
                },
            )
            .unwrap_err();
        assert!(matches!(denied, KomarError::PermissionDenied(_)));

        #[cfg(unix)]
        {
            let ok = m
                .execute(
                    "tester",
                    ExecutionRequest {
                        level: AccessLevel::Root,
                        confirmation: Some("RUN-RAW-COMMAND".into()),
                        ..request
                    },
                )
                .unwrap();
            assert!(ok.success);
            assert_eq!(m.history().len(), 1);
        }
    }

    #[test]
    fn install_plan_for_profile() {
        let (m, _) = manager();
        let plan = m.install_plan("network").unwrap();
        if cfg!(target_os = "linux") {
            assert!(plan.manager.is_some());
            assert!(!plan.steps.is_empty());
        }
        assert_eq!(plan.confirmation_token, "INSTALL-TOOLS");
        assert!(m.install_plan("nope").is_err());
    }

    #[test]
    fn install_requires_token() {
        let (m, _) = manager();
        let plan = m.install_plan("network").unwrap();
        assert!(m.install("tester", &plan, "yes").is_err());
    }
}
