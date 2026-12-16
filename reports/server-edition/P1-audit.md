# P1 — Audit and architecture plan

## Existing repository

- Rust workspace (10 crates): core config/perms/resources, SQLite store, AI
  backends (OpenAI-compatible/Ollama/Pithos/mock, registry, model manager),
  agents, code analysis, permissioned tools, system layer (hardware, power,
  GPU, updates, backups, benchmarks), server (Axum API + web panel), CLI and
  installer.
- Existing HTTP surfaces: `/api/*`, OpenAI-compatible `/v1/*`, WebSocket `/ws`,
  bearer tokens/session login, first-run `/api/auth/status` + `/api/auth/setup`,
  rate limiting, audit log, signed GitHub updater, backups.
- Packaging: Debian 12 live-build desktop/installer ISOs, Calamares 3.2,
  Debian packaging, model/llama.cpp fetch scripts, systemd units, signed
  release workflow building Rust binaries in Debian 12/13 containers.

## Gaps for Server Edition

1. No Server Edition edition config, services, API namespace `/api/v1`.
2. Battery support was a 5-level threshold helper only (60/40/25/15/0), no
   separate manager, events, WebSocket, 120 s/30 s shutdown or AC cancel.
3. GPU engine did not exist; llama.cpp only one CPU service; no truthful
   Vulkan/fallback state.
4. No TTY status panel; no firstboot hardware audit; no code sandbox API.
5. Desktop ISO includes XFCE; Server must be headless and Debian 13.

## Architecture decisions

- Keep all existing APIs/features untouched. Add Server Edition routes under
  `/api/v1` and keep `/api` + `/v1` compatible.
- Separate processes from the same binary where practical:
  `komarosd --role battery-manager`, `--role hardware-monitor`,
  `--role agent --backend cpu|gpu`; two independent `llama-server` engines
  (`komaros-ai-cpu`/`komaros-ai-gpu`) via `/usr/lib/komaros/ai-engine.sh`.
- Battery manager is the root authority for service control/shutdown; API reads
  state/events from `/run/komaros` and writes policy/action requests.
- Display is a curses TTY panel on tty1 (allowed fallback when no direct DRM
  renderer); no X11/Wayland on the target.
- Code execution runs in bubblewrap inside the API process; refuses to run if
  bwrap is missing. No host fallback.
- Models: bundled Qwen3-0.6B-Instruct Q4_K_M (Apache-2.0, pinned SHA-256) for
  both engines; GPU uses Vulkan binary only when declared and verified.
- Debian 13 (trixie) base for ISO; binaries built in `debian:trixie` CI
  container. Desktop ISO/workflows remain available.
