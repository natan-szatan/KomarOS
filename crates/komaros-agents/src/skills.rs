use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub source: String,
    pub tags: Vec<String>,
    pub body: String,
    pub content_hash: String,
}

/// Parse a `SKILL.md` with optional YAML-ish frontmatter. Only the keys KomarOS
/// needs are read; unknown keys are preserved in `frontmatter`.
pub fn parse_skill_md(raw: &str, path: &Path, source: &str) -> Result<Skill> {
    let (frontmatter, body) = split_frontmatter(raw);
    let mut name = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "skill".into());
    let mut description = String::new();
    let mut tags = vec![];
    for line in frontmatter.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        match key.trim() {
            "name" if !value.is_empty() => name = value,
            "description" => description = value,
            "tags" => {
                tags = value
                    .trim_matches(['[', ']'])
                    .split(',')
                    .map(|t| t.trim().trim_matches('"').to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            }
            _ => {}
        }
    }
    if description.is_empty() {
        // First non-empty prose line is a useful fallback description.
        description = body
            .lines()
            .find(|l| {
                let l = l.trim();
                !l.is_empty() && !l.starts_with('#')
            })
            .unwrap_or("")
            .chars()
            .take(240)
            .collect();
    }
    let content_hash = hex::encode(Sha256::digest(raw.as_bytes()));
    Ok(Skill {
        name,
        description,
        path: path.display().to_string(),
        source: source.into(),
        tags,
        body: body.trim().to_string(),
        content_hash,
    })
}

fn split_frontmatter(raw: &str) -> (String, String) {
    let trimmed = raw.trim_start_matches('\u{feff}');
    if !trimmed.starts_with("---") {
        return (String::new(), trimmed.to_string());
    }
    let rest = &trimmed[3..];
    if let Some(end) = rest.find("\n---") {
        let front = rest[..end].to_string();
        let body = rest[end + 4..].trim_start_matches(['\r', '\n']).to_string();
        (front, body)
    } else {
        (String::new(), trimmed.to_string())
    }
}

/// Discover skills in `<dir>/<name>/SKILL.md` and `<dir>/*.md` layouts.
pub fn discover(dir: &Path) -> Result<Vec<Skill>> {
    let mut out = vec![];
    if !dir.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let skill_md = path.join("SKILL.md");
            if skill_md.exists() {
                let raw = std::fs::read_to_string(&skill_md)?;
                if let Ok(skill) = parse_skill_md(&raw, &skill_md, "local") {
                    out.push(skill);
                }
            }
        } else if path.extension().map(|e| e == "md").unwrap_or(false) {
            if path.file_name().map(|n| n == "SKILL.md").unwrap_or(false) {
                let raw = std::fs::read_to_string(&path)?;
                if let Ok(skill) = parse_skill_md(&raw, &path, "local") {
                    out.push(skill);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Rank skills for a task by lexical overlap. This is deliberately simple and
/// inspectable; no hidden embedding decides which instructions are injected.
pub fn select(skills: &[Skill], task: &str, limit: usize) -> Vec<(Skill, u32)> {
    let task_lower = task.to_ascii_lowercase();
    let words: Vec<&str> = task_lower
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        .filter(|w| w.len() >= 3)
        .collect();
    let mut scored = vec![];
    for skill in skills {
        let mut score = 0u32;
        let name = skill.name.to_ascii_lowercase();
        if task_lower.contains(&name) {
            score += 8;
        }
        for word in &words {
            if name.contains(word) {
                score += 3;
            }
        }
        let haystack = format!("{} {}", skill.description, skill.body).to_ascii_lowercase();
        for word in &words {
            if haystack.contains(word) {
                score += 1;
            }
        }
        for tag in &skill.tags {
            if task_lower.contains(&tag.to_ascii_lowercase()) {
                score += 2;
            }
        }
        if score > 0 {
            scored.push((skill.clone(), score));
        }
    }
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.name.cmp(&b.0.name)));
    scored.truncate(limit);
    scored
}

/// Import skills from an Everything Claude Code checkout. Only `skills/<name>/`
/// directories are copied; the MIT attribution is written next to them.
pub fn import_ecc(ecc_root: &Path, dest: &Path, only: Option<&[String]>) -> Result<Vec<Skill>> {
    let source_dir = ecc_root.join("skills");
    if !source_dir.is_dir() {
        return Err(KomarError::BadRequest(format!(
            "{} does not look like ECC (skills/ missing)",
            ecc_root.display()
        )));
    }
    std::fs::create_dir_all(dest)?;
    let mut imported = vec![];
    for entry in std::fs::read_dir(&source_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(only) = only {
            if !only.iter().any(|o| o == &name) {
                continue;
            }
        }
        let skill_md = entry.path().join("SKILL.md");
        if !skill_md.exists() {
            continue;
        }
        let target = dest.join(&name);
        copy_skill_dir(&entry.path(), &target)?;
        let raw = std::fs::read_to_string(target.join("SKILL.md"))?;
        let mut skill = parse_skill_md(&raw, &target.join("SKILL.md"), "ecc")?;
        let origin = serde_json::json!({
            "source": "https://github.com/affaan-m/ECC",
            "license": "MIT",
            "upstream_skill": name,
            "imported_at": chrono::Utc::now().to_rfc3339(),
            "note": "Imported by KomarOS. ECC hooks are not executed; its SKILL.md format is mapped to KomarOS skills."
        });
        std::fs::write(
            target.join("KOMAROS_ORIGIN.json"),
            serde_json::to_vec_pretty(&origin)?,
        )?;
        skill.source = "ecc".into();
        imported.push(skill);
    }
    imported.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(imported)
}

fn copy_skill_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_skill_dir(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            let meta = entry.metadata()?;
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Create a user skill in the standard layout.
pub fn create(dest: &Path, name: &str, description: &str, body: &str) -> Result<Skill> {
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || name.is_empty()
    {
        return Err(KomarError::BadRequest(
            "skill name must be alphanumeric with - or _".into(),
        ));
    }
    let dir = dest.join(name);
    std::fs::create_dir_all(&dir)?;
    let content = format!(
        "---\nname: {name}\ndescription: {}\nmetadata:\n  origin: user\n---\n\n{}\n",
        description.replace('\n', " "),
        body.trim()
    );
    let path = dir.join("SKILL.md");
    std::fs::write(&path, &content)?;
    parse_skill_md(&content, &path, "user")
}

/// Load project rules (`rules/<lang>/*.md`) into a single prompt block, capped
/// so a huge rules directory cannot swallow the context window.
pub fn load_rules(rules_root: &Path, language: Option<&str>, max_chars: usize) -> Result<String> {
    let mut out = String::new();
    if !rules_root.exists() {
        return Ok(out);
    }
    let mut dirs = vec![rules_root.join("common")];
    if let Some(lang) = language {
        for candidate in [lang.to_string(), format!("{lang}-{}", std::env::consts::OS)] {
            dirs.push(rules_root.join(candidate));
        }
    }
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
            .collect();
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file)?;
            let header = format!(
                "\n## Rule: {}\n",
                file.file_name().unwrap_or_default().to_string_lossy()
            );
            if out.len() + text.len() + header.len() > max_chars {
                out.push_str("\n[rules truncated to fit the context]\n");
                return Ok(out);
            }
            out.push_str(&header);
            out.push_str(text.trim());
            out.push('\n');
        }
    }
    Ok(out)
}

/// Read the origin metadata of an imported skill, when present.
pub fn origin(path: &Path) -> Option<serde_json::Value> {
    let file = Path::new(path).parent()?.join("KOMAROS_ORIGIN.json");
    let raw = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn group_by_source(skills: &[Skill]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for s in skills {
        *out.entry(s.source.clone()).or_insert(0) += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_md() -> &'static str {
        "---\nname: architecture-decision-records\ndescription: Capture architectural decisions as ADRs. Use when the user says record this decision.\nmetadata:\n  origin: ECC\n  version: 1.0.0\n---\n\n# ADR\n\nWrite an ADR in docs/adr/.\n"
    }

    #[test]
    fn parses_frontmatter_and_body() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("SKILL.md");
        let skill = parse_skill_md(sample_md(), &path, "ecc").unwrap();
        assert_eq!(skill.name, "architecture-decision-records");
        assert!(skill.description.contains("ADR"));
        assert!(skill.body.contains("docs/adr"));
        assert_eq!(skill.content_hash.len(), 64);
    }

    #[test]
    fn missing_frontmatter_uses_directory_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("my-skill").join("SKILL.md");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let skill = parse_skill_md("# Title\nDoes a thing.", &path, "local").unwrap();
        assert_eq!(skill.name, "my-skill");
        assert!(skill.description.contains("Does a thing"));
    }

    #[test]
    fn discovery_and_selection() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("repomap");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(
            a.join("SKILL.md"),
            "---\nname: repomap\ndescription: map the architecture of a repository\n---\nbody",
        )
        .unwrap();
        let b = dir.path().join("tests");
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(
            b.join("SKILL.md"),
            "---\nname: rust-testing\ndescription: write cargo tests\n---\nbody",
        )
        .unwrap();

        let skills = discover(dir.path()).unwrap();
        assert_eq!(skills.len(), 2);
        let picked = select(&skills, "map the architecture of this repository", 3);
        assert_eq!(picked[0].0.name, "repomap");
        assert!(picked[0].1 > 0);
        let none = select(&skills, "unrelated question", 3);
        assert!(none.is_empty());
    }

    #[test]
    fn imports_ecc_skills_with_attribution() {
        let dir = tempfile::tempdir().unwrap();
        let ecc = dir.path().join("ECC");
        let skills = ecc.join("skills");
        std::fs::create_dir_all(skills.join("repomap")).unwrap();
        std::fs::create_dir_all(skills.join("no-skill-md")).unwrap();
        std::fs::write(skills.join("repomap").join("SKILL.md"), sample_md()).unwrap();
        std::fs::write(skills.join("repomap").join("extra.md"), "extra").unwrap();
        std::fs::write(skills.join("no-skill-md").join("README.md"), "x").unwrap();

        let dest = dir.path().join("skills");
        let imported = import_ecc(&ecc, &dest, None).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].source, "ecc");
        assert!(dest.join("repomap").join("SKILL.md").exists());
        assert!(dest.join("repomap").join("extra.md").exists());
        let origin = origin(Path::new(&imported[0].path)).unwrap();
        assert_eq!(origin["license"].as_str(), Some("MIT"));

        // Importing only a subset works too.
        let dest2 = dir.path().join("skills2");
        assert!(import_ecc(&ecc, &dest2, Some(&["missing".into()]))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn creates_user_skill() {
        let dir = tempfile::tempdir().unwrap();
        let skill = create(
            dir.path(),
            "my-skill",
            "does something",
            "# Steps\n1. Do it",
        )
        .unwrap();
        assert_eq!(skill.name, "my-skill");
        assert!(skill.body.contains("Do it"));
        assert!(create(dir.path(), "../evil", "x", "y").is_err());
    }

    #[test]
    fn loads_rules_with_a_cap() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("common")).unwrap();
        std::fs::write(dir.path().join("common").join("a.md"), "Always run tests.").unwrap();
        std::fs::create_dir_all(dir.path().join("rust")).unwrap();
        std::fs::write(
            dir.path().join("rust").join("b.md"),
            "Prefer Result over panics.",
        )
        .unwrap();
        let rules = load_rules(dir.path(), Some("rust"), 10_000).unwrap();
        assert!(rules.contains("Always run tests"));
        assert!(rules.contains("Prefer Result"));
        let capped = load_rules(dir.path(), Some("rust"), 30).unwrap();
        assert!(capped.len() < 200);
    }
}
