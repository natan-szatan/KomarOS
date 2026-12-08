# AI engine

The engine is a trait, a set of backends, a model manager and a pure compute
planner. No cloud API is required.

## Backend contract

`komaros_ai::backend::AiBackend`:

| Method | Purpose |
| --- | --- |
| `id`, `kind` | stable identity and protocol family |
| `status()` | reachability, latency, model count, managed-process flag |
| `list_models()` | models visible to the backend |
| `load`, `unload` | allocate/free memory, start/stop a managed process |
| `generate()` | one completion with usage |
| `stream()` | `BoxStream<Result<StreamChunk>>`; dropping it cancels |
| `embeddings()` | optional; returns `Unsupported` otherwise |
| `pull()` | optional; Ollama model download with progress |
| `delete_model()` | optional; Ollama blob removal |
| `pid`, `shutdown()` | managed process control |
| `backend_capabilities()` | matrix shown in the UI |

Errors use `KomarError::Backend/Timeout/Unsupported`, which the HTTP layer maps
to 502/504/422. A backend never returns fabricated tokens or usage.

## Implementations

### Ollama (`ollama.rs`)

Native `/api/tags`, `/api/chat` (NDJSON streaming), `/api/show` (real
capabilities), `/api/pull` (progress), `/api/embed`, `/api/delete`. Keep-alive is
forwarded. Images are converted to raw base64 as Ollama expects.

### OpenAI-compatible (`openai.rs`)

Works with llama.cpp `llama-server`, vLLM, LocalAI, KoboldCpp and Pithos.
Handles SSE framing manually (CRLF, split frames, comments), `[DONE]`, tool
calls, `reasoning_content`, usage and image parts. Endpoint normalisation accepts
`http://host:port`, `.../v1` and trailing slashes.

### Pithos CORE (`pithos.rs`)

LFM3 in x86-64 assembly. Preflight: executable exists, `tokenizer.bin` next to it,
GGUF exists and is not LFM2 (server is LFM3-only), AVX2/FMA/F16C present. On
`load` it spawns:

```
lfm3-next <model.gguf> --server 127.0.0.1:<port>
  LFM_THREADS=… LFM_CONTEXT=… LFM_API_KEY=…
```

and polls `/v1/models` for up to 90 s, reporting child exit or timeout. `unload`
kills and waits. The engine sources and weights are untouched.

### Mock (`mock.rs`)

Deterministic, offline, for tests and the demo mode. It labels every answer
`[mock]`, supports JSON mode, tool-call triggers (`CALL:{...}`) and hash
embeddings. It is not an LLM and never pretends to be.

## Streaming and cancellation

The server forwards backend chunks as SSE and keeps the backend stream inside the
response body. If the client disconnects, axum drops the body, which drops the
backend stream and its HTTP request. There is no separate cancel endpoint for
chat; agent jobs have a cancel flag checked at step boundaries.

## Token accounting

Backends report usage when they can; otherwise usage is estimated at ~4 chars per
token and the response identifies the backend so the number can be interpreted.
Every chat and agent run writes to the `usage` table for the dashboard.

## Embeddings

If the selected backend has `/api/embed` (Ollama) or `/v1/embeddings`, real
vectors are returned. Otherwise the response uses the local `hash-64` vectoriser
and says so. Memory search combines FTS5 keyword hits with cosine similarity over
whichever vectors were stored.

## Configuration

```toml
[[ai.backends]]
id = "ollama"
kind = "ollama"        # ollama | openai | pithos | mock
enabled = true
endpoint = "http://127.0.0.1:11434"
binary = ""            # pithos: path to lfm3-next
model_path = ""        # pithos: GGUF path
api_key_env = ""       # environment variable holding the key
```

`kind = "openai"` is the generic protocol; the `id` distinguishes llama.cpp,
vLLM, LocalAI and KoboldCpp in the UI. Keys are resolved from the environment and
then from the encrypted store.

## Adding a backend

1. Implement `AiBackend` in a new module.
2. Register it in `build_registry` (or construct a registry manually in tests).
3. Declare only the capabilities you actually implement.
4. Add tests using a local HTTP fixture or the mock pattern; do not require a
   real model in CI.

## Tests

`cargo test -p komaros-ai` covers SSE parsing, body construction, GGUF metadata,
model scanning/import/verify, scheduler decisions, registry resolution and the
mock backend. A live Ollama is not required.
