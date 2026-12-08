# Architecture

KomarOS is one core with several entry points. The same crates, database,
configuration, models, API and panel are used by every edition; packaging only
changes how the daemon starts.

## Crates and responsibilities

| Crate | Responsibility | Does not do |
| --- | --- | --- |
| `komaros-core` | config (TOML + env), paths, product edition, access levels, Argon2id passwords, API tokens, encrypted secret store, event bus, JSONL audit, shared resource types | I/O policy, HTTP |
| `komaros-store` | SQLite (WAL), migrations (3), repositories: users, tokens, sessions, messages, FTS5 search, models, agents, jobs/events, memories (+FTS5, float32 vectors), audit, settings, plugins, skills, files, search cache, usage | business logic |
| `komaros-ai` | backend contract, Ollama native API, OpenAI-compatible client (llama.cpp/vLLM/LocalAI/KoboldCpp/Pithos), Pithos supervisor, mock backend, GGUF/safetensors header reader, model manager, SSE parser, compute planner | starting HTTP servers |
| `komaros-agents` | 15 default roles, SKILL.md parsing/selection, ECC import, hook runner, memory facade, orchestrator (plan → waves → review → verify → report), brain abstraction | direct tool execution |
| `komaros-code` | repo indexer (symbols/imports), four-lane map + HTML viewer, impact analysis, safe edit with backups/diff/revert, test-runner detection, git status/log/commit | network |
| `komaros-tools` | 37-tool catalog, permissioned execution with timeouts/output caps, Kali metapackage profiles, plugin loader (process/script/HTTP/MCP), document extraction, web search with SSRF guard, OCR | agent planning |
| `komaros-sys` | hardware snapshot (sysinfo + vendor probes), GPU detection, driver plans/execution, power manager + battery, Tailscale, services, backups (zip+manifest), updates, benchmarks | the web API |
| `komaros-server` | axum router, auth extractor, rate limit, CORS/CSP, OpenAI-compatible endpoints, SSE, WebSocket, embedded panel, job runner | model inference |
| `komaros-cli` | local init/doctor/serve and HTTP commands for the daemon | UI |
| `komaros-installer` | disk detection, installation plan generation, confirmation-token-gated execution, wizard | running from non-Linux hosts |

Dependency direction is acyclic:

```
cli ─┬─> server ─┬─> agents ─> ai ─> store ─> core
     │            ├─> code            │
     │            ├─> tools ─> sys ───┘
     └─> installer ─> core/sys
```

## Request flows

### Chat completion (`POST /v1/chat/completions`)

1. Auth extractor validates a session token (memory, TTL) or an API token
   (SHA-256 lookup, revocation check).
2. Rate limiter (fixed window per token) and request timeout apply.
3. The model is resolved from the request, then `ai.default_model`, then the
   first known model. An empty result is a 400 with installation guidance.
4. Messages are converted, including OpenAI image parts and the panel's
   top-level `images` array. Optional agent/system prompt and memory context are
   prepended.
5. `stream=false`: the backend generates, usage is recorded, and optional
   session persistence writes the user and assistant turns.
6. `stream=true`: the backend stream is forwarded as SSE `chat.completion.chunk`
   frames, ending with `[DONE]`. Dropping the response body drops the backend
   request, which is the cancellation mechanism. The assistant text is persisted
   after the stream completes.
7. `komaros_tools=true` runs up to three rounds of built-in read-only tools
   (`read_file`, `list_workspace`, `system_status`, `list_models`); tool calls
   and results are persisted as messages.

### Agent task (`POST /v1/agents/run`)

1. Permission check: requested level ≤ caller level and ≤ `security.max_agent_level`
   (ROOT is impossible through the API).
2. A `jobs` row is created; a background task marks it running and publishes
   `agent_started`.
3. `Orchestrator` asks the planner for JSON (`{steps:[…]}`); invalid JSON falls
   back to a single heuristic step, and the report says so.
4. Steps run in dependency waves, up to `agents.max_parallel` concurrently; each
   step gets its role prompt, selected skills and project rules.
5. Code-producing work triggers a reviewer unless disabled.
6. `run_tests` runs the detected test runner in the workspace and records the
   real result; otherwise the verify gate says "skipped".
7. The final synthesis, plan, gates and warnings are stored as job output and in
   the job event log; `agent_finished` is published.

Cancellation sets a flag: the job is marked `cancelling`, and the report is
stored as `cancelled` at the next boundary. An in-flight model call is not
preempted at the HTTP level, and the API says so.

### Tool execution (`POST /v1/tools/execute`)

1. The caller's effective level is the minimum of the claimed level and the
   principal's level.
2. Catalog tools resolve to an installed binary; raw commands require ROOT and
   are never passed through a shell.
3. ADMIN+ operations need the per-tool token (`RUN-NMAP`, …), also accepted as
   `confirm: true` from the panel after its own confirmation step.
4. Optional `bwrap`/`docker` sandbox wraps the command; no sandbox is claimed if
   neither is installed.
5. Output is capped, the command is time-limited, and the audit fan-out writes
   SQLite + JSONL.

### Power tick

`PowerManager` classifies a battery reading into Normal/Eco/Saver/Conserve/
Critical with 2 % hysteresis for upward transitions. It returns actions
(`ReduceAgents`, `PauseHeavyJobs`, `UnloadIdleModels`, `UnloadAllModels`,
`StopOptionalServices`, `ResumeJobs`); the daemon/UI decides what to execute.
The manager runs inside the daemon (no separate privileged unit is shipped, and
the docs say so).

## Data model

SQLite with `PRAGMA user_version` migrations:

- `users`, `api_tokens` — identity and hashed tokens.
- `sessions`, `messages` + `messages_fts` — conversations, keyword search.
- `models` — cached inventory with licence/quant/context/VRAM estimates.
- `agents` — user-editable roster (defaults seeded once).
- `jobs`, `job_events` — background work with progress, stage and event trail.
- `memories` + `memories_fts` — scoped memory with optional float32 embeddings.
- `audit` — every privileged decision and tool run.
- `settings`, `plugins`, `skills`, `files`, `search_cache`, `usage`.

Vectors are stored as little-endian f32 blobs; similarity is brute-force cosine,
which is appropriate for local scale. When an embedding backend exists its
vectors replace the hash fallback, and responses state which was used.

## Configuration

`komaros.toml` is the single source of truth, with environment overrides
(`KOMAROS_HOME`, `KOMAROS_BIND`, `KOMAROS_PORT`, `KOMAROS_DEFAULT_MODEL`,
`KOMAROS_COMPUTE_MODE`, `KOMAROS_REQUIRE_AUTH`, `KOMAROS_TAILSCALE`). Settings
written through the API are validated (power thresholds must be strictly
ordered, port non-zero, etc.) and atomically replaced.

Secrets never live in the config or the database: `SecretStore` keeps them in
`secrets.enc` encrypted with XChaCha20-Poly1305, key in `secrets.key` (0600).

## Compute planning

`komaros_ai::scheduler` is pure: it takes a `ResourceSnapshot`, a
`ModelRequirement` and a policy, and returns a `DevicePlan` (CPU threads, full
GPU offload, or partial layers) plus warnings and a feasibility flag. Rules:

- No usable GPU → CPU, with a reason.
- GPU_ONLY with insufficient VRAM → partial offload, never a false claim.
- HYBRID computes how many layers fit (`free VRAM − 256 MB` / per-layer estimate).
- AUTO chooses full GPU, then hybrid, then CPU.
- Temperature above the limit forces CPU with half the threads.
- Battery below 40 % halves the thread count.
- Insufficient RAM marks the plan infeasible instead of trying and OOM-ing.

Backends report their own capability matrix; the UI shows both the plan and the
backend reality.

## Web panel

Static vanilla JS (no build step) embedded at compile time by
`komaros-server/build.rs`. Hash routing, `localStorage` bearer token, SSE for
chat, WebSocket for events (`/ws`). All API text is inserted with `textContent`;
`innerHTML` is used only for static SVG icons. The panel works on touch screens
through a responsive sidebar/bottom navigation.

## Trade-offs and limits

- **No TLS in the daemon.** Bind to loopback, or terminate TLS in front (or use
  Tailscale, which encrypts transport). This is deliberate: shipping a local CA
  is worse than saying it.
- **SQLite, not PostgreSQL.** One node, embedded, zero administration. The
  repository layer isolates SQL for a future Postgres adapter.
- **Regex-based symbol/import extraction.** Fast and dependency-free, honest
  about ambiguity; `extracted` edges always carry `file:line`, and unresolved
  imports are skipped rather than invented.
- **Agents do not auto-apply patches.** They produce proposals; applying requires
  the edit API with its confirmation and backup. This prevents silent damage.
- **Plugin isolation is opt-in.** Process plugins run with daemon rights unless
  the operator uses the `bwrap`/docker sandbox path for tools.
- **Installer writes are Linux-only.** The plan can be produced anywhere; the
  write path is refused outside Linux and outside a live environment.
