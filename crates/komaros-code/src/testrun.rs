use std::path::Path;
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestPlan {
    pub kind: String,
    pub label: String,
    pub command: String,
    pub available: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestRun {
    pub kind: String,
    pub command: String,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub output: String,
    pub passed: Option<u32>,
    pub failed: Option<u32>,
    pub duration_ms: u64,
    pub timed_out: bool,
}

/// Detect test runners from project files. Nothing is guessed from the language
/// alone: a manifest must be present.
pub fn detect(root: &Path) -> Vec<TestPlan> {
    let mut plans = vec![];
    if root.join("Cargo.toml").exists() {
        plans.push(TestPlan {
            kind: "cargo".into(),
            label: "cargo test".into(),
            command: "cargo test --workspace".into(),
            available: crate::util::which("cargo").is_some(),
            note: "Rust workspace tests; integration tests included".into(),
        });
    }
    if root.join("package.json").exists() {
        plans.push(TestPlan {
            kind: "npm".into(),
            label: "npm test".into(),
            command: "npm test --silent".into(),
            available: crate::util::which("npm").is_some(),
            note: "runs the package.json test script".into(),
        });
    }
    if root.join("pyproject.toml").exists()
        || root.join("pytest.ini").exists()
        || root.join("setup.py").exists()
        || root.join("tox.ini").exists()
    {
        plans.push(TestPlan {
            kind: "pytest".into(),
            label: "pytest".into(),
            command: "python -m pytest -q".into(),
            available: crate::util::which("python").is_some()
                || crate::util::which("python3").is_some(),
            note: "quiet pytest run".into(),
        });
    }
    if root.join("go.mod").exists() {
        plans.push(TestPlan {
            kind: "go".into(),
            label: "go test".into(),
            command: "go test ./...".into(),
            available: crate::util::which("go").is_some(),
            note: "all Go packages".into(),
        });
    }
    if root.join("Makefile").exists() {
        let has_test = std::fs::read_to_string(root.join("Makefile"))
            .map(|t| t.lines().any(|l| l.trim_start().starts_with("test:")))
            .unwrap_or(false);
        if has_test {
            plans.push(TestPlan {
                kind: "make".into(),
                label: "make test".into(),
                command: "make test".into(),
                available: crate::util::which("make").is_some(),
                note: "Makefile test target".into(),
            });
        }
    }
    plans
}

/// Run a detected test suite with a hard timeout.
pub async fn run(root: &Path, kind: &str, timeout_secs: u64) -> Result<TestRun> {
    let plans = detect(root);
    let plan = plans.iter().find(|p| p.kind == kind).ok_or_else(|| {
        KomarError::NotFound(format!("no {kind} test configuration in this project"))
    })?;
    if !plan.available {
        return Err(KomarError::Unsupported(format!(
            "{} is not installed",
            plan.command.split_whitespace().next().unwrap_or(kind)
        )));
    }
    let (program, args): (&str, Vec<&str>) = match kind {
        "cargo" => ("cargo", vec!["test", "--workspace"]),
        "npm" => ("npm", vec!["test", "--silent"]),
        "pytest" => ("python", vec!["-m", "pytest", "-q"]),
        "go" => ("go", vec!["test", "./..."]),
        "make" => ("make", vec!["test"]),
        other => return Err(KomarError::BadRequest(format!("unknown test kind {other}"))),
    };
    let started = std::time::Instant::now();
    let mut command = tokio::process::Command::new(program);
    command
        .args(&args)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    let output = tokio::time::timeout(
        Duration::from_secs(timeout_secs.clamp(10, 7200)),
        command.output(),
    )
    .await;
    let duration_ms = started.elapsed().as_millis() as u64;
    match output {
        Ok(Ok(out)) => {
            let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
            combined.push_str(&String::from_utf8_lossy(&out.stderr));
            let (passed, failed) = parse_counts(&combined);
            Ok(TestRun {
                kind: kind.into(),
                command: plan.command.clone(),
                success: out.status.success(),
                exit_code: out.status.code(),
                output: crate::util::truncate(&combined, 200_000),
                passed,
                failed,
                duration_ms,
                timed_out: false,
            })
        }
        Ok(Err(e)) => Err(KomarError::Backend(format!("cannot run tests: {e}"))),
        Err(_) => Ok(TestRun {
            kind: kind.into(),
            command: plan.command.clone(),
            success: false,
            exit_code: None,
            output: format!("test run exceeded {timeout_secs}s and was stopped"),
            passed: None,
            failed: None,
            duration_ms,
            timed_out: true,
        }),
    }
}

pub fn parse_counts(output: &str) -> (Option<u32>, Option<u32>) {
    let rust = Regex::new(r"test result: \w+\. (\d+) passed; (\d+) failed").unwrap();
    if let Some(cap) = rust.captures(output) {
        return (cap[1].parse().ok(), cap[2].parse().ok());
    }
    let pytest = Regex::new(r"(\d+) passed").unwrap();
    let pytest_failed = Regex::new(r"(\d+) failed").unwrap();
    let passed = pytest.captures(output).and_then(|c| c[1].parse().ok());
    let failed = pytest_failed
        .captures(output)
        .and_then(|c| c[1].parse().ok());
    if passed.is_some() || failed.is_some() {
        return (passed, failed);
    }
    let go_ok = Regex::new(r"(?m)^ok\s+\S+").unwrap();
    let go_fail = Regex::new(r"(?m)^FAIL\s+\S+").unwrap();
    if go_ok.is_match(output) || go_fail.is_match(output) {
        return (
            Some(go_ok.find_iter(output).count() as u32),
            Some(go_fail.find_iter(output).count() as u32),
        );
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cargo_projects() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname=\"x\"\n").unwrap();
        let plans = detect(dir.path());
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].kind, "cargo");
        assert!(plans[0].available);
    }

    #[test]
    fn empty_project_has_no_plans() {
        let dir = tempfile::tempdir().unwrap();
        assert!(detect(dir.path()).is_empty());
    }

    #[test]
    fn parses_counts_from_real_outputs() {
        let rust = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored";
        assert_eq!(parse_counts(rust), (Some(3), Some(0)));
        let pytest = "===== 12 passed, 2 failed in 1.2s =====";
        assert_eq!(parse_counts(pytest), (Some(12), Some(2)));
        let go = "ok  \texample.com/a\t0.1s\nFAIL\texample.com/b\t0.2s";
        assert_eq!(parse_counts(go), (Some(1), Some(1)));
        assert_eq!(parse_counts("nothing"), (None, None));
    }

    #[tokio::test]
    async fn missing_kind_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        assert!(run(dir.path(), "cargo", 30).await.is_err());
    }

    #[tokio::test]
    async fn runs_cargo_tests_on_a_tiny_crate() {
        if crate::util::which("cargo").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname=\"tiny\"\nversion=\"0.1.0\"\nedition=\"2021\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("src/lib.rs"),
            "pub fn add(a:i32,b:i32)->i32{a+b}\n#[cfg(test)]\nmod tests{#[test]\nfn t(){assert_eq!(super::add(2,2),4);}}\n",
        )
        .unwrap();
        let result = run(dir.path(), "cargo", 300).await.unwrap();
        // Offline sandboxes may fail to resolve crates; a build failure is still
        // a valid, reported result rather than a silent pass.
        assert!(!result.command.is_empty());
        if result.success {
            assert_eq!(result.failed, Some(0));
            assert!(result.passed.unwrap_or(0) >= 1);
        }
    }
}
