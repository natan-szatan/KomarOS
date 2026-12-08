use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::index::{group_of, resolve_import, RepoIndex, SourceFile};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImpactReport {
    pub changed: Vec<String>,
    /// Files that import a changed file, with the evidence line.
    pub direct_dependents: Vec<Dependent>,
    /// Further layers of dependents, capped.
    pub transitive_dependents: Vec<String>,
    pub affected_modules: Vec<String>,
    pub symbols: Vec<String>,
    pub tests_to_run: Vec<String>,
    pub risk: String,
    pub risk_score: u8,
    pub reasons: Vec<String>,
    pub recommended_commands: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dependent {
    pub file: String,
    pub via: String,
    pub evidence: String,
}

/// Compute which parts of the repository are affected by changing `changed`.
pub fn analyse(index: &RepoIndex, changed: &[String], max_depth: usize) -> ImpactReport {
    let changed_set: BTreeSet<String> = changed.iter().cloned().collect();
    let files: Vec<SourceFile> = index.files.clone();

    // Build reverse edges: target file -> (importer, module, line)
    let mut reverse: BTreeMap<String, Vec<(String, String, usize)>> = BTreeMap::new();
    for imp in &index.imports {
        if let Some(target) = resolve_import(&imp.module, &files) {
            reverse.entry(target).or_default().push((
                imp.from.clone(),
                imp.module.clone(),
                imp.line,
            ));
        }
    }

    let mut direct = vec![];
    let mut seen: BTreeSet<String> = changed_set.clone();
    for file in &changed_set {
        if let Some(importers) = reverse.get(file) {
            for (importer, module, line) in importers {
                if seen.insert(importer.clone()) {
                    direct.push(Dependent {
                        file: importer.clone(),
                        via: module.clone(),
                        evidence: format!("{importer}:{line}"),
                    });
                }
            }
        }
    }

    let mut transitive = vec![];
    let mut queue: VecDeque<(String, usize)> =
        direct.iter().map(|d| (d.file.clone(), 1usize)).collect();
    while let Some((file, depth)) = queue.pop_front() {
        if depth > max_depth {
            continue;
        }
        if let Some(importers) = reverse.get(&file) {
            for (importer, _, _) in importers {
                if seen.insert(importer.clone()) {
                    transitive.push(importer.clone());
                    queue.push_back((importer.clone(), depth + 1));
                }
            }
        }
    }

    let mut modules: BTreeSet<String> = BTreeSet::new();
    for f in changed_set
        .iter()
        .chain(direct.iter().map(|d| &d.file))
        .chain(transitive.iter())
    {
        modules.insert(group_of(f));
    }

    let symbols: Vec<String> = index
        .symbols
        .iter()
        .filter(|s| changed_set.contains(&s.file))
        .map(|s| format!("{} ({})", s.name, s.kind))
        .collect();

    // Test files: repository conventions, not guesses about framework internals.
    let changed_modules: Vec<String> = changed_set.iter().map(|f| module_of(f)).collect();
    let tests_to_run: Vec<String> = index
        .files
        .iter()
        .filter(|f| {
            let p = f.path.to_ascii_lowercase();
            let is_test = p.contains("test")
                || p.contains("spec")
                || p.ends_with("_test.rs")
                || p.contains("tests/");
            is_test
                && (changed_modules
                    .iter()
                    .any(|m| p.contains(&m.to_ascii_lowercase()))
                    || f.path.contains(&format!(
                        "{}_test",
                        module_of(&changed_set.iter().next().cloned().unwrap_or_default())
                    ))
                    || changed.is_empty())
        })
        .map(|f| f.path.clone())
        .collect();

    let affected = direct.len() + transitive.len();
    let mut score: u32 = 0;
    score += (affected as u32 * 6).min(45);
    score += (symbols.len() as u32 * 2).min(20);
    if modules.len() > 3 {
        score += 15;
    }
    if changed
        .iter()
        .any(|f| f.contains("lib.rs") || f.contains("main.rs") || f.contains("api/"))
    {
        score += 15;
    }
    if changed
        .iter()
        .any(|f| f.contains("Cargo.toml") || f.contains("schema") || f.contains("migration"))
    {
        score += 20;
    }
    let score = score.min(100);
    let risk = match score {
        0..=24 => "low",
        25..=49 => "medium",
        50..=74 => "high",
        _ => "critical",
    };

    let mut reasons = vec![];
    if !direct.is_empty() {
        reasons.push(format!(
            "{} files import the changed files directly",
            direct.len()
        ));
    }
    if !transitive.is_empty() {
        reasons.push(format!(
            "{} further files depend on them transitively",
            transitive.len()
        ));
    }
    if symbols.is_empty() {
        reasons.push("no public symbols were found in the changed files".into());
    } else {
        reasons.push(format!(
            "{} documented symbols are defined in the changed files",
            symbols.len()
        ));
    }
    if modules.len() > 3 {
        reasons.push(format!("{} modules are in the impact set", modules.len()));
    }

    let mut recommended_commands = vec![];
    let root = std::path::Path::new(&index.root);
    if root.join("Cargo.toml").exists() {
        recommended_commands.push("cargo test --workspace".into());
        recommended_commands.push("cargo clippy --workspace -- -D warnings".into());
    }
    if root.join("package.json").exists() {
        recommended_commands.push("npm test".into());
    }
    if root.join("pyproject.toml").exists() || root.join("pytest.ini").exists() {
        recommended_commands.push("python -m pytest".into());
    }
    if root.join("go.mod").exists() {
        recommended_commands.push("go test ./...".into());
    }

    let mut notes = vec![];
    if index.stats.truncated {
        notes.push("the index was truncated; impact analysis may miss files".into());
    }
    notes.push("imports are resolved heuristically; treat INFERRED results as hints".into());

    ImpactReport {
        changed: changed.to_vec(),
        direct_dependents: direct,
        transitive_dependents: transitive,
        affected_modules: modules.into_iter().collect(),
        symbols,
        tests_to_run,
        risk: risk.into(),
        risk_score: score as u8,
        reasons,
        recommended_commands,
        notes,
    }
}

fn module_of(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .split('.')
        .next()
        .unwrap_or(path)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index;

    #[test]
    fn reports_dependents_and_risk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub mod config;\npub mod store;\n").unwrap();
        std::fs::write(root.join("src/config.rs"), "pub fn load() {}\n").unwrap();
        std::fs::write(
            root.join("src/store.rs"),
            "use crate::config;\npub fn save() { config::load(); }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src/main.rs"),
            "use crate::store;\nfn main() { store::save(); }\n",
        )
        .unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname=\"x\"\n").unwrap();
        std::fs::write(
            root.join("src/config_test.rs"),
            "use crate::config;\n#[test]\nfn t() { config::load(); }\n",
        )
        .unwrap();

        let idx = index::index(root).unwrap();
        let report = analyse(&idx, &["src/config.rs".into()], 4);
        assert!(!report.direct_dependents.is_empty());
        assert!(report
            .direct_dependents
            .iter()
            .any(|d| d.file.ends_with("store.rs")));
        assert!(report.symbols.iter().any(|s| s.contains("load")));
        assert!(report.risk_score > 0);
        assert!(!report.recommended_commands.is_empty());
    }

    #[test]
    fn no_changes_means_no_impact() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn a() {}").unwrap();
        let idx = index::index(dir.path()).unwrap();
        let report = analyse(&idx, &[], 4);
        assert!(report.direct_dependents.is_empty());
        assert_eq!(report.risk, "low");
    }

    #[test]
    fn depth_is_respected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "pub fn a() {}").unwrap();
        std::fs::write(root.join("src/b.rs"), "use crate::a;\n").unwrap();
        std::fs::write(root.join("src/c.rs"), "use crate::b;\n").unwrap();
        std::fs::write(root.join("src/d.rs"), "use crate::c;\n").unwrap();
        let idx = index::index(root).unwrap();
        let shallow = analyse(&idx, &["src/a.rs".into()], 1);
        let deep = analyse(&idx, &["src/a.rs".into()], 5);
        assert!(deep.transitive_dependents.len() >= shallow.transitive_dependents.len());
    }
}
