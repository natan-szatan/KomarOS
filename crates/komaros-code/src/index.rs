use std::path::{Path, PathBuf};

use komaros_core::error::{KomarError, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};

const MAX_FILES: usize = 20_000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    ".next",
    "vendor",
    "__pycache__",
    ".venv",
    "venv",
    ".idea",
    ".vscode",
    "coverage",
    ".komaros",
    "_audit",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceFile {
    pub path: String,
    pub language: String,
    pub lines: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportEdge {
    pub from: String,
    pub module: String,
    pub line: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoStats {
    pub files: usize,
    pub lines: usize,
    pub bytes: u64,
    pub languages: Vec<(String, usize)>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoIndex {
    pub root: String,
    pub scanned_at: String,
    pub files: Vec<SourceFile>,
    pub symbols: Vec<Symbol>,
    pub imports: Vec<ImportEdge>,
    pub stats: RepoStats,
}

impl RepoIndex {
    pub fn search_symbols(&self, query: &str, limit: usize) -> Vec<Symbol> {
        let q = query.to_ascii_lowercase();
        let mut hits: Vec<&Symbol> = self
            .symbols
            .iter()
            .filter(|s| {
                s.name.to_ascii_lowercase().contains(&q) || s.file.to_ascii_lowercase().contains(&q)
            })
            .collect();
        hits.sort_by_key(|s| (s.file.clone(), s.line));
        hits.into_iter().take(limit).cloned().collect()
    }

    pub fn files_in(&self, prefix: &str) -> Vec<&SourceFile> {
        self.files
            .iter()
            .filter(|f| f.path.starts_with(prefix))
            .collect()
    }
}

pub fn language_of(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "tsx" => "typescript",
        "jsx" => "javascript",
        "go" => "go",
        "c" => "c",
        "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" => "cpp",
        "asm" | "s" | "inc" => "asm",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "sh" | "bash" => "shell",
        "ps1" => "powershell",
        "html" | "htm" => "html",
        "css" => "css",
        "md" | "markdown" => "markdown",
        "toml" => "toml",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "sql" => "sql",
        _ => "other",
    }
}

pub fn is_source(language: &str) -> bool {
    matches!(
        language,
        "rust"
            | "python"
            | "javascript"
            | "typescript"
            | "go"
            | "c"
            | "cpp"
            | "asm"
            | "java"
            | "kotlin"
            | "csharp"
            | "ruby"
            | "php"
            | "shell"
            | "powershell"
    )
}

/// Walk a repository and extract files, symbols and imports. `max_depth`
/// counting starts at 1 for the root.
pub fn index(root: &Path) -> Result<RepoIndex> {
    let root = std::fs::canonicalize(root)
        .map_err(|e| KomarError::BadRequest(format!("cannot open {}: {e}", root.display())))?;
    if !root.is_dir() {
        return Err(KomarError::BadRequest(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    let mut files = vec![];
    let mut symbols = vec![];
    let mut imports = vec![];
    let mut stats = RepoStats::default();
    let mut language_counts: std::collections::BTreeMap<String, usize> = Default::default();

    for entry in walkdir::WalkDir::new(&root)
        .max_depth(24)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && SKIP_DIRS.contains(&name.as_ref()))
        })
        .filter_map(|e| e.ok())
    {
        if files.len() >= MAX_FILES {
            stats.truncated = true;
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with(".git/") {
            continue;
        }
        let language = language_of(&rel);
        if !is_source(language) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };
        let lines = content.lines().count();
        stats.files += 1;
        stats.lines += lines;
        stats.bytes += meta.len();
        *language_counts.entry(language.to_string()).or_default() += 1;
        for sym in extract_symbols(&content, language, &rel) {
            symbols.push(sym);
        }
        for imp in extract_imports(&content, language, &rel) {
            imports.push(imp);
        }
        files.push(SourceFile {
            path: rel,
            language: language.to_string(),
            lines,
            bytes: meta.len(),
        });
    }

    stats.languages = language_counts.into_iter().collect();
    stats.languages.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(RepoIndex {
        root: root.display().to_string(),
        scanned_at: chrono::Utc::now().to_rfc3339(),
        files,
        symbols,
        imports,
        stats,
    })
}

pub fn extract_symbols(content: &str, language: &str, file: &str) -> Vec<Symbol> {
    let patterns: &[(&str, &str)] = match language {
        "rust" => &[
            (
                r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)",
                "function",
            ),
            (
                r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Za-z_][A-Za-z0-9_]*)",
                "struct",
            ),
            (
                r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+([A-Za-z_][A-Za-z0-9_]*)",
                "enum",
            ),
            (
                r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?trait\s+([A-Za-z_][A-Za-z0-9_]*)",
                "trait",
            ),
            (
                r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)",
                "module",
            ),
        ],
        "python" => &[
            (
                r"(?m)^\s*(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)",
                "function",
            ),
            (r"(?m)^\s*class\s+([A-Za-z_][A-Za-z0-9_]*)", "class"),
        ],
        "javascript" | "typescript" => &[
            (
                r"(?m)^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s+([A-Za-z_$][A-Za-z0-9_$]*)",
                "function",
            ),
            (
                r"(?m)^\s*(?:export\s+)?(?:default\s+)?class\s+([A-Za-z_$][A-Za-z0-9_$]*)",
                "class",
            ),
            (
                r"(?m)^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*=",
                "binding",
            ),
            (
                r"(?m)^\s*(?:export\s+)?interface\s+([A-Za-z_$][A-Za-z0-9_$]*)",
                "interface",
            ),
        ],
        "go" => &[
            (
                r"(?m)^\s*func\s+(?:\([^)]*\)\s*)?([A-Za-z_][A-Za-z0-9_]*)",
                "function",
            ),
            (r"(?m)^\s*type\s+([A-Za-z_][A-Za-z0-9_]*)", "type"),
        ],
        "c" | "cpp" | "java" | "kotlin" | "csharp" => &[
            (
                r"(?m)^\s*(?:public\s+|private\s+|protected\s+|static\s+|final\s+|virtual\s+|inline\s+)*[A-Za-z_][A-Za-z0-9_:<>,\* &]*\s+([A-Za-z_][A-Za-z0-9_]*)\s*\([^;]*\)\s*\{",
                "function",
            ),
            (
                r"(?m)^\s*(?:class|interface|struct|enum)\s+([A-Za-z_][A-Za-z0-9_]*)",
                "type",
            ),
            (r"(?m)^([A-Za-z_][A-Za-z0-9_]*)\s*:", "label"),
        ],
        "shell" | "powershell" => &[(
            r"(?m)^\s*(?:function\s+)?([A-Za-z_][A-Za-z0-9_-]*)\s*\(\)\s*\{",
            "function",
        )],
        "asm" => &[(r"(?m)^([A-Za-z_.][A-Za-z0-9_.]*):", "label")],
        _ => &[],
    };
    let mut out = vec![];
    for (pattern, kind) in patterns {
        let Ok(re) = Regex::new(pattern) else {
            continue;
        };
        for cap in re.captures_iter(content) {
            let Some(name) = cap.get(1) else { continue };
            let line = content[..name.start()]
                .bytes()
                .filter(|b| *b == b'\n')
                .count()
                + 1;
            out.push(Symbol {
                name: name.as_str().to_string(),
                kind: kind.to_string(),
                file: file.to_string(),
                line,
            });
        }
    }
    out.truncate(500);
    out.sort_by_key(|s| s.line);
    out
}

pub fn extract_imports(content: &str, language: &str, file: &str) -> Vec<ImportEdge> {
    let patterns: &[&str] = match language {
        "rust" => &[
            r"(?m)^\s*use\s+([A-Za-z_][A-Za-z0-9_:]*)",
            r"(?m)^\s*mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;",
        ],
        "python" => &[
            r"(?m)^\s*from\s+([A-Za-z_][A-Za-z0-9_.]*)\s+import",
            r"(?m)^\s*import\s+([A-Za-z_][A-Za-z0-9_.]*)",
        ],
        "javascript" | "typescript" => &[
            r#"(?m)from\s+['"]([^'"]+)['"]"#,
            r#"(?m)require\(\s*['"]([^'"]+)['"]\s*\)"#,
        ],
        "go" => &[r#"(?m)^\s*(?:import\s+)?(?:[A-Za-z_.]+\s+)?"([^"]+)"\s*$"#],
        "c" | "cpp" => &[r#"(?m)^\s*#include\s*[<"]([^>"]+)[>"]"#],
        "java" | "kotlin" | "csharp" => &[r"(?m)^\s*import\s+([A-Za-z_][A-Za-z0-9_.]*)"],
        _ => &[],
    };
    let mut out = vec![];
    for pattern in patterns {
        let Ok(re) = Regex::new(pattern) else {
            continue;
        };
        for cap in re.captures_iter(content) {
            let Some(module) = cap.get(1) else { continue };
            let line = content[..module.start()]
                .bytes()
                .filter(|b| *b == b'\n')
                .count()
                + 1;
            out.push(ImportEdge {
                from: file.to_string(),
                module: module.as_str().to_string(),
                line,
            });
        }
    }
    out.truncate(400);
    out
}

/// Resolve an import string to an indexed file, when possible.
pub fn resolve_import(module: &str, files: &[SourceFile]) -> Option<String> {
    let module = module.trim();
    if module.starts_with('.') || module.starts_with('/') {
        // Relative imports (JS/Python): suffix match on the cleaned path.
        let cleaned = module.trim_start_matches("./").replace("..", "");
        let cleaned = cleaned.trim_start_matches('/').replace('.', "/");
        return files
            .iter()
            .find(|f| {
                let stem = f.path.trim_end_matches(|c| c != '.');
                stem.ends_with(&cleaned) || f.path.replace('.', "/").contains(&cleaned)
            })
            .map(|f| f.path.clone());
    }
    let cleaned = module
        .trim_start_matches("crate::")
        .trim_start_matches("self::")
        .trim_start_matches("super::");
    let pathish = cleaned.replace("::", "/").replace('.', "/");
    for file in files {
        let no_ext = file
            .path
            .trim_end_matches(".rs")
            .trim_end_matches(".py")
            .trim_end_matches(".ts")
            .trim_end_matches(".js");
        if no_ext == pathish
            || no_ext.ends_with(&format!("/{pathish}"))
            || no_ext.ends_with(&format!("{pathish}/mod"))
            || no_ext.ends_with(&format!("/{pathish}/mod"))
        {
            return Some(file.path.clone());
        }
    }
    // Fall back to the first module segment, which usually names a crate or a
    // top-level module directory.
    let first = pathish.split('/').next().unwrap_or("");
    if first.is_empty() {
        return None;
    }
    files
        .iter()
        .find(|f| {
            let components: Vec<&str> = f.path.split('/').collect();
            let stem = std::path::Path::new(&f.path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            components.contains(&first) && (stem == first || stem == "lib" || stem == "main")
        })
        .map(|f| f.path.clone())
}

/// Group identifier used by the architecture map: the first two meaningful
/// directories, or `root`.
pub fn group_of(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [single] => {
            let _ = single;
            "root".to_string()
        }
        ["crates", name, ..] => format!("crate:{name}"),
        [first, second, ..] if parts.len() >= 3 => format!("{first}/{second}"),
        [first, ..] => format!("{first}"),
        _ => "root".to_string(),
    }
}

/// Read a file from the repository, refusing escapes.
pub fn read_file(
    root: &Path,
    relative: &str,
    start_line: usize,
    max_lines: usize,
) -> Result<String> {
    let root = std::fs::canonicalize(root)?;
    let safe = komaros_core::paths::safe_join(&root, relative)?;
    let canonical = std::fs::canonicalize(&safe)
        .map_err(|e| KomarError::NotFound(format!("{}: {e}", safe.display())))?;
    if !canonical.starts_with(&root) {
        return Err(KomarError::PermissionDenied(
            "file is outside the project root".into(),
        ));
    }
    let content = std::fs::read_to_string(&canonical)?;
    if start_line == 0 && max_lines == 0 {
        return Ok(content);
    }
    let start = start_line.saturating_sub(1);
    let take = if max_lines == 0 {
        400
    } else {
        max_lines.min(4000)
    };
    Ok(content
        .lines()
        .skip(start)
        .take(take)
        .enumerate()
        .map(|(i, line)| format!("{:>5}  {}", start + i + 1, line))
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn file_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let root = std::fs::canonicalize(root)?;
    let path = komaros_core::paths::safe_join(&root, relative)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("crates/app/src")).unwrap();
        std::fs::create_dir_all(root.join("crates/lib/src")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/junk")).unwrap();
        std::fs::write(
            root.join("crates/app/src/main.rs"),
            "use app::run;\nfn main() { run(); }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/lib/src/lib.rs"),
            "use komaros_core::Result;\npub fn helper() -> Result<()> { Ok(()) }\n\
             pub struct Thing { x: u8 }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/lib/Cargo.toml"),
            "[package]\nname=\"lib\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("script.py"),
            "import os\n\ndef greet():\n    pass\n",
        )
        .unwrap();
        std::fs::write(root.join("node_modules/junk/x.js"), "function noise() {}").unwrap();
        std::fs::write(root.join("README.md"), "# docs").unwrap();
        dir
    }

    #[test]
    fn indexes_sources_and_skips_vendor_dirs() {
        let dir = fixture();
        let idx = index(dir.path()).unwrap();
        let paths: Vec<&str> = idx.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"crates/app/src/main.rs"));
        assert!(paths.contains(&"script.py"));
        assert!(!paths.iter().any(|p| p.contains("node_modules")));
        assert!(!paths.contains(&"README.md"));
        assert!(idx.stats.files >= 3);
        assert!(idx
            .symbols
            .iter()
            .any(|s| s.name == "greet" && s.kind == "function"));
        assert!(idx.symbols.iter().any(|s| s.name == "helper"));
        assert!(idx.imports.iter().any(|i| i.module.starts_with("app")));
    }

    #[test]
    fn symbol_search_and_read() {
        let dir = fixture();
        let idx = index(dir.path()).unwrap();
        let hits = idx.search_symbols("greet", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file, "script.py");
        let text = read_file(dir.path(), "script.py", 1, 10).unwrap();
        assert!(text.contains("def greet"));
    }

    #[test]
    fn read_file_blocks_traversal() {
        let dir = fixture();
        assert!(read_file(dir.path(), "../../etc/passwd", 0, 0).is_err());
        assert!(read_file(dir.path(), "/etc/passwd", 0, 0).is_err());
    }

    #[test]
    fn grouping_is_stable() {
        assert_eq!(group_of("crates/komaros-ai/src/lib.rs"), "crate:komaros-ai");
        assert_eq!(group_of("src/api/routes.rs"), "src/api");
        assert_eq!(group_of("README.md"), "root");
        assert_eq!(group_of("src/main.rs"), "src");
    }

    #[test]
    fn import_resolution_finds_files() {
        let files = vec![SourceFile {
            path: "crates/lib/src/lib.rs".into(),
            language: "rust".into(),
            lines: 1,
            bytes: 1,
        }];
        assert_eq!(
            resolve_import("lib::thing", &files).as_deref(),
            Some("crates/lib/src/lib.rs")
        );
    }

    #[test]
    fn languages_are_recognised() {
        assert_eq!(language_of("a/b.rs"), "rust");
        assert_eq!(language_of("web/app.ts"), "typescript");
        assert_eq!(language_of("x.asm"), "asm");
        assert!(!is_source("markdown"));
    }
}
