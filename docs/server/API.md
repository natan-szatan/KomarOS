# KomarOS Server Edition API

Base URL: `http://<server-lan-ip>:8080`. All `/api/*` and `/v1/*` endpoints
require `Authorization: Bearer <token>` unless `security.require_auth` is
disabled in `/etc/komaros/server.toml` (not recommended). Anonymous users
cannot execute code or tools.

Create a token after login (`POST /api/auth/login` → `POST /api/tokens`) or use
the first-boot token in `/root/komaros-api-token.txt`.

## AI

| Method | Path | Notes |
| --- | --- | --- |
| POST | `/api/v1/chat/gpu` | GPU Chat; response has `backend`, `acceleration`, `engine`; `stream:true` returns SSE |
| POST | `/api/v1/chat/cpu` | CPU Chat; separate engine on 127.0.0.1:8082; `stream:true` returns SSE |
| POST | `/api/v1/images/analyze` | Vision model analysis; OCR via `POST /api/vision/ocr` |
| POST | `/api/v1/images/generate` | Returns `422 UNSUPPORTED_CAPABILITY` on this hardware |
| GET | `/api/v1/images/models` | Vision/image models and generation capability |
| POST | `/v1/chat/completions` | OpenAI-compatible, `stream:true` SSE |
| WebSocket | `/ws` | System events and status |

Chat body:

```json
{"model":"qwen3-1.7b-instruct","messages":[{"role":"user","content":"Cześć"}],"max_tokens":256,"stream":true}
```

If no `system` message is supplied, the API adds the default Polish system
prompt. Both chat endpoints apply real-tokenizer history trimming with a short
fact-preserving summary; an oversized single message returns HTTP 400 with a
readable token error, never HTTP 502. While a model is downloading, chat
endpoints return HTTP 503 with a readable message instead of a backend error.

`acceleration` is `"vulkan"` only when the GPU engine verified Vulkan;
otherwise the GPU endpoint reports `"cpu_fallback"`. The API never reports CPU
work as active GPU acceleration.

## System

`GET /api/v1/system`, `/system/cpu`, `/system/ram`, `/system/gpu`,
`/system/temperatures`, `/system/storage`, `/system/network`.

All values come from live `sysinfo`/`/sys`/`/proc` and vendor probes.

## Agents

`GET /api/v1/agents`, `/agents/gpu`, `/agents/cpu`, `/agents/tasks`,
`POST /api/v1/agents/{gpu,cpu}/{start,stop}`. Agent responses include the live
`queue`, `running`, `current_task`, `current_job`, `current_stage` and
`current_progress` fields computed from the jobs table; `/agents/tasks` also
returns the queue snapshot. `POST /v1/agents/run` accepts `agents` (array of
roles), `agent` or `team` compatibility fields, and optional
`backend: "cpu"|"gpu"` (otherwise the model prefix or `ai.default_backend`
selects the engine). `/v1/system/status` includes `jobs.current_task` and
`jobs.by_backend` for monitors and dashboards.

## Files

`POST /api/v1/files/upload` accepts raw bytes with `?name=file` or JSON
`{"name":"x","data_base64":"..."}` (25 MiB limit, sanitized names, stored
under `/var/lib/komaros/files`). `GET /api/v1/files/{id}` returns metadata;
`DELETE /api/v1/files/{id}` requires admin.

## Code runner

`POST /api/v1/code/run` runs Python, Bash, JavaScript/Node, C, C++ or Rust in
`bubblewrap` with `--unshare-all` (no network), read-only system, private
`/tmp`, ulimits for memory/time/processes and a 120 s maximum. The job is
stored under `/var/lib/komaros/code-jobs`; `GET /api/v1/code/jobs/{id}`
returns stdout/stderr/exit code/status. When `bwrap` is missing the API returns
an explicit error and never runs on the host.

`POST /api/v1/code/test` supports `tests: [{stdin, expect_contains}]` or a
base64 ZIP project (safe extraction: path traversal blocked, 500 files /
20 MiB uncompressed limits); detected project tests use the sandbox too.

## Battery

`GET /api/v1/battery`, `GET/PUT /api/v1/battery/policy`,
`POST /api/v1/battery/actions`, `GET /api/v1/battery/events`,
`WS /api/v1/battery/stream` (Authorization header required).

Actions: `stop_gpu`, `start_gpu`, `restart_services`, `apply_policy`,
`cancel_shutdown`, `shutdown_now`. The separate
`komaros-battery-manager.service` owns policy enforcement and shutdown.

## Tools

`GET /api/v1/tools`, `GET /api/v1/tools/{name}`, `POST /api/v1/tools/install`
(admin confirmation), `POST /api/v1/tools/run`, `GET /api/v1/tools/jobs/{id}`.
All executions are authenticated, audited and rate-limited.

## Validation and limits

JSON bodies are rejected with 400/422 on invalid input. The request body limit
is 25 MiB; rate limiting is configured by `server.rate_limit_per_minute`
(default 240). Errors use `{"error": {"code": "...", "message": "..."}}`.
