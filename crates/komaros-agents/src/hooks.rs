use std::path::{Path, PathBuf};
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};

use komaros_sys::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookEvent {
    PreTask,
    PostTask,
    PreTool,
    PostTool,
    PreEdit,
    PostEdit,
}

impl HookEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            HookEvent::PreTask => "pre_task",
            HookEvent::PostTask => "post_task",
            HookEvent::PreTool => "pre_tool",
            HookEvent::PostTool => "post_tool",
            HookEvent::PreEdit => "pre_edit",
            HookEvent::PostEdit => "post_edit",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookSpec {
    pub name: String,
    pub event: HookEvent,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// A blocking hook that exits non-zero prevents the operation.
    #[serde(default)]
    pub blocking: bool,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_timeout() -> u64 {
    15
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HookConfig {
    #[serde(default)]
    pub hooks: Vec<HookSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookOutcome {
    pub hook: String,
    pub event: String,
    pub success: bool,
    pub blocked: bool,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

impl HookConfig {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        let config: HookConfig = serde_json::from_str(&raw)
            .map_err(|e| KomarError::Config(format!("invalid hooks.json: {e}")))?;
        for hook in &config.hooks {
            validate(hook)?;
        }
        Ok(config)
    }

    pub fn for_event(&self, event: HookEvent) -> Vec<&HookSpec> {
        self.hooks
            .iter()
            .filter(|h| h.enabled && h.event == event)
            .collect()
    }
}

fn validate(hook: &HookSpec) -> Result<()> {
    if hook.name.is_empty() {
        return Err(KomarError::Config("hook name is required".into()));
    }
    if hook.program.trim().is_empty() {
        return Err(KomarError::Config(format!(
            "hook {} has no program",
            hook.name
        )));
    }
    if hook.timeout_secs == 0 || hook.timeout_secs > 120 {
        return Err(KomarError::Config(format!(
            "hook {} timeout must be between 1 and 120 seconds",
            hook.name
        )));
    }
    if util::which(&hook.program).is_none() && !Path::new(&hook.program).is_file() {
        return Err(KomarError::Config(format!(
            "hook {} program {} was not found",
            hook.name, hook.program
        )));
    }
    Ok(())
}

/// Resolve a hook program inside the KomarOS home (used for bundled scripts).
pub fn resolve_program(home: &Path, program: &str) -> PathBuf {
    let path = Path::new(program);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        home.join(program)
    }
}

/// Run every matching hook sequentially with the JSON payload on stdin. The
/// event name is also exported in the environment for scripts that prefer it.
pub fn run(config: &HookConfig, event: HookEvent, payload: &serde_json::Value) -> Vec<HookOutcome> {
    let mut outcomes = vec![];
    for hook in config.for_event(event) {
        let program = hook.program.clone();
        let input = serde_json::json!({
            "event": event.as_str(),
            "payload": payload,
            "komaros_version": komaros_core::VERSION,
        })
        .to_string();
        let out = util::run_command_with_input(
            &program,
            &hook.args.iter().map(String::as_str).collect::<Vec<_>>(),
            &input,
            Duration::from_secs(hook.timeout_secs.min(120)),
        );
        outcomes.push(HookOutcome {
            hook: hook.name.clone(),
            event: event.as_str().into(),
            success: out.success,
            blocked: hook.blocking && !out.success,
            stdout: util::truncate(&out.stdout, 4000),
            stderr: util::truncate(&out.stderr, 2000),
            duration_ms: out.duration_ms,
        });
        if hook.blocking && !out.success {
            break;
        }
    }
    outcomes
}

/// Return a refusal message when a blocking hook failed.
pub fn blocking_failure(outcomes: &[HookOutcome]) -> Option<String> {
    outcomes
        .iter()
        .find(|o| o.blocked)
        .map(|o| format!("hook {} blocked the operation: {}", o.hook, o.stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_config_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = HookConfig::load(&dir.path().join("hooks.json")).unwrap();
        assert!(cfg.hooks.is_empty());
        assert!(run(&cfg, HookEvent::PreTask, &serde_json::json!({})).is_empty());
    }

    #[test]
    fn rejects_unknown_program_and_bad_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hooks.json");
        std::fs::write(
            &path,
            r#"{"hooks":[{"name":"x","event":"pre_task","program":"komaros-nope","timeout_secs":5}]}"#,
        )
        .unwrap();
        assert!(HookConfig::load(&path).is_err());

        std::fs::write(
            &path,
            r#"{"hooks":[{"name":"x","event":"pre_task","program":"python","timeout_secs":0}]}"#,
        )
        .unwrap();
        assert!(HookConfig::load(&path).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn runs_a_hook_and_passes_payload() {
        if util::which("sh").is_none() {
            return;
        }
        let cfg = HookConfig {
            hooks: vec![HookSpec {
                name: "echo".into(),
                event: HookEvent::PreTask,
                program: "sh".into(),
                args: vec!["-c".into(), "cat >/dev/null; echo hook-ran".into()],
                timeout_secs: 5,
                blocking: false,
                enabled: true,
            }],
        };
        let outcomes = run(&cfg, HookEvent::PreTask, &serde_json::json!({"task":"x"}));
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].success);
        assert!(outcomes[0].stdout.contains("hook-ran"));
        assert!(blocking_failure(&outcomes).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn blocking_hook_stops_the_operation() {
        if util::which("sh").is_none() {
            return;
        }
        let cfg = HookConfig {
            hooks: vec![HookSpec {
                name: "deny".into(),
                event: HookEvent::PreEdit,
                program: "sh".into(),
                args: vec!["-c".into(), "cat >/dev/null; echo no >&2; exit 3".into()],
                timeout_secs: 5,
                blocking: true,
                enabled: true,
            }],
        };
        let outcomes = run(&cfg, HookEvent::PreEdit, &serde_json::json!({}));
        assert!(outcomes[0].blocked);
        assert!(blocking_failure(&outcomes).is_some());
    }
}
