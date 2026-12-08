# Licences and attribution

KomarOS itself is MIT (see `LICENSE`). It does not vendor the upstream projects
it integrates with; it talks to them or imports their data formats at runtime.

## Upstream projects

### Pith_OS — MIT

- Source: https://github.com/benmaster82/Pith_OS
- Copyright (c) 2026 benmaster82
- Used as an optional inference backend. The assembly engine, tokenizer tables
  and model files are not included in this repository. KomarOS starts an unmodified
  `lfm3-next` process and speaks its OpenAI-compatible HTTP API.
- Pith_OS is inspired by `llm.asm`; that project's licence applies to its code,
  which is also not vendored here.

### Everything Claude Code (ECC) — MIT

- Source: https://github.com/affaan-m/ECC
- Copyright (c) 2026 Affaan Mustafa
- KomarOS can import `skills/<name>/SKILL.md` directories. Imported skills keep
  their content and receive `KOMAROS_ORIGIN.json` recording the source, licence
  and import time. ECC code (hooks, commands, agents) is not bundled.

### RepoMap — MIT

- Source: https://github.com/samkitk/repomap
- Copyright (c) 2026 Samkit Kundalia
- The four-lane ontology, provenance categories and drill-down idea informed a
  clean-room Rust implementation. No upstream HTML/JS or prompt text is included.

### local-AI — AGPL-3.0 (not used)

- Source: https://github.com/FarzadAziziZade/local-AI
- Considered for product ideas only. Because AGPL-3.0 is incompatible with an
  MIT distribution, no code, assets or text were copied.

## Models

Model weights are **not** distributed with KomarOS. Each model carries its own
licence (for example the LiquidAI LFM licence for LFM3/LFM2.5, Llama licences for
Meta-derived models, Apache-2.0 for many Qwen/Mistral variants). The model manager
displays the licence found in GGUF metadata and the import source; users are
responsible for complying with it.

## Rust dependencies (direct)

| Crate | Licence |
| --- | --- |
| axum, tower-http, tokio, tokio-stream | MIT |
| serde, serde_json | MIT OR Apache-2.0 |
| rusqlite (bundled SQLite) | MIT; SQLite is public domain |
| reqwest | MIT OR Apache-2.0 |
| sysinfo | MIT |
| tracing, tracing-subscriber | MIT |
| thiserror, anyhow | MIT OR Apache-2.0 |
| chrono | MIT OR Apache-2.0 |
| uuid | Apache-2.0 OR MIT |
| sha2, hex, base64 | MIT OR Apache-2.0 |
| argon2 | MIT OR Apache-2.0 |
| chacha20poly1305 | Apache-2.0 OR MIT |
| rand | MIT OR Apache-2.0 |
| regex | MIT OR Apache-2.0 |
| walkdir | MIT OR Unlicense |
| toml | MIT OR Apache-2.0 |
| zip | MIT |
| url | MIT OR Apache-2.0 |
| async-trait | MIT OR Apache-2.0 |
| async-stream | MIT |
| futures-util | MIT OR Apache-2.0 |

A full machine-readable list can be generated with `cargo about` or
`cargo deny`; the table above covers direct dependencies only.

## Assets

- The panel logo is an original SVG created for this project (MIT).
- No third-party fonts, icon sets or screenshots are bundled. The UI uses system
  fonts and inline SVG icons.
