# Model manager

Files live in `<data>/models`. Nothing is downloaded without an explicit command.

## Inventory

`GET /api/models` merges:

- `local`: files found in the model directory (GGUF, safetensors, ONNX, `.bin`);
- `runtime`: models reported by each backend (`/v1/models`, `/api/tags`);
- `stored`: the database cache with verification state;
- `backends`: live status;
- `models`: a flattened list for the panel.

Each entry shows name, backend, context, quantisation, licence, source, size,
RAM/VRAM estimates, capabilities, behaviour profile and whether it is active.

## GGUF inspection

`komaros-ai::gguf` reads the header only (never tensors):

- magic/version, tensor count, metadata KV pairs (with type handling and bounds);
- `general.architecture`, `general.name`, `{arch}.context_length`,
  `general.file_type` → quant name, `general.license`, `{arch}.parameter_count`;
- rejects non-GGUF, truncated headers, implausible sizes/types.

Safetensors: reads the header length + JSON, counts dtypes and bytes, and rejects
files whose declared tensor bytes exceed the real file (truncated download).

## Import

```bash
komaros models import /data/LFM3-1.7B-Q4_K_M.gguf
```

The file is validated before copying. A name collision is refused unless it is
the same file. `--link` (API `"link": true`) tries a hard link first. A
`<name>.komaros.json` manifest is written next to the model with metadata and
origin. The database record is created; SHA-256 is computed on demand by
`verify`.

## Pull

```bash
komaros models pull llama3.1:8b
```

Only backends with a pull API (Ollama) support this. It runs as a job, reports
progress over WebSocket and logs each stage (`manifest`, `layers`, `verify`).
The UI requires the user to see the size before confirming.

## Activate and load

- `activate` changes `ai.default_model`/`ai.default_backend` and optionally a
  sampling profile. It does not allocate memory.
- `load` asks the backend to allocate; Pithos starts its process, Ollama sends a
  keep-alive request, OpenAI-compatible servers are expected to be already
  running.
- `unload` frees memory or stops the process. The Power Manager can call this at
  `conserve`/`critical`.

## Sizing estimates

`ram_mb = file_size + KV estimate + 512 MB`, `vram_mb = file_size + KV estimate`,
where the KV estimate is about 48 MB per 1K tokens of context. These are
estimates, labelled as such; the planner refuses obviously impossible loads
instead of trusting them blindly.

## Profiles

Profiles (`fast`, `economy`, `coding`, `reasoning`, `code-review`, `vision`,
`tools`, `multi-agent`, `unrestricted`) set sampling defaults. They do not change
the model or bypass capability checks. "Unrestricted" only selects a model whose
own behaviour is more direct; KomarOS adds no refusal layer of its own beyond the
documented security limits.

## Deleting

`DELETE /api/models/{name}?file=true` removes the record and, only if the
canonical path is inside the model directory, the file. Ollama deletions go
through `/api/delete`. Nothing outside the model directory is ever removed.

## Tests

Scanning, import/verify/remove, path-escape refusal, manifest writing, GGUF
quant mapping, truncated safetensors and collision handling are covered in
`cargo test -p komaros-ai`.
