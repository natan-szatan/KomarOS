use std::path::Path;
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitFile {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitStatus {
    pub branch: String,
    pub clean: bool,
    pub files: Vec<GitFile>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitResult {
    pub committed: bool,
    pub hash: String,
    pub message: String,
}

fn git(root: &Path, args: &[&str], timeout_secs: u64) -> Result<crate::util::CommandOutput> {
    let out = crate::util::run_command("git", args, Duration::from_secs(timeout_secs));
    if !out.success {
        let text = if out.stderr.trim().is_empty() {
            out.stdout.clone()
        } else {
            out.stderr.clone()
        };
        return Err(KomarError::Backend(format!(
            "git {}: {}",
            args.join(" "),
            crate::util::truncate(&text, 400)
        )));
    }
    let _ = root;
    Ok(out)
}

fn run_in(root: &Path, args: &[&str], timeout_secs: u64) -> Result<crate::util::CommandOutput> {
    // `git -C <root>` avoids changing the daemon's working directory.
    let root_str = root.display().to_string();
    let mut full = vec!["-C", root_str.as_str()];
    full.extend_from_slice(args);
    git(root, &full, timeout_secs)
}

pub fn is_repo(root: &Path) -> bool {
    run_in(root, &["rev-parse", "--is-inside-work-tree"], 5)
        .map(|o| o.stdout.trim() == "true")
        .unwrap_or(false)
}

pub fn status(root: &Path) -> Result<GitStatus> {
    if !is_repo(root) {
        return Err(KomarError::BadRequest(format!(
            "{} is not a git repository",
            root.display()
        )));
    }
    let branch = run_in(root, &["rev-parse", "--abbrev-ref", "HEAD"], 5)
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_else(|_| {
            // A fresh repository has no HEAD yet.
            run_in(root, &["symbolic-ref", "--short", "HEAD"], 5)
                .map(|o| o.stdout.trim().to_string())
                .unwrap_or_else(|_| "unborn".into())
        });
    let porcelain = run_in(root, &["status", "--porcelain=v1", "--branch"], 15)?.stdout;
    let mut files = vec![];
    let (mut ahead, mut behind) = (None, None);
    for line in porcelain.lines() {
        if line.starts_with("##") {
            // ## main...origin/main [ahead 1, behind 2]
            if let Some(rest) = line.split('[').nth(1) {
                for part in rest.trim_end_matches(']').split(',') {
                    let part = part.trim();
                    if let Some(n) = part.strip_prefix("ahead ") {
                        ahead = n.parse().ok();
                    }
                    if let Some(n) = part.strip_prefix("behind ") {
                        behind = n.parse().ok();
                    }
                }
            }
            continue;
        }
        if line.len() < 3 {
            continue;
        }
        let status_code = line[..2].trim().to_string();
        let path = line[3..].trim().to_string();
        files.push(GitFile {
            status: status_code,
            path,
        });
    }
    Ok(GitStatus {
        branch,
        clean: files.is_empty(),
        files,
        ahead,
        behind,
    })
}

pub fn diff_stat(root: &Path) -> Result<String> {
    Ok(run_in(root, &["diff", "--stat"], 15)?.stdout)
}

pub fn log(root: &Path, limit: usize) -> Result<Vec<String>> {
    let limit = limit.clamp(1, 100).to_string();
    let out = run_in(
        root,
        &["log", "--oneline", "-n", &limit, "--no-decorate"],
        10,
    )?;
    Ok(out.stdout.lines().map(str::to_string).collect())
}

/// Commit staged changes. Requires an explicit confirmation token; never amends
/// or force-pushes.
pub fn commit(root: &Path, message: &str, confirmation: &str) -> Result<CommitResult> {
    if confirmation != "CREATE-COMMIT" {
        return Err(KomarError::PermissionDenied(
            "commit requires confirmation CREATE-COMMIT".into(),
        ));
    }
    let message = message.trim();
    if message.len() < 5 {
        return Err(KomarError::BadRequest(
            "commit message must be at least 5 characters".into(),
        ));
    }
    if message.len() > 500 {
        return Err(KomarError::BadRequest("commit message is too long".into()));
    }
    let staged = run_in(root, &["diff", "--cached", "--name-only"], 10)?.stdout;
    if staged.trim().is_empty() {
        return Err(KomarError::Conflict(
            "nothing is staged; stage files before committing".into(),
        ));
    }
    let out = run_in(root, &["commit", "-m", message], 60)?;
    let hash = run_in(root, &["rev-parse", "HEAD"], 10)?
        .stdout
        .trim()
        .to_string();
    Ok(CommitResult {
        committed: out.success,
        hash,
        message: message.to_string(),
    })
}

/// Stage specific paths (or everything when `paths` is empty).
pub fn stage(root: &Path, paths: &[String]) -> Result<String> {
    let mut args: Vec<&str> = vec!["add", "--"];
    let owned: Vec<String> = if paths.is_empty() {
        vec![".".to_string()]
    } else {
        paths.to_vec()
    };
    for p in &owned {
        args.push(p.as_str());
    }
    run_in(root, &args, 30)?;
    Ok(format!("staged {} path(s)", owned.len()))
}

pub fn current_changes(root: &Path) -> Result<Vec<String>> {
    // Include untracked files: `git diff` alone would hide a brand-new file.
    Ok(status(root)?.files.into_iter().map(|f| f.path).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_repo_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_repo(dir.path()));
        assert!(status(dir.path()).is_err());
    }

    #[test]
    fn commit_requires_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        // Even outside a repo the confirmation check must come first.
        let err = commit(dir.path(), "a message", "yes").unwrap_err();
        assert!(matches!(err, KomarError::PermissionDenied(_)));
    }

    #[test]
    fn full_flow_in_a_temporary_repo() {
        if crate::util::which("git").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run =
            |args: &[&str]| crate::util::run_command("git", args, Duration::from_secs(30)).success;
        assert!(run(&["-C", &root.display().to_string(), "init", "-q"]));
        assert!(run(&[
            "-C",
            &root.display().to_string(),
            "config",
            "user.email",
            "t@example.com"
        ]));
        assert!(run(&[
            "-C",
            &root.display().to_string(),
            "config",
            "user.name",
            "Test"
        ]));
        std::fs::write(root.join("a.txt"), "hello").unwrap();

        let st = status(root).unwrap();
        assert!(!st.clean);
        assert_eq!(st.files.len(), 1);
        assert!(!current_changes(root).unwrap().is_empty());

        stage(root, &[]).unwrap();
        let result = commit(root, "add a.txt", "CREATE-COMMIT").unwrap();
        assert!(result.committed);
        assert_eq!(result.hash.len(), 40);
        assert!(status(root).unwrap().clean);
        assert!(!log(root, 5).unwrap().is_empty());
    }
}
