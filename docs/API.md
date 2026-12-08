# API

Base URL: `http://127.0.0.1:8080`. OpenAI-compatible endpoints live under `/v1`,
management endpoints under `/api`. `GET /openapi.json` returns the machine-readable
summary; `GET /healthz` is public.

## Authentication

Two bearer token types:

| Type | How to get it | Lifetime |
| --- | --- | --- |
| Session token (`kss_…`) | `POST /api/auth/login` | `security.session_ttl_hours`, in memory (lost on restart) |
| API token (`kms_…`) | `POST /api/tokens` (admin) | until revoked; only its SHA-256 is stored |

```http
Authorization: Bearer kss_…
```

`POST /api/auth/login`:

```json
{"username":"admin","password":"…"}
```

returns `{token, role, level, expires_at}`. Failed attempts are throttled per
username; the error never reveals whether the user exists.

Errors are JSON:

```json
{"error":{"message":"…","type":"permission_denied","code":"permission_denied"}}
```

| Status | Meaning |
| --- | --- |
| 400 | invalid request/JSON |
| 401 | missing/expired token |
| 403 | authenticated but not allowed |
| 404 | unknown object |
| 409 | conflict (duplicate, ambiguous edit) |
| 422 | unsupported on this backend/platform |
| 429 | rate limit or resource exhaustion |
| 502/504 | backend failure/timeout |

Rate limit: `server.rate_limit_per_minute` per token (default 240), fixed window.
The admin token bypasses nothing; raise the limit in settings if needed.

## OpenAI-compatible surface

### `GET /v1/models`

Returns the OpenAI list plus `backend`, `context_length`, `capabilities`,
`size_bytes`, `quantization`.

### `POST /v1/chat/completions`

```json
{
  "model": "llama3.1:8b",
  "messages": [
    {"role": "system", "content": "be concise"},
    {"role": "user", "content": "Explain WAL mode"}
  ],
  "temperature": 0.2,
  "max_tokens": 512,
  "stream": false
}
```

Accepted fields: `model`, `messages` (content as string or parts), `stream`,
`temperature`, `top_p`, `top_k`, `max_tokens`/`max_completion_tokens`, `stop`,
`seed`, `tools`, `response_format` (`json_object`), and the KomarOS extensions:

| Extension | Meaning |
| --- | --- |
| `session_id` (or `komaros_session`) | persist both turns into that session |
| `agent` (or `komaros_agent`) | prepend that agent's system prompt (+ memory) |
| `komaros_tools` | enable up to three rounds of built-in read-only tools |
| `keep_alive_secs` | ask Ollama to keep the model resident |

Images may be sent as OpenAI content parts or as `"images": ["data:image/png;base64,…"]`
on the message. A model without the `vision` capability will reject the request;
the error tells you to use OCR or install a multimodal model.

Streaming (`"stream": true`) returns `text/event-stream`:

```
data: {"id":"chat_…","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"content":"Hel"},"finish_reason":null}]}
data: {"…":"…"}
data: [DONE]
```

Cancellation = close the connection; the upstream request is dropped. The panel
uses `AbortController` for the same effect.

Tool calls are returned in OpenAI shape when the backend supports them; with
`komaros_tools` the built-in tools are executed server-side and their results
appear as `tool` messages in the session.

### `POST /v1/responses`

Minimal mapping: `{model, input, instructions}` → `{id, object:"response",
output:[{type:"message", content:[{type:"output_text", text}]}], usage}`.

### `POST /v1/embeddings`

`{model, input}` (string or up to 128 strings). If the backend has no embedding
endpoint, the local hashing vectoriser (`hash-64`) is used and
`komaros.notice` says so. Set `komaros_fallback: false` to get a 422 instead.

### `POST /v1/images/analyze`

`{image: "data:image/png;base64,…" | "https://…", prompt?, model?}`. Requires a
vision model; otherwise 422 with an OCR hint.

### Files

- `POST /v1/files` and `/api/files/upload` — JSON `{name, data_base64}` (≤ 20 MB).
- `POST /api/files/upload/raw?name=…` — raw body.
- `GET /api/files`, `GET /api/files/{id}/content`, `GET /api/files/{id}/text`,
  `DELETE /api/files/{id}`.
- Text extraction: text/markdown/JSON/XML/CSV/HTML, DOCX, XLSX, ZIP listing, PDF
  via `pdftotext` when installed. Archives are listed, not auto-extracted.

## Management API

### System

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/v1/system/status` | compact status used by the dashboard |
| GET | `/v1/system/hardware` | full snapshot + compute plan (flattened) |
| GET | `/v1/system/network`, `/v1/system/gpu` | interfaces/Tailscale, GPU probes |
| GET | `/v1/system/power` | battery, profile, thresholds, actions |
| PUT | `/api/system/power` | update thresholds (admin) |
| GET/PUT | `/api/system/compute-mode` | `CPU_ONLY|GPU_ONLY|HYBRID|AUTO` |
| GET | `/v1/system/services` | service probes |
| POST | `/api/system/services/{name}/action` | `start|stop|restart` via systemd |
| POST | `/v1/system/gpu/plan` | driver plan (no execution) |
| POST | `/api/system/gpu/driver` | execute with confirmation token |
| GET/POST | `/v1/system/updates`, `/v1/system/update/check` | feed check |
| POST | `/api/system/backup`, `/api/system/restore` | zip backup; restore needs `confirm: true` |
| GET | `/v1/system/benchmark?quick=true` | CPU/memory/disk numbers |
| GET | `/v1/system/tailscale`, POST `/api/system/tailscale/{install,up}` | status, plan, join |
| GET | `/v1/system/logs`, `/v1/system/audit` | log tail, audit records |
| GET | `/v1/system/users` | user list (admin) |
| GET | `/openapi.json` | OpenAPI 3.1 subset |

### Models

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/models` | `models` (merged), `local`, `runtime`, `stored`, `backends`, `profiles` |
| POST | `/api/models/import` | `{path, link}` (admin) — validates GGUF header |
| POST | `/api/models/pull` | `{model|name, backend}` — returns a job |
| DELETE | `/api/models/{name}?file=true` | record and/or file |
| POST | `/api/models/{name}/verify` | SHA-256, stored in the record |
| POST | `/api/models/{name}/load`, `/unload` | backend load/unload |
| POST | `/api/models/activate` | `{model|name, backend?, profile?}` |
| GET | `/api/models/profiles`, `/api/backends` | profiles, live backend status |

### Conversations

```
GET    /api/sessions
POST   /api/sessions            {title?, model?, agent?}
GET    /api/sessions/{id}       {session, messages}
GET    /api/sessions/{id}/messages
PATCH  /api/sessions/{id}       {title?, model?, agent?}
DELETE /api/sessions/{id}
GET    /api/sessions/search?q=… FTS5 over messages
```

### Agents and jobs

```
GET    /v1/agents               roster
GET    /api/agents              admin view (same fields)
GET    /api/agents/roles        default role catalogue
POST   /api/agents              create/update (admin)
PATCH  /api/agents/{name|id}    model, level, enabled, prompt, tools
DELETE /api/agents/{name}

POST   /v1/agents/run           {task, model?, agents?, level?, workspace?, run_tests?, max_steps?}
GET    /v1/jobs?status=&limit=
GET    /v1/jobs/{id}            job + events
POST   /api/jobs/{id}/cancel
```

Example:

```bash
curl -H "Authorization: Bearer $T" -H 'Content-Type: application/json' \
  -d '{"task":"Review komaros-ai for missing error handling","model":"qwen2.5-coder","agents":["reviewer","coder"],"level":"USER"}' \
  http://127.0.0.1:8080/v1/agents/run
```

### Code intelligence

| Method | Path | Body |
| --- | --- | --- |
| POST | `/api/code/map` | `{path, write?}` → nodes, edges, graph, validation, `.komaros/repomap.html` |
| POST | `/api/code/search` | `{path, query, limit?}` |
| POST | `/api/code/read` | `{path, file?, start_line?, max_lines?}` or absolute file in `path` |
| POST | `/api/code/impact` | `{path, files?, symbol?, depth?}` |
| POST | `/api/code/edit` | `{path, file, old, new, confirmation:"APPLY-EDIT"}` or `{path, content, confirm:true}` |
| POST | `/api/code/write` | `{path, file, content, confirmation:"APPLY-EDIT"}` |
| POST | `/api/code/revert` | `{path, file, backup, confirmation:"REVERT-EDIT"}` |
| POST | `/api/code/backups` | `{path}` |
| POST | `/api/code/test` | `{path, kind?, timeout_secs?}` |
| GET | `/api/code/projects` | workspace listing |
| POST | `/api/code/git/status|log|commit` | status, log, commit (`CREATE-COMMIT`) |

### Tools and plugins

```
GET    /v1/tools?category=&versions=
POST   /v1/tools/execute          {tool|name, args (array/string/object), level, confirm?, confirmation?, sandbox?, image?}
POST   /v1/tools/run              same
POST   /v1/tools/{tool}/run       same, tool from the path
GET    /api/tools/confirmation/{tool}
GET    /api/tools/profiles, /api/tools/kali/categories, /api/tools/history
POST   /api/tools/install         {profile, dry_run, confirmation?}
POST   /api/tools/kali/install    alias
GET    /api/plugins
POST   /api/plugins/install       {path}
PATCH  /api/plugins/{name}        {enabled}
DELETE /api/plugins/{name}
POST   /api/plugins/{name}/call   {tool, arguments}
```

`confirm: true` is accepted only after the caller decided to confirm; it maps to
the per-tool token. ROOT-level tool execution additionally requires the
principal to hold ROOT.

### Memory, search, skills, settings

```
GET    /api/memory?scope=&q=&limit=
POST   /api/memory                 {scope, key, content, tags (string or array), importance}
DELETE /api/memory?scope=&key=     or DELETE /api/memory/{id}
GET    /api/memory/scopes
POST   /api/memory/summarise       {session}

POST   /api/search/web             {query, limit?, provider?, no_cache?}
POST   /api/search/fetch           {url, max_bytes?}

GET    /api/skills
POST   /api/skills/import          {path, only?}  (ECC checkout or a SKILL.md dir)
POST   /api/skills/create          {name, description, body}
GET/PATCH/DELETE /api/skills/{name}

GET/PUT /api/settings              full config or {config:…} wrapper
POST   /api/settings/secret        {key, value}
DELETE /api/settings/secret/{key}
GET    /api/users
POST   /api/auth/users             {username, password, role}
GET/POST /api/tokens, DELETE /api/tokens/{id}, POST /api/tokens/{id}/revoke
```

## WebSocket

`GET /ws` (no auth header needed; bind loopback) sends:

```json
{"type":"model_loaded","model":"…","backend":"…"}
{"type":"job_progress","job":"job_…","progress":0.4,"stage":"execute"}
{"type":"power_profile_changed","from":"normal","to":"saver","battery_percent":22.0}
```

plus `hello`, `log`, `system_notice`, `agent_started/finished`, `tool_started/finished`.
Slow clients lose events (the server reports the drop) and reconnect with backoff.

## Compatibility notes

- The server never proxies to OpenAI; the format is implemented locally.
- `reasoning_content` is forwarded when a backend emits it.
- `finish_reason` may be `stop`, `length` or a backend-specific value.
- Usage is estimated when a backend does not report it; the response says which
  backend produced it so you can judge.
