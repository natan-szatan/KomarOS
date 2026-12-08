use std::path::{Path, PathBuf};

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditResult {
    pub file: String,
    pub backup: String,
    pub diff: String,
    pub lines_added: usize,
    pub lines_removed: usize,
    pub requires_restart: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteResult {
    pub file: String,
    pub backup: Option<String>,
    pub created: bool,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub file: String,
    pub backup: String,
    pub created_at: String,
}

fn backups_root(root: &Path) -> PathBuf {
    root.join(".komaros").join("edit-backups")
}

/// Replace exactly one occurrence of `old` with `new`. Refuses when the text is
/// missing or ambiguous, so an agent cannot silently corrupt a file.
pub fn replace(root: &Path, relative: &str, old: &str, new: &str) -> Result<EditResult> {
    if old.is_empty() {
        return Err(KomarError::BadRequest("old text must not be empty".into()));
    }
    let root = std::fs::canonicalize(root)?;
    let path = komaros_core::paths::safe_join(&root, relative)?;
    let canonical = std::fs::canonicalize(&path)
        .map_err(|e| KomarError::NotFound(format!("{}: {e}", path.display())))?;
    if !canonical.starts_with(&root) {
        return Err(KomarError::PermissionDenied(
            "file is outside the project".into(),
        ));
    }
    let original = std::fs::read_to_string(&canonical)?;
    let matches = original.matches(old).count();
    if matches == 0 {
        return Err(KomarError::BadRequest(format!(
            "the text to replace was not found in {relative}"
        )));
    }
    if matches > 1 {
        return Err(KomarError::Conflict(format!(
            "the text to replace occurs {matches} times in {relative}; add more context"
        )));
    }
    let updated = original.replacen(old, new, 1);
    let backup = backup_file(&root, &canonical, &original)?;
    std::fs::write(&canonical, &updated)?;
    let (added, removed) = diff_counts(&original, &updated);
    Ok(EditResult {
        file: relative.to_string(),
        backup: backup.display().to_string(),
        diff: unified_diff(relative, &original, &updated),
        lines_added: added,
        lines_removed: removed,
        requires_restart: Path::new(relative)
            .file_name()
            .map(|n| n.to_string_lossy().contains("main.rs"))
            .unwrap_or(false),
    })
}

/// Write a whole file (creating it if needed), keeping a backup of any previous
/// content.
pub fn write_file(root: &Path, relative: &str, content: &str) -> Result<WriteResult> {
    let root = std::fs::canonicalize(root)?;
    let path = komaros_core::paths::safe_join(&root, relative)?;
    let created = !path.exists();
    let backup = if created {
        None
    } else {
        let previous = std::fs::read_to_string(&path).unwrap_or_default();
        Some(backup_file(&root, &path, &previous)?.display().to_string())
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, content)?;
    Ok(WriteResult {
        file: relative.to_string(),
        backup,
        created,
        bytes: content.len(),
    })
}

fn backup_file(root: &Path, path: &Path, content: &str) -> Result<PathBuf> {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let relative = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace(['\\', '/'], "__");
    let dir = backups_root(root).join(stamp.to_string());
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(relative);
    std::fs::write(&target, content)?;
    // A small manifest makes `list_backups` and rollback straightforward.
    let manifest = dir.join("manifest.json");
    let entry = serde_json::json!({
        "file": path.strip_prefix(root).unwrap_or(path).display().to_string(),
        "backup": target.display().to_string(),
        "sha256": hex::encode(Sha256::digest(content.as_bytes())),
        "created_at": chrono::Utc::now().to_rfc3339(),
    });
    std::fs::write(manifest, serde_json::to_vec_pretty(&entry)?)?;
    Ok(target)
}

pub fn list_backups(root: &Path) -> Result<Vec<BackupEntry>> {
    let dir = backups_root(root);
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let manifest = entry.path().join("manifest.json");
        if let Ok(raw) = std::fs::read_to_string(manifest) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
                out.push(BackupEntry {
                    file: value["file"].as_str().unwrap_or("").to_string(),
                    backup: value["backup"].as_str().unwrap_or("").to_string(),
                    created_at: value["created_at"].as_str().unwrap_or("").to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

/// Restore a file from a backup produced by this module.
pub fn revert(root: &Path, relative: &str, backup: &str) -> Result<String> {
    let root = std::fs::canonicalize(root)?;
    let backup_path = komaros_core::paths::safe_join(&root, backup)?;
    let canonical_backup = std::fs::canonicalize(&backup_path)
        .map_err(|e| KomarError::NotFound(format!("{backup}: {e}")))?;
    if !canonical_backup.starts_with(backups_root(&root)) {
        return Err(KomarError::PermissionDenied(
            "backup must live under .komaros/edit-backups".into(),
        ));
    }
    let target = komaros_core::paths::safe_join(&root, relative)?;
    let canonical_target = std::fs::canonicalize(&target)
        .map_err(|e| KomarError::NotFound(format!("{}: {e}", target.display())))?;
    if !canonical_target.starts_with(&root) {
        return Err(KomarError::PermissionDenied(
            "file is outside the project".into(),
        ));
    }
    let content = std::fs::read_to_string(&canonical_backup)?;
    std::fs::write(&canonical_target, &content)?;
    Ok(format!("restored {relative} from {backup}"))
}

/// Minimal unified-style diff: common prefix/suffix with the changed middle.
pub fn unified_diff(path: &str, old: &str, new: &str) -> String {
    if old == new {
        return String::new();
    }
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_lines.len().saturating_sub(prefix)
        && suffix < new_lines.len().saturating_sub(prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let context_start = prefix.saturating_sub(3);
    let mut out = format!("--- a/{path}\n+++ b/{path}\n");
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        context_start + 1,
        old_lines.len() - context_start - suffix,
        context_start + 1,
        new_lines.len() - context_start - suffix
    ));
    for line in &old_lines[context_start..prefix] {
        out.push_str(&format!(" {line}\n"));
    }
    for line in &old_lines[prefix..old_lines.len() - suffix] {
        out.push_str(&format!("-{line}\n"));
    }
    for line in &new_lines[prefix..new_lines.len() - suffix] {
        out.push_str(&format!("+{line}\n"));
    }
    for line in &old_lines[old_lines.len() - suffix..] {
        out.push_str(&format!(" {line}\n"));
    }
    out
}

fn diff_counts(old: &str, new: &str) -> (usize, usize) {
    let old_lines: std::collections::BTreeMap<&str, usize> =
        old.lines().fold(Default::default(), |mut acc, l| {
            *acc.entry(l).or_insert(0) += 1;
            acc
        });
    let new_lines: std::collections::BTreeMap<&str, usize> =
        new.lines().fold(Default::default(), |mut acc, l| {
            *acc.entry(l).or_insert(0) += 1;
            acc
        });
    let added = new_lines
        .iter()
        .map(|(l, n)| n.saturating_sub(*old_lines.get(l).unwrap_or(&0)))
        .sum();
    let removed = old_lines
        .iter()
        .map(|(l, n)| n.saturating_sub(*new_lines.get(l).unwrap_or(&0)))
        .sum();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(
            dir.path().join("src/lib.rs"),
            "fn main() {\n    println!(\"hello\");\n}\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn replaces_once_and_keeps_a_backup() {
        let dir = repo();
        let result = replace(
            dir.path(),
            "src/lib.rs",
            "println!(\"hello\")",
            "println!(\"komaros\")",
        )
        .unwrap();
        assert_eq!(result.lines_added, 1);
        assert_eq!(result.lines_removed, 1);
        assert!(Path::new(&result.backup).exists());
        assert!(result.diff.contains("-    println!(\"hello\");"));
        assert!(result.diff.contains("+    println!(\"komaros\");"));

        let content = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();
        assert!(content.contains("komaros"));

        // Revert restores the original text.
        let relative_backup = Path::new(&result.backup)
            .strip_prefix(&std::fs::canonicalize(dir.path()).unwrap())
            .unwrap()
            .to_string_lossy()
            .to_string();
        revert(dir.path(), "src/lib.rs", &relative_backup).unwrap();
        let restored = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();
        assert!(restored.contains("hello"));
    }

    #[test]
    fn refuses_ambiguous_or_missing_text() {
        let dir = repo();
        assert!(replace(dir.path(), "src/lib.rs", "missing", "x").is_err());
        std::fs::write(dir.path().join("src/lib.rs"), "a\na\n").unwrap();
        let err = replace(dir.path(), "src/lib.rs", "a", "b").unwrap_err();
        assert!(matches!(err, KomarError::Conflict(_)));
    }

    #[test]
    fn refuses_paths_outside_the_repo() {
        let dir = repo();
        assert!(replace(dir.path(), "../x", "a", "b").is_err());
        assert!(write_file(dir.path(), "/etc/passwd", "x").is_err());
    }

    #[test]
    fn write_file_creates_and_backs_up() {
        let dir = repo();
        let created = write_file(dir.path(), "src/new.rs", "pub fn new() {}\n").unwrap();
        assert!(created.created);
        assert!(created.backup.is_none());
        let updated = write_file(dir.path(), "src/new.rs", "pub fn newer() {}\n").unwrap();
        assert!(!updated.created);
        assert!(updated.backup.is_some());
        assert!(!list_backups(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn diff_handles_pure_addition_and_deletion() {
        let added = unified_diff("f", "a\n", "a\nb\n");
        assert!(added.contains("+b"));
        let removed = unified_diff("f", "a\nb\n", "a\n");
        assert!(removed.contains("-b"));
    }
}
