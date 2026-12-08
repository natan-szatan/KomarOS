# Testing

## Automated suite

```bash
cargo test --workspace
```

216 tests, no external services or models required:

| Crate | Tests | Coverage highlights |
| --- | --- | --- |
| `komaros-core` | 23 | config round-trip/validation, permissions, Argon2, token hashing, encrypted secrets (tamper detection), path traversal, JSONL audit |
| `komaros-store` | 10 | migrations idempotent, sessions/messages, FTS5, models, jobs/events, memory keyword + cosine, audit, users, files, cache |
| `komaros-ai` | 39 | SSE parsing (CRLF/split frames), request bodies (tools/images), Ollama options, GGUF metadata (incl. malformed), safetensors truncation, model import/verify/remove, scheduler (GPU/hybrid/thermal/battery/RAM), registry resolution, mock streaming |
| `komaros-agents` | 25 | roles baseline, skill parsing/selection/ECC import/attribution, hooks (success/blocking), plan JSON/fallback, wave ordering, skills injection, review skipping, test-gate honesty, markdown reports |
| `komaros-code` | 26 | indexing/vendor exclusion, grouping, import resolution, map lanes/edges/validation, viewer JSON embedding, impact depth, edit/backup/revert/diff, test-runner detection and a real tiny cargo test, git init/status/commit |
| `komaros-tools` | 31 | catalog consistency, permissions/confirmations, install plan, documents (HTML/DOCX/ZIP/limits), search parsing + SSRF, plugin install/enable/process call, OCR messaging |
| `komaros-sys` | 37 | command timeouts, GPU vendor mapping, driver plan/dry-run/refusal, hardware snapshot, power bands/hysteresis/AC, services, Tailscale JSON, backup/restore/tamper, updates/semver/staging, benchmarks |
| `komaros-server` | 15 (2 unit + 13 integration) | real HTTP server: health/auth, login, chat, SSE, sessions, read-only denial, code map/impact, upload/text, memory, tools, full agent job, settings round-trip, panel/OpenAPI |
| `komaros-cli` | 1 | URL encoding for the CLI client |
| `komaros-installer` | 9 | disk inventory, plan generation (UEFI/BIOS), token refusal, dry-run on any OS, plan file round-trip, validation |

The integration tests bind `127.0.0.1:0`, create a temporary `KOMAROS_HOME`, use
the mock backend and an in-test API token. They do not touch the real data
directory.

## Manual verification performed

- Daemon started on Windows 11 with a temporary home and the mock backend.
- Panel in Chromium: login, dashboard with real CPU/RAM/GPU/battery data, SSE chat
  with the mock model, session persistence, architecture map (17 nodes/16 edges),
  models/tools/memory/hardware/power pages, WebSocket connected, no console errors.
- CLI: `doctor`, `login`, `status`, `models`, `models activate`, `agents run`,
  `memory add/search`, `map`.
- API via curl/Invoke-RestMethod: chat completion, streaming SSE.

## Not tested here

| Area | Why | What is tested instead |
| --- | --- | --- |
| Pithos live generation | no AVX2 Pithos build/model in this environment | preflight, parsing, protocol unit tests |
| Ollama/llama.cpp integration | no local Ollama running during the session | client code paths and mock backend |
| Real GPU driver install | Linux-only, destructive | plan generation, dry-run, confirmation, Windows refusal |
| Disk installation | requires a Linux live environment | plan/dry-run/validation/refusal tests |
| ISO/USB/desktop builds | require a Debian host with live-build | scripts reviewed; dependency checks in `--check` |
| Tailscale join | CLI not installed | status parser, plan, API wiring |
| Battery discharge path | test host has no battery | synthetic readings across all bands |
| Hooks with real Claude/ECC scripts | incompatible by design | KomarOS hook contract tests |

## Adding tests

- Unit tests live next to the module (`#[cfg(test)]`), use `tempfile` for state and
  never depend on the host's model directory.
- Integration tests belong in `crates/komaros-server/tests`.
- A test that cannot run must be `#[ignore]`d with a reason, not weakened.
- Do not assert on timing; assert on outcomes.
