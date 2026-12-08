use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use komaros_core::error::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::index::{group_of, resolve_import, RepoIndex};

/// Four-lane architecture map. The structure follows the RepoMap ontology
/// (triggers / services / stores / external) so the output can be read by the
/// same kind of viewer, while `project.source` honestly says who produced it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchMap {
    pub version: String,
    pub project: Project,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub description: String,
    pub scanned_at: String,
    pub source: String,
    pub repo_stats: serde_json::Value,
    pub root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub lane: String,
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub children: Vec<Child>,
    #[serde(default)]
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Child {
    pub label: String,
    #[serde(default)]
    pub sub: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
    pub provenance: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub flow: String,
    #[serde(default)]
    pub freq: String,
    #[serde(default)]
    pub weight: u64,
}

impl ArchMap {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn lane_counts(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for n in &self.nodes {
            *out.entry(n.lane.clone()).or_insert(0) += 1;
        }
        out
    }
}

const DOC_DOMAINS: &[&str] = &[
    "github.com",
    "docs.rs",
    "crates.io",
    "npmjs.com",
    "wikipedia.org",
    "stackoverflow.com",
    "example.com",
    "iana.org",
    "w3.org",
    "schema.org",
    "json-schema.org",
    "arxiv.org",
];

pub fn build(root: &Path, index: &RepoIndex) -> Result<ArchMap> {
    let root = std::fs::canonicalize(root)?;
    let project_name = root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".into());
    let description = read_description(&root);

    let file_contents: BTreeMap<String, String> = index
        .files
        .iter()
        .filter_map(|f| {
            let path = root.join(&f.path);
            std::fs::read_to_string(path)
                .ok()
                .map(|c| (f.path.clone(), c))
        })
        .collect();

    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &index.files {
        groups
            .entry(group_of(&file.path))
            .or_default()
            .push(file.path.clone());
    }

    // Keep the map legible: cap groups, merge the tail into one service node.
    let mut ordered: Vec<(String, Vec<String>)> = groups.into_iter().collect();
    ordered.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    let mut warnings = vec![];
    let overflow = if ordered.len() > 56 {
        let tail = ordered.split_off(56);
        warnings.push(format!(
            "{} small modules were merged into 'other-modules' to stay under the 60-node limit",
            tail.len()
        ));
        Some(tail)
    } else {
        None
    };

    let mut nodes: Vec<Node> = vec![];
    let mut used_ids: BTreeSet<String> = BTreeSet::new();
    let mut group_to_node: BTreeMap<String, String> = BTreeMap::new();

    for (group, files) in &ordered {
        let mut id = sanitize_id(group);
        let mut suffix = 1;
        while used_ids.contains(&id) {
            suffix += 1;
            id = format!("{}-{suffix}", sanitize_id(group));
        }
        used_ids.insert(id.clone());
        let lane = classify(group, files, &file_contents);
        let kind = kind_for(&lane, files, &file_contents);
        let mut symbols: Vec<Child> = index
            .symbols
            .iter()
            .filter(|s| files.contains(&s.file))
            .take(10)
            .map(|s| Child {
                label: s.name.clone(),
                sub: format!("{} Â· {}", s.kind, s.file),
            })
            .collect();
        symbols.dedup_by(|a, b| a.label == b.label);
        let node = Node {
            id: id.clone(),
            label: group_label(group),
            lane: lane.clone(),
            kind,
            description: describe_group(group, files, &file_contents),
            files: files.iter().take(8).cloned().collect(),
            sub: format!("{} files", files.len()),
            children: symbols,
            members: files.clone(),
        };
        group_to_node.insert(group.clone(), id.clone());
        nodes.push(node);
    }

    if let Some(tail) = overflow {
        let files: Vec<String> = tail.iter().flat_map(|(_, f)| f.clone()).collect();
        for (group, _) in &tail {
            group_to_node.insert(group.clone(), "other-modules".into());
        }
        nodes.push(Node {
            id: "other-modules".into(),
            label: "Other modules".into(),
            lane: "service".into(),
            kind: "service".into(),
            description: format!("{} small directories merged for legibility", tail.len()),
            files: files.iter().take(8).cloned().collect(),
            sub: format!("{} files", files.len()),
            children: vec![],
            members: files,
        });
    }

    // ---------------------------------------------------------------- edges
    let mut edge_map: BTreeMap<(String, String), Edge> = BTreeMap::new();
    let files_vec = index.files.clone();
    for imp in &index.imports {
        let Some(target_file) = resolve_import(&imp.module, &files_vec) else {
            continue;
        };
        let from_group = group_of(&imp.from);
        let to_group = group_of(&target_file);
        if from_group == to_group {
            continue;
        }
        let (Some(from), Some(to)) = (group_to_node.get(&from_group), group_to_node.get(&to_group))
        else {
            continue;
        };
        let key = (from.clone(), to.clone());
        let entry = edge_map.entry(key).or_insert_with(|| Edge {
            from: from.clone(),
            to: to.clone(),
            label: "imports".into(),
            provenance: "extracted".into(),
            evidence: format!("{}:{}", imp.from, imp.line),
            flow: format!("{} â†’ {}", imp.module, short_mod(&target_file)),
            freq: "build-time".into(),
            weight: 0,
        });
        entry.weight += 1;
    }

    // Workspace/runtime dependencies declared in Cargo.toml are also extracted
    // evidence, independent of source imports.
    for (from_group, to_group, evidence) in cargo_dependencies(&root, &nodes) {
        let (Some(from), Some(to)) = (group_to_node.get(&from_group), group_to_node.get(&to_group))
        else {
            continue;
        };
        let key = (from.clone(), to.clone());
        let entry = edge_map.entry(key).or_insert_with(|| Edge {
            from: from.clone(),
            to: to.clone(),
            label: "depends on".into(),
            provenance: "extracted".into(),
            evidence: evidence.clone(),
            flow: "compiled Rust crate dependency".into(),
            freq: "build-time".into(),
            weight: 0,
        });
        entry.weight = entry.weight.max(1);
    }

    // External endpoints that the code actually talks to.
    let mut domain_counts: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let url_re = Regex::new(r#"https?://([a-zA-Z0-9][a-zA-Z0-9.-]*\.[a-zA-Z]{2,})"#).unwrap();
    for (file, content) in &file_contents {
        for cap in url_re.captures_iter(content) {
            let mut domain = cap[1].to_ascii_lowercase();
            if DOC_DOMAINS
                .iter()
                .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
            {
                continue;
            }
            if domain == "127.0.0.1" || domain == "localhost" || domain == "0.0.0.0" {
                domain = "local-endpoints".into();
            }
            let line = content[..cap.get(0).unwrap().start()]
                .bytes()
                .filter(|b| *b == b'\n')
                .count()
                + 1;
            let entry = domain_counts
                .entry(domain.clone())
                .or_insert((0, format!("{file}:{line}")));
            entry.0 += 1;
        }
    }
    let mut domains: Vec<(String, usize, String)> = domain_counts
        .into_iter()
        .map(|(d, (count, evidence))| (d, count, evidence))
        .collect();
    domains.sort_by(|a, b| b.1.cmp(&a.1));
    domains.truncate(8);

    for (domain, count, evidence) in domains {
        let id = format!("ext-{}", sanitize_id(&domain));
        nodes.push(Node {
            id: id.clone(),
            label: domain.clone(),
            lane: "external".into(),
            kind: if domain == "local-endpoints" {
                "local_service".into()
            } else {
                "http_api".into()
            },
            description: format!("referenced {count} times from the code"),
            files: vec![],
            sub: domain.clone(),
            children: vec![],
            members: vec![],
        });
        let from_group = group_of(&evidence.split(':').next().unwrap_or(""));
        if let Some(from) = group_to_node.get(&from_group) {
            edge_map.insert(
                (from.clone(), id.clone()),
                Edge {
                    from: from.clone(),
                    to: id,
                    label: "http".into(),
                    provenance: "extracted".into(),
                    evidence,
                    flow: format!("HTTP call to {domain}"),
                    freq: "on-demand".into(),
                    weight: count as u64,
                },
            );
        }
    }

    let mut edges: Vec<Edge> = edge_map.into_values().collect();
    edges.sort_by(|a, b| a.from.cmp(&b.from).then(a.to.cmp(&b.to)));

    // Flag cycles explicitly instead of hiding them.
    let pairs: BTreeSet<(String, String)> = edges
        .iter()
        .map(|e| (e.from.clone(), e.to.clone()))
        .collect();
    for edge in &mut edges {
        if pairs.contains(&(edge.to.clone(), edge.from.clone())) && edge.from < edge.to {
            edge.flow = format!("{} (circular dependency)", edge.flow);
        }
    }
    if edges.iter().any(|e| e.flow.contains("circular")) {
        warnings.push("circular dependencies were detected; inspect them rather than assuming they are harmless".into());
    }

    Ok(ArchMap {
        version: "0.1".into(),
        project: Project {
            name: project_name,
            description,
            scanned_at: index.scanned_at.clone(),
            source: "komaros-indexer".into(),
            repo_stats: serde_json::json!({
                "files": index.stats.files,
                "lines": index.stats.lines,
                "bytes": index.stats.bytes,
                "languages": index.stats.languages,
            }),
            root: root.display().to_string(),
        },
        nodes,
        edges,
        warnings,
    })
}

fn read_description(root: &Path) -> String {
    for name in ["README.md", "README", "README.txt"] {
        if let Ok(text) = std::fs::read_to_string(root.join(name)) {
            for line in text.lines().skip(1) {
                let line = line.trim();
                if line.is_empty()
                    || line.starts_with('#')
                    || line.starts_with('[')
                    || line.starts_with('<')
                    || line.starts_with('!')
                {
                    continue;
                }
                return line.chars().take(200).collect();
            }
        }
    }
    String::new()
}

fn classify(group: &str, files: &[String], contents: &BTreeMap<String, String>) -> String {
    let lower = group.to_ascii_lowercase();
    let joined: String = files
        .iter()
        .filter_map(|f| contents.get(f))
        .map(|c| c.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let store_signals = [
        "rusqlite",
        "sqlx",
        "CREATE TABLE",
        "postgres",
        "sqlite",
        "redis",
        "mongodb",
        "migrations",
    ];
    let trigger_signals = [
        "Router::new",
        ".route(",
        "#[tokio::main]",
        "fn main(",
        "listen(",
        "axum::serve",
        "@app.get",
        "@app.post",
        "app.get(",
        "app.post(",
        "func main(",
        "Commander",
        "clap::",
    ];
    if lower.contains("store")
        || lower.contains("database")
        || lower.contains("migration")
        || lower.contains("persistence")
        || lower.contains("db")
    {
        return "store".into();
    }
    if store_signals.iter().any(|s| joined.contains(s))
        && lower.contains("model")
        && !lower.contains("modelmanager")
    {
        return "store".into();
    }
    if lower.contains("cli")
        || lower.contains("bin")
        || lower.contains("routes")
        || lower.contains("handlers")
        || lower.contains("server")
        || lower.contains("api")
    {
        return "trigger".into();
    }
    if trigger_signals.iter().any(|s| joined.contains(s)) {
        return "trigger".into();
    }
    "service".into()
}

fn kind_for(lane: &str, files: &[String], contents: &BTreeMap<String, String>) -> String {
    match lane {
        "store" => {
            if files.iter().any(|f| f.ends_with(".sql")) {
                "sql".into()
            } else {
                "database".into()
            }
        }
        "trigger" => {
            let joined: String = files
                .iter()
                .filter_map(|f| contents.get(f))
                .map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if joined.contains("Router::new")
                || joined.contains("axum::serve")
                || joined.contains(".route(")
            {
                "http_route".into()
            } else if joined.contains("fn main(") || joined.contains("clap::") {
                "cli".into()
            } else {
                "entrypoint".into()
            }
        }
        "external" => "http_api".into(),
        _ => "service".into(),
    }
}

fn describe_group(group: &str, files: &[String], contents: &BTreeMap<String, String>) -> String {
    let lines: usize = files
        .iter()
        .filter_map(|f| contents.get(f))
        .map(|c| c.lines().count())
        .sum();
    format!("{group}: {} files, {lines} lines", files.len())
}

fn group_label(group: &str) -> String {
    match group.strip_prefix("crate:") {
        Some(name) => name.to_string(),
        None => group.rsplit('/').next().unwrap_or(group).to_string(),
    }
}

fn short_mod(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// Convert a group name into the `^[a-z0-9_-]+$` id shape.
pub fn sanitize_id(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == '/' || ch == ':' || ch == '.' || ch == ' ' {
            out.push('-');
        }
    }
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "node".into()
    } else {
        trimmed
    }
}

fn cargo_dependencies(root: &Path, nodes: &[Node]) -> Vec<(String, String, String)> {
    let mut out = vec![];
    let crate_names: Vec<(String, String)> = nodes
        .iter()
        .filter_map(|n| {
            n.id.strip_prefix("crate:")
                .map(|c| (c.to_string(), n.id.clone()))
        })
        .collect();
    if crate_names.is_empty() {
        return out;
    }
    let dep_re = Regex::new(r"(?m)^\s*([A-Za-z0-9_-]+)\s*=\s*").unwrap();
    for (crate_name, node_id) in &crate_names {
        let manifest = root.join("crates").join(crate_name).join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let mut section = String::new();
        for (line_no, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                section = trimmed.to_string();
                continue;
            }
            if !section.contains("dependencies") {
                continue;
            }
            if let Some(cap) = dep_re.captures(line) {
                let dep = cap[1].to_string();
                if let Some((_, target)) = crate_names.iter().find(|(n, _)| *n == dep) {
                    out.push((
                        node_id.clone(),
                        target.clone(),
                        format!("crates/{crate_name}/Cargo.toml:{}", line_no + 1),
                    ));
                }
            }
        }
    }
    out
}

/// Structural validation: dangling edges, duplicate ids, lane values, limits.
pub fn validate(map: &ArchMap) -> Vec<String> {
    let mut issues = vec![];
    if map.nodes.is_empty() {
        issues.push("map has no nodes".to_string());
    }
    if map.nodes.len() > 60 {
        issues.push(format!(
            "{} nodes exceeds the 60-node limit",
            map.nodes.len()
        ));
    }
    let mut ids = BTreeSet::new();
    for node in &map.nodes {
        if !ids.insert(node.id.clone()) {
            issues.push(format!("duplicate node id {}", node.id));
        }
        if !matches!(
            node.lane.as_str(),
            "trigger" | "service" | "store" | "external"
        ) {
            issues.push(format!("node {} has unknown lane {}", node.id, node.lane));
        }
        if node.id != sanitize_id(&node.id) {
            issues.push(format!("node id {} is not URL-safe", node.id));
        }
    }
    for edge in &map.edges {
        if !ids.contains(&edge.from) || !ids.contains(&edge.to) {
            issues.push(format!(
                "edge {} â†’ {} references a missing node",
                edge.from, edge.to
            ));
        }
        if !matches!(
            edge.provenance.as_str(),
            "extracted" | "inferred" | "ambiguous"
        ) {
            issues.push(format!(
                "edge {} â†’ {} has invalid provenance",
                edge.from, edge.to
            ));
        }
        if edge.provenance == "extracted" && edge.evidence.is_empty() {
            issues.push(format!(
                "extracted edge {} â†’ {} has no evidence",
                edge.from, edge.to
            ));
        }
    }
    issues
}

/// Persist `repomap.json` and a self-contained viewer under `.komaros/`.
pub fn write(root: &Path, map: &ArchMap) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = root.join(".komaros");
    std::fs::create_dir_all(&dir)?;
    let json_path = dir.join("repomap.json");
    std::fs::write(&json_path, serde_json::to_vec_pretty(map)?)?;
    let html_path = dir.join("repomap.html");
    std::fs::write(&html_path, render_html(map)?)?;
    Ok((json_path, html_path))
}

pub fn render_html(map: &ArchMap) -> Result<String> {
    let json = serde_json::to_string(map)?.replace("</", "<\\/");
    let title = format!("{} Â· RepoMap", map.project.name);
    Ok(VIEWER_TEMPLATE
        .replace("__TITLE__", &html_escape(&title))
        .replace("__DATA__", &json))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Single-file viewer: no dependencies, pan/zoom, lane filter, search, detail.
const VIEWER_TEMPLATE: &str = r#####"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>__TITLE__</title>
<style>
:root{--bg:#0b0f12;--panel:#12181d;--line:#233039;--text:#e6edf3;--dim:#8b9aa6;--mint:#5ad1a5;--blue:#7aa2ff;--amber:#f5b971;--red:#ef7a85}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:14px/1.5 system-ui,Segoe UI,sans-serif}
header{display:flex;gap:12px;align-items:center;padding:10px 16px;border-bottom:1px solid var(--line);flex-wrap:wrap}
h1{font-size:15px;margin:0;font-weight:600;letter-spacing:.02em}
input,button,select{background:#0f151a;color:var(--text);border:1px solid var(--line);border-radius:6px;padding:6px 9px;font:inherit}
button{cursor:pointer}button:hover{border-color:var(--mint)}
main{display:grid;grid-template-columns:1fr 320px;height:calc(100vh - 54px)}
#stage{position:relative;overflow:hidden}
svg{width:100%;height:100%;display:block;cursor:grab}
.node rect{fill:var(--panel);stroke:var(--line);stroke-width:1.2;rx:8}
.node.trigger rect{stroke:var(--amber)}.node.store rect{stroke:var(--blue)}.node.external rect{stroke:var(--dim)}
.node text{fill:var(--text);font-size:12px;pointer-events:none}
.node .sub{fill:var(--dim);font-size:10px}
.node.dim{opacity:.2}.edge{fill:none;stroke-width:1.2;opacity:.65}
.edge.extracted{stroke:var(--mint)}.edge.inferred{stroke:var(--blue);stroke-dasharray:6 4}
.edge.ambiguous{stroke:var(--red);stroke-dasharray:2 5}
aside{border-left:1px solid var(--line);padding:14px;overflow:auto;background:#0e1418}
aside h2{font-size:13px;text-transform:uppercase;letter-spacing:.08em;color:var(--dim);margin:0 0 8px}
.badge{display:inline-block;border:1px solid var(--line);border-radius:999px;padding:1px 8px;font-size:11px;margin:0 4px 4px 0;color:var(--dim)}
.file{font-family:ui-monospace,Consolas,monospace;font-size:11px;color:var(--dim);word-break:break-all}
.notice{border:1px solid #3a2d1f;background:#1a1410;color:var(--amber);padding:8px;border-radius:6px;font-size:12px;margin-bottom:10px}
#legend{position:absolute;left:12px;bottom:10px;font-size:11px;color:var(--dim)}
</style></head>
<body>
<header>
  <h1>__TITLE__</h1>
  <input id="q" placeholder="search nodes or symbolsâ€¦" size="30">
  <label><input type="checkbox" id="trig" checked> triggers</label>
  <label><input type="checkbox" id="serv" checked> services</label>
  <label><input type="checkbox" id="store" checked> stores</label>
  <label><input type="checkbox" id="ext" checked> external</label>
  <button id="fit">fit</button>
  <span id="meta" class="badge"></span>
</header>
<main><div id="stage"><svg id="map"></svg><div id="legend">solid = extracted Â· dashed = inferred Â· dotted = ambiguous</div></div>
<aside><h2>Details</h2><div id="detail">Select a node.</div></aside></main>
<script>
const DATA = __DATA__;
const lanes = ["trigger","service","store","external"];
const svg = document.getElementById("map");
const detail = document.getElementById("detail");
const svgNS = "http://www.w3.org/2000/svg";
let view = {x:0,y:0,w:1,h:1};
const nodes = DATA.nodes;
const byId = new Map(nodes.map(n=>[n.id,n]));
const width = Math.max(900, lanes.length*260);
const laneX = new Map(lanes.map((l,i)=>[l, 40 + i*((width-80)/(lanes.length-1))]));
const laneNodes = new Map(lanes.map(l=>[l, nodes.filter(n=>n.lane===l)]));
const maxPerLane = Math.max(1,...[...laneNodes.values()].map(a=>a.length));
const height = Math.max(560, maxPerLane*74 + 120);
const pos = new Map();
for (const lane of lanes){
  laneNodes.get(lane).forEach((n,i)=>{ pos.set(n.id,{x: laneX.get(lane), y: 70 + i*74}); });
}
svg.setAttribute("viewBox",`0 0 ${width} ${height}`);
const gEdges = document.createElementNS(svgNS,"g");
const gNodes = document.createElementNS(svgNS,"g");
svg.append(gEdges,gNodes);
const laneTitles = {trigger:"Triggers",service:"Services",store:"Stores",external:"External"};
for (const lane of lanes){
  const t = document.createElementNS(svgNS,"text");
  t.setAttribute("x", laneX.get(lane)); t.setAttribute("y", 34);
  t.setAttribute("fill","#8b9aa6"); t.setAttribute("font-size","11"); t.setAttribute("text-anchor","middle");
  t.textContent = laneTitles[lane].toUpperCase(); gNodes.append(t);
}
function nodeWidth(n){return 200}
const edgeEls = [];
for (const e of DATA.edges){
  const a = pos.get(e.from), b = pos.get(e.to);
  if(!a||!b) continue;
  const path = document.createElementNS(svgNS,"path");
  const x1 = a.x + (laneX.get(byId.get(e.from).lane) < laneX.get(byId.get(e.to).lane) ? 100 : -100);
  const x2 = b.x + (laneX.get(byId.get(e.from).lane) < laneX.get(byId.get(e.to).lane) ? -100 : 100);
  const mid = (x1+x2)/2;
  path.setAttribute("d",`M ${x1} ${a.y} C ${mid} ${a.y}, ${mid} ${b.y}, ${x2} ${b.y}`);
  path.setAttribute("class","edge "+e.provenance);
  path.setAttribute("stroke-width", String(1 + Math.min(3, Math.log2((e.weight||1)+1))));
  const title = document.createElementNS(svgNS,"title");
  title.textContent = `${e.from} â†’ ${e.to}\n${e.flow||""}\n${e.provenance}${e.evidence?" Â· "+e.evidence:""}`;
  path.append(title); gEdges.append(path); edgeEls.push({e,path});
}
const nodeEls = [];
for (const n of nodes){
  const p = pos.get(n.id);
  const g = document.createElementNS(svgNS,"g");
  g.setAttribute("class","node "+n.lane); g.setAttribute("transform",`translate(${p.x-100},${p.y-26})`);
  const r = document.createElementNS(svgNS,"rect");
  r.setAttribute("width","200"); r.setAttribute("height","52"); r.setAttribute("rx","8");
  const label = document.createElementNS(svgNS,"text");
  label.setAttribute("x","10"); label.setAttribute("y","21"); label.textContent = n.label.slice(0,26);
  const sub = document.createElementNS(svgNS,"text");
  sub.setAttribute("x","10"); sub.setAttribute("y","38"); sub.setAttribute("class","sub");
  sub.textContent = (n.kind||"")+" Â· "+(n.sub||"");
  g.append(r,label,sub);
  g.addEventListener("click",()=>select(n));
  g.addEventListener("pointerdown",ev=>drag(ev,n,g));
  gNodes.append(g); nodeEls.push({n,g});
}
function select(n){
  const edges = DATA.edges.filter(e=>e.from===n.id||e.to===n.id);
  detail.innerHTML = "";
  const h = document.createElement("h3"); h.textContent = n.label; detail.append(h);
  const lane = document.createElement("span"); lane.className="badge"; lane.textContent=n.lane; detail.append(lane);
  const kind = document.createElement("span"); kind.className="badge"; kind.textContent=n.kind; detail.append(kind);
  const desc = document.createElement("p"); desc.textContent=n.description||""; detail.append(desc);
  if(n.children && n.children.length){
    const sh=document.createElement("h2"); sh.textContent="Contains"; detail.append(sh);
    for(const c of n.children){const d=document.createElement("div");d.className="file";d.textContent=c.label+" â€” "+(c.sub||"");detail.append(d);}
  }
  const sh2=document.createElement("h2"); sh2.textContent="Connections"; detail.append(sh2);
  for(const e of edges){
    const d=document.createElement("div"); d.className="file";
    d.textContent = `${e.from===n.id?"â†’":"â†"} ${e.from===n.id?e.to:e.from} Â· ${e.provenance}${e.evidence?" Â· "+e.evidence:""}`;
    detail.append(d);
  }
  if(n.files && n.files.length){
    const sh3=document.createElement("h2"); sh3.textContent="Files"; detail.append(sh3);
    for(const f of n.files){const d=document.createElement("div");d.className="file";d.textContent=f;detail.append(d);}
  }
}
let dragState=null;
function drag(ev,n,g){
  ev.preventDefault();
  const pt = svg.createSVGPoint(); pt.x=ev.clientX; pt.y=ev.clientY;
  const loc = pt.matrixTransform(svg.getScreenCTM().inverse());
  const start = pos.get(n.id);
  dragState={n,g,dx:loc.x-start.x,dy:loc.y-start.y};
  g.setPointerCapture(ev.pointerId);
}
svg.addEventListener("pointermove",ev=>{
  if(!dragState) return;
  const pt = svg.createSVGPoint(); pt.x=ev.clientX; pt.y=ev.clientY;
  const loc = pt.matrixTransform(svg.getScreenCTM().inverse());
  const p = pos.get(dragState.n.id); p.x = loc.x - dragState.dx; p.y = loc.y - dragState.dy;
  dragState.g.setAttribute("transform",`translate(${p.x-100},${p.y-26})`);
  redrawEdges();
});
svg.addEventListener("pointerup",()=>{dragState=null});
function redrawEdges(){
  for(const {e,path} of edgeEls){
    const a=pos.get(e.from), b=pos.get(e.to); if(!a||!b) continue;
    const x1 = a.x + (laneX.get(byId.get(e.from).lane) < laneX.get(byId.get(e.to).lane) ? 100 : -100);
    const x2 = b.x + (laneX.get(byId.get(e.from).lane) < laneX.get(byId.get(e.to).lane) ? -100 : 100);
    const mid=(x1+x2)/2;
    path.setAttribute("d",`M ${x1} ${a.y} C ${mid} ${a.y}, ${mid} ${b.y}, ${x2} ${b.y}`);
  }
}
let scale=1;
svg.addEventListener("wheel",ev=>{
  ev.preventDefault();
  const pt = svg.createSVGPoint(); pt.x=ev.clientX; pt.y=ev.clientY;
  const loc = pt.matrixTransform(svg.getScreenCTM().inverse());
  scale = Math.min(3, Math.max(0.4, scale * (ev.deltaY>0?0.92:1.08)));
  svg.setAttribute("viewBox", `${loc.x-loc.x/scale} ${loc.y-loc.y/scale} ${width/scale} ${height/scale}`);
},{passive:false});
document.getElementById("fit").addEventListener("click",()=>{svg.setAttribute("viewBox",`0 0 ${width} ${height}`);scale=1});
function applyFilter(){
  const q=document.getElementById("q").value.toLowerCase();
  const show={trigger:document.getElementById("trig").checked,service:document.getElementById("serv").checked,
              store:document.getElementById("store").checked,external:document.getElementById("ext").checked};
  const matching=new Set();
  for(const {n,g} of nodeEls){
    const hit = !q || n.label.toLowerCase().includes(q) || (n.children||[]).some(c=>c.label.toLowerCase().includes(q));
    const visible = show[n.lane] && hit;
    g.classList.toggle("dim",!visible);
    if(visible) matching.add(n.id);
  }
  for(const {e,path} of edgeEls){path.style.display = matching.has(e.from)&&matching.has(e.to)?"":"none";}
}
for(const id of ["q","trig","serv","store","ext"]){document.getElementById(id).addEventListener("input",applyFilter);}
document.getElementById("meta").textContent = `${DATA.nodes.length} nodes Â· ${DATA.edges.length} edges Â· ${DATA.project.scanned_at.slice(0,10)}`;
if(DATA.warnings && DATA.warnings.length){
  const w=document.createElement("div"); w.className="notice"; w.textContent=DATA.warnings.join(" Â· "); document.querySelector("main").prepend(w);
}
</script></body></html>
"#####;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("crates/api/src")).unwrap();
        std::fs::create_dir_all(root.join("crates/store/src")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=[\"crates/api\",\"crates/store\"]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/api/Cargo.toml"),
            "[package]\nname=\"api\"\n[dependencies]\nstore = { path = \"../store\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/api/src/main.rs"),
            "use store::save;\nuse axum::{Router, routing::get};\nfn main(){ let _ = Router::new().route(\"/x\", get(|| async {})); }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/store/src/lib.rs"),
            "use rusqlite::Connection;\npub fn save() { /* CREATE TABLE items */ }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/store/Cargo.toml"),
            "[package]\nname=\"store\"\n[dependencies]\nrusqlite=\"0.32\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("README.md"),
            "# demo\nA demo service that stores items in SQLite.\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn builds_lanes_and_extracted_edges() {
        let dir = repo();
        let idx = index::index(dir.path()).unwrap();
        let map = build(dir.path(), &idx).unwrap();
        assert!(validate(&map).is_empty(), "{:?}", validate(&map));
        let lanes = map.lane_counts();
        assert!(lanes.get("trigger").copied().unwrap_or(0) >= 1);
        assert!(lanes.get("store").copied().unwrap_or(0) >= 1);
        let api = map.nodes.iter().find(|n| n.id == "crate-api").unwrap();
        assert_eq!(api.lane, "trigger");
        let store = map.nodes.iter().find(|n| n.id == "crate-store").unwrap();
        assert_eq!(store.lane, "store");
        let edge = map
            .edges
            .iter()
            .find(|e| e.from == "crate-api" && e.to == "crate-store")
            .expect("api must depend on store");
        assert_eq!(edge.provenance, "extracted");
        assert!(!edge.evidence.is_empty());
        assert_eq!(map.project.source, "komaros-indexer");
    }

    #[test]
    fn viewer_is_self_contained_and_embeds_data() {
        let dir = repo();
        let idx = index::index(dir.path()).unwrap();
        let map = build(dir.path(), &idx).unwrap();
        let html = render_html(&map).unwrap();
        assert!(html.contains("<!doctype html>"));
        assert!(html.contains("crate-api"));
        assert!(!html.contains("__DATA__"));
        assert!(!html.contains("http://") || !html.contains("<script src"));
        let (json_path, html_path) = write(dir.path(), &map).unwrap();
        assert!(json_path.exists());
        assert!(html_path.exists());
    }

    #[test]
    fn ids_are_safe() {
        assert_eq!(sanitize_id("crate:komaros-ai"), "crate-komaros-ai");
        assert_eq!(sanitize_id("src/api"), "src-api");
        assert_eq!(sanitize_id("!!!"), "node");
    }

    #[test]
    fn validation_catches_dangling_edges() {
        let mut map = ArchMap {
            version: "0.1".into(),
            project: Project {
                name: "x".into(),
                description: String::new(),
                scanned_at: String::new(),
                source: "test".into(),
                repo_stats: serde_json::json!({}),
                root: String::new(),
            },
            nodes: vec![],
            edges: vec![Edge {
                from: "a".into(),
                to: "b".into(),
                label: String::new(),
                provenance: "extracted".into(),
                evidence: String::new(),
                flow: String::new(),
                freq: String::new(),
                weight: 0,
            }],
            warnings: vec![],
        };
        let issues = validate(&map);
        assert!(issues.iter().any(|i| i.contains("no nodes")));
        assert!(issues.iter().any(|i| i.contains("missing node")));
        map.nodes.push(Node {
            id: "a".into(),
            label: "A".into(),
            lane: "service".into(),
            kind: "service".into(),
            description: String::new(),
            files: vec![],
            sub: String::new(),
            children: vec![],
            members: vec![],
        });
        let issues = validate(&map);
        assert!(issues.iter().any(|i| i.contains("no evidence")));
    }
}
