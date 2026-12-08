# RepoMap integration

KomarOS builds a four-lane architecture map from a real repository index. It
follows the RepoMap ontology (MIT, https://github.com/samkitk/repomap) but is an
independent Rust implementation; the upstream viewer and Graphify integration
are not used.

## Lanes

| Lane | Meaning | Detection |
| --- | --- | --- |
| `trigger` | how work enters: HTTP routes, CLI entry points, servers | router/listen/main patterns, directory hints |
| `service` | code that does the work | default |
| `store` | state the project owns | rusqlite/sqlx/postgres/redis/migrations, directory hints |
| `external` | third parties the code calls | URLs found in source (docs domains filtered), max 8 |

Nodes are grouped modules (`crate:<name>`, `src/api`, …), capped at 60; the tail
is merged into `other-modules` and the merge is reported. Each node has files,
top symbols (children) and the full member file list.

## Provenance

Every edge is one of:

- `extracted` — a parsed import resolved to a file, or a `Cargo.toml` dependency,
  always with `file:line` evidence;
- `inferred` — reserved for structural conclusions (currently only used by future
  parsers; unresolved imports are dropped rather than promoted);
- `ambiguous` — conflicting evidence.

Cycles are labelled in `flow` ("circular dependency") rather than hidden. Edge
`weight` is the real count of import links between the groups. `flow`/`freq`
describe what crosses the edge.

## Output

```
POST /api/code/map {"path":"/repo","write":true}
```

returns `nodes`, `edges`, `graph`, `map`, `validation` and writes:

- `.komaros/repomap.json` — machine-readable map;
- `.komaros/repomap.html` — self-contained viewer (no network, no build step).

CLI: `komaros map /path`.

The viewer has pan/zoom, drag, lane filters, text search over nodes and children,
edge tooltips with evidence and a details panel with files and connections.

## Indexer

`komaros-code::index` walks the repository, skipping `.git`, `target`,
`node_modules`, `dist`, `build`, `vendor`, `__pycache__`, virtualenvs, `.idea`,
`.vscode`, coverage and `.komaros`. Limits: 20 000 files, 2 MB per file,
500 symbols/400 imports per file (truncation is reported).

Symbols/imports per language:

- Rust: `fn/struct/enum/trait/mod/impl`, `use`, `mod`;
- Python: `def/class`, `import/from`;
- JS/TS: `function/class/const/let/interface`, `from`/`require`;
- Go: `func/type`, imports;
- C/C++: functions/types/labels, `#include`;
- Java/Kotlin/C#: imports and type/function patterns;
- shell/PowerShell functions, asm labels.

Imports resolve by path suffix, then by first module segment (crate name) with
`lib.rs`/`main.rs` fallback. Resolution failures are skipped.

## Change impact

```
POST /api/code/impact {"path":"/repo","files":["src/store.rs"],"depth":4}
```

Builds a reverse dependency graph, lists direct and transitive dependents with
evidence, affected modules, symbols in the changed files, matching tests, a risk
score/reason list and the recommended commands (`cargo test --workspace`,
`npm test`, `pytest`, `go test ./...`). With no `files`, it uses `git status`
changes. With `symbol`, it resolves the symbol to its files first.

## Workflow

1. map the repo before significant changes;
2. search symbols and read the relevant files;
3. edit with confirmation and a backup;
4. re-run impact and the tests;
5. refresh the map and compare node/edge counts.

## Limits

- Regex parsing, not a compiler: conditional imports, macros and dynamic imports
  may be missed; the map says `komaros-indexer` and never claims Graphify-level
  grounding.
- The 60-node cap is a legibility choice; merged nodes keep their member list.
- JavaScript/TypeScript relative imports are resolved heuristically; unresolved
  ones are omitted.
