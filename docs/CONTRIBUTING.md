# Contributing

## Ground rules

1. Do not ship a function that is not implemented. Stubs, fake API responses and
   TODO-only paths are rejected.
2. Keep modules small and behind their crate boundary; do not add a dependency on
   `komaros-server` from lower crates.
3. Every behaviour change needs a test that fails without it.
4. Do not copy code from projects with incompatible licences. Record attribution
   in `docs/LICENSES.md` when importing formats or data.
5. Security-sensitive changes (auth, secrets, tool execution, path handling,
   installer) require a test for the refusal path, not only the happy path.

## Setup

```bash
cargo build
cargo test --workspace
```

Optional local services: Ollama (for manual backend checks), `tesseract`,
`pdftotext`, Tailscale. None are required for the test suite.

## Style

- Rust 2021, `rustfmt` defaults, clippy-clean where practical.
- Errors: `KomarError` with the narrowest variant; never panic in request paths.
- Logging: `tracing` with structured fields; no secrets in logs.
- JSON: `serde` structs for request/response bodies; `serde_json::Value` only for
  pass-through payloads (tool results, model metadata).
- Frontend: vanilla ES modules, no build step, no CDN; insert API text with
  `textContent`.

## Adding a backend

1. Implement `AiBackend` (see `docs/AI_ENGINE.md`).
2. Declare only implemented capabilities.
3. Register it in `build_registry`.
4. Test with a local fixture or the mock pattern; do not require a multi-GB model.

## Adding a tool

1. Add a `ToolSpec` to `komaros-tools::catalog::CATALOG` with packages for apt,
   dnf and pacman, a level, argument hints and examples.
2. Add it to at least one profile.
3. Verify `cargo test -p komaros-tools` (catalog consistency checks uniqueness and
   profile membership).
4. Do not add tools that only work with a shell pipeline; argv-only execution is a
   security property.

## Adding a skill format adapter

Put the parser in `komaros-agents::skills`, preserve the original body, write an
origin file with source and licence, and add a test with a fixture directory.

## Database changes

Add a new SQL string to `MIGRATIONS` in `komaros-store`; never edit an applied
migration. Bump tests that assert `schema_version`.

## Commits

Conventional, imperative: `server: reject empty model ids`, `sys: bound
nvidia-smi probes`. Reference the affected crate. Keep unrelated formatting out.

## Reporting security issues

Do not open a public issue for a vulnerability that exposes a host. Contact the
maintainers privately with a reproduction, affected version and impact. See
`docs/SECURITY.md` for the threat model.
