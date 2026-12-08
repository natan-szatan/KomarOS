# KomarOS

Local-first AI system: one Rust core with a web panel, OpenAI-compatible API,
multi-agent orchestration, code intelligence, permissioned system/Kali tooling,
hardware and power management, and packaging for USB, desktop, server and a
standalone installer.

KomarOS runs without any cloud account. Local models are served by Ollama,
llama.cpp, vLLM, LocalAI, KoboldCpp or Pithos CORE (the x86-64 assembly LFM3
engine); the mock backend makes the whole stack testable on any machine.

```
        ┌──────────────────────────────────────────────────────────────┐
        │  web panel (vanilla JS, embedded)  ·  /api  ·  /v1 (OpenAI)  │
        └───────────────┬──────────────────────────────┬───────────────┘
                        │                              │
            ┌───────────▼───────────┐      ┌───────────▼───────────┐
            │  agents / orchestrator│      │  tools + permissions  │
            │  skills (ECC) · memory│      │  Kali catalog · audit │
            └───────┬───────────────┘      └───────────┬───────────┘
                    │                                  │
   ┌────────────────▼─────────┐          ┌─────────────▼────────────┐
   │  AI engine               │          │  code intelligence       │
   │  backends · model mgr    │          │  index · repomap · edit  │
   │  scheduler · embeddings  │          │  impact · tests · git    │
   └────────────┬─────────────┘          └─────────────┬────────────┘
                │                                      │
   ┌────────────▼──────────────────────────────────────▼────────────┐
   │  core: config · paths · secrets · auth · events · audit        │
   │  store: SQLite (WAL, FTS5) · system: hw · GPU · power · backup │
   └────────────────────────────────────────────────────────────────┘
```

## Status (honest)

Verified in this repository, on Windows 11, with `cargo test --workspace`
(216 tests) and a running daemon exercised through the panel and the CLI:

| Area | State |
| --- | --- |
| Core, config, encrypted secrets, audit | working |
| SQLite storage, FTS5 search, memory (keyword + hash-vector) | working |
| AI backends: mock, Ollama, OpenAI-compatible (llama.cpp, vLLM, LocalAI, KoboldCpp) | working |
| Pithos CORE adapter (supervised `lfm3-next --server`, preflight, CPU checks) | implemented, **not run** (no AVX2 build/model in this environment) |
| Streaming chat (SSE), tool loop with built-in read-only tools | working |
| Multi-agent orchestration, skills/ECC import, hooks, review/verify gates | working (mock brain in tests) |
| Code index, four-lane architecture map, impact analysis, safe edits, tests, git | working on the KomarOS repo and fixtures |
| Tool manager, 37-tool catalog, Kali profiles, audit, permission levels | working (execution depends on installed binaries) |
| Plugins (process, script, HTTP, MCP-over-stdio) | working, disabled until enabled |
| Hardware / GPU detection, compute planner, driver plans | working (real GTX 1060 detected; driver execution is Linux-only) |
| Power profiles, hysteresis, battery integration | working (no battery on the test desktop) |
| Tailscale detection/status/plan | working (Tailscale not installed here) |
| Backup/restore (zip + manifest + checksums) | working |
| Web panel: 23 sections, login, SSE chat, WebSocket, live dashboard | working, verified in Chromium |
| CLI (`komaros`) | working |
| Installer plans, validation, dry-run, token confirmation | working; real disk writes require a Linux live environment |
| ISO/USB/desktop build scripts | provided; require a Debian build host and were **not** executed here |
| Visual identity (logo, icons, wallpapers, panel, Calamares, Plymouth, GRUB) | generated, validated and integrated; OS boot appearance not verified |
| Linux packages (.deb) and ISOs | pipeline prepared; **not built** in this Windows environment (no Debian host) |

Nothing in this repository pretends to be tested where it was not. See
`docs/AUDIT.md` for the upstream audit and `docs/TROUBLESHOOTING.md` for
environment-specific limits.

## Quick start

```bash
cargo build --release
./target/release/komaros init          # creates the data directory + config
./target/release/komaros serve         # panel on http://127.0.0.1:8080
```

The first start creates the `admin` account and writes the generated password to
`bootstrap-credentials.txt` inside the data directory (or use
`KOMAROS_ADMIN_PASSWORD` before the first start). Delete that file after login.

With no model installed the daemon registers a deterministic mock backend so the
panel and API work immediately. To use a real model:

```bash
komaros models pull llama3.1:8b          # Ollama must be running
komaros models import /path/model.gguf   # local GGUF, metadata is read, not modified
komaros models activate llama3.1:8b --backend ollama
```

### Pithos CORE

Build Pithos from https://github.com/benmaster82/Pith_OS (`make lfm3`), keep
`tokenizer.bin` next to `lfm3-next`, then in `komaros.toml`:

```toml
[[ai.backends]]
id = "pithos"
kind = "pithos"
enabled = true
endpoint = "http://127.0.0.1:8081"
binary = "/opt/pithos/lfm3-next"
model_path = "/var/lib/komaros/models/LFM3-1.7B-Q4_K_M.gguf"
```

KomarOS starts the process on demand, waits for its `/v1/models`, forwards chat
requests, and stops it on unload or at CRITICAL power. The Pithos engine is not
modified and not vendored.

## API in one minute

```bash
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8080/v1/models
curl -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"model":"llama3.1:8b","messages":[{"role":"user","content":"hello"}]}' \
  http://127.0.0.1:8080/v1/chat/completions
```

`stream: true` returns Server-Sent Events; `komaros_tools: true` enables the
built-in read-only tool loop. OpenAPI: `GET /openapi.json`.

## Repository layout

```
crates/
  komaros-core      config, paths, permissions, secrets, auth, events, audit
  komaros-store     SQLite migrations and repositories (FTS5 memory/messages)
  komaros-ai        backend trait + Ollama/OpenAI/Pithos/mock, GGUF reader,
                    model manager, compute scheduler
  komaros-agents    roles, skills/ECC, hooks, memory facade, orchestrator
  komaros-code      indexer, architecture map + viewer, impact, edits, tests, git
  komaros-tools     catalog, execution/permissions, plugins, documents, search, OCR
  komaros-sys       hardware, GPU/drivers, power, Tailscale, services, backups, updates
  komaros-server    HTTP API, SSE/WebSocket, embedded panel
  komaros-cli       komaros binary
  komaros-installer installer engine + wizard
web/                panel sources (embedded at build time)
packaging/          systemd units, server installer, USB/desktop/installer builds
docs/               architecture, audits, guides, API, security
```

## Security defaults

- Panel binds to `127.0.0.1`; exposing it on the LAN or Tailscale is explicit.
- Authentication is required by default; passwords are Argon2id, API tokens are
  stored as SHA-256 hashes, secrets are encrypted with XChaCha20-Poly1305.
- Every tool call is permission-checked (READ_ONLY/USER/ADMIN/ROOT), confirmed
  when elevated, bounded by a timeout, and written to the audit log.
- Destructive actions (disk install, restore, file edits, package installs)
  require exact confirmation tokens.
- Agents never get ROOT through the API; the maximum is configurable (ADMIN by
  default) and validated per request.
- Web search blocks private/loopback targets and pins DNS results (SSRF).
- Plugins start disabled, cannot request root in their manifest, and cannot
  escape their directory.

## Tests

```bash
cargo test --workspace      # 216 tests
cargo build --release
```

Integration tests spin a real HTTP server on an ephemeral port and cover auth,
chat/streaming, sessions, jobs, agents, code map/impact, files, memory, tools,
settings and the embedded panel. See `docs/TESTING.md`.

## Documentation

`docs/ARCHITECTURE.md` · `docs/INSTALL.md` · `docs/AUDIT.md` ·
`docs/AI_ENGINE.md` · `docs/MODEL_MANAGER.md` · `docs/GPU_MANAGER.md` ·
`docs/MULTI_AGENT.md` · `docs/KALI_TOOLS.md` · `docs/ECC_INTEGRATION.md` ·
`docs/REPOMAP_INTEGRATION.md` · `docs/API.md` · `docs/SECURITY.md` ·
`docs/POWER_MANAGER.md` · `docs/BACKUP.md` · `docs/TESTING.md` ·
`docs/TROUBLESHOOTING.md` · `docs/CONTRIBUTING.md` · `docs/LICENSES.md` ·
`docs/USB_GUIDE.md` · `docs/DESKTOP_GUIDE.md` · `docs/SERVER_GUIDE.md` ·
`docs/INSTALLER_GUIDE.md` · `docs/INSTALLATION.md` · `docs/BUILD_ON_DEBIAN.md` · `docs/LIVE_SYSTEM.md` ·
`docs/BUILD_ISO.md` · `docs/LINUX_INSTALLER.md` · `docs/PARTITIONING.md` ·
`docs/BOOT_PROCESS.md` · `docs/DRIVERS.md` · `docs/FIRST_BOOT.md` ·
`docs/RECOVERY.md` · `docs/SECURITY_INSTALLER.md` · `docs/TEST_REPORT.md` ·
`docs/BRANDING.md`

## Distribution pipeline

```bash
cargo build --release
packaging/debian/build-deb.sh                 # .deb (+ AppImage if available)
sudo packaging/iso/build-iso.sh               # Live + Installer ISO
scripts/iso/validate-iso.sh dist/iso/KomarOS-Live-x86_64.iso
sudo scripts/iso/test-qemu.sh dist/iso/KomarOS-Live-x86_64.iso
```

The pipeline is Debian-only and honest about its environment: see
`docs/TEST_REPORT.md` for what was actually executed.

## Licence

MIT for this repository. Upstream components keep their own licences; see
`docs/LICENSES.md`. Model weights are separate works with their own licences.
