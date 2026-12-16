# P4 — LAN API and OpenAPI

- `/api/v1` routes added: chat gpu/cpu, images analyze/generate/models, system*
  (status, cpu, ram, gpu, temperatures, storage, network), agents* (list, gpu,
  cpu, tasks, start/stop), files upload/get/delete, code run/test/jobs,
  battery (state, policy GET/PUT, actions, events, WebSocket stream), tools
  (list, detail, install, run, jobs), OpenAPI and docs.
- Auth: existing bearer API tokens/session tokens via `Principal`; every
  `/api/v1` endpoint except OpenAPI/docs requires USER/ADMIN. Anonymous code/tool
  execution is rejected (tested).
- Validation: 25 MiB body limit; invalid language/policy/action input returns
  400/422; WebSocket battery stream requires bearer auth.
- API returns real hardware from `komaros_sys::snapshot()`; image generation
  returns 422 `UNSUPPORTED_CAPABILITY` instead of faking a result.
- OpenAPI 3.1 JSON at `/api/v1/openapi.json`; self-contained HTML at
  `/api/v1/docs`; existing `/openapi.json` retained.
- Server config binds `0.0.0.0:8080` with `require_auth=true`; nftables rules
  restrict ports 22/8080 to LAN ranges; SSH root login disabled.
- Tests: `crates/komaros-server/tests/server_edition.rs` (auth, chat, images,
  battery policy/actions, files, code rejection, OpenAPI).
