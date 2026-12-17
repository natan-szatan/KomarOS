# Models and engines

## Primary CPU model (Server 0.3.6+)

- Name: `qwen3-1.7b-instruct`
- File: `/var/lib/komaros/models/qwen3-1.7b-instruct-q4_k_m.gguf` (1,282,439,584 bytes)
- Architecture: Qwen3 (1.7B parameters, 28 layers, 32k training context)
- Quantization/format: GGUF, `Q4_K_M` (`Q4_K - Medium`)
- License: Apache-2.0 (Qwen3-1.7B upstream; quantization by bartowski)
- SHA-256: `72c5c3cb38fa32d5256e2fe30d03e7a64c6c79e668ad84057e3bd66e250b24fb`
- URL: `https://huggingface.co/bartowski/Qwen_Qwen3-1.7B-GGUF/resolve/main/Qwen_Qwen3-1.7B-Q4_K_M.gguf`

The 0.6B model was too small for reliable technical Polish answers. The 1.7B
model does not fit into the 2 GiB GitHub ISO asset limit together with the
Debian live system, so it is downloaded once by `komaros-ai-cpu` /
`komaros-ai-gpu` into `/var/lib/komaros/models/`, verified against the pinned
SHA-256 and then loaded. The download is serialized with `flock` between both
engines, resumes partial files with `curl -C -`, and a clear 503 is returned by
chat endpoints while the model is still downloading.

## Bundled fallback model

- Name: `qwen3-0.6b-instruct`
- File: `/opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf` (484,220,320 bytes)
- Architecture: Qwen3 0.6B, GGUF `Q4_K_M`
- License: Apache-2.0 (Qwen3-0.6B upstream; quantization by bartowski)
- SHA-256: `9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14`
- URL: `https://huggingface.co/bartowski/Qwen_Qwen3-0.6B-GGUF/resolve/main/Qwen_Qwen3-0.6B-Q4_K_M.gguf`

It stays in the Server ISO so a fresh offline installation still has working
CPU Chat. If the primary download fails, the engine starts this fallback and
records `bundled fallback model` in `/run/komaros/ai-*-state.json` instead of
claiming the larger model is active.

## Engine configuration

Separate files: `/etc/komaros/ai-cpu.toml` and `/etc/komaros/ai-gpu.toml`.
Each engine has its own systemd unit, port and memory cap:

- CPU: `127.0.0.1:8082`, `context = 4096`, `max_tokens = 512`, 4 threads,
  `parallel = 1`, `MemoryMax=3072M`, `TimeoutStartSec=1200`.
- GPU: `127.0.0.1:8081`, same model/context, Vulkan when a real device is
  visible and `/opt/komaros/llama-vulkan/llama-server` is usable, otherwise
  honest CPU fallback (`cpu_fallback`), `MemoryMax=3072M`.

`--reasoning off --jinja` are used so Qwen3 answers directly instead of
spending the token budget in hidden thinking. Both services have
`SupplementaryGroups=video render` (or access for the service user) so Vulkan
can open `/dev/dri/renderD128/129`, which are `root:render 0660`.

## Tokenizer, template and sampling

- Tokenizer: Qwen3 BPE tokenizer stored in the GGUF (`tokenizer.ggml.*`,
  vocabulary 151,936 tokens), loaded by llama.cpp. Token counts for context
  trimming are measured with the real tokenizer through llama.cpp
  `/apply-template` + `/tokenize`, not with a character heuristic.
- Chat template: official Qwen3 ChatML template (`<|im_start|>role ... <|im_end|>`)
  applied by llama.cpp `--jinja`; `--reasoning off` disables the hidden
  ` thinking` block. Polish UTF-8 text is sent and returned unchanged.
- Sampling defaults (`SamplingParams::default` and sent to llama.cpp):
  `temperature = 0.3`, `top_p = 0.8`, `top_k = 20`, `repeat_penalty = 1.05`,
  `repeat_last_n = 128`, `presence_penalty = 0.1`, `frequency_penalty = 0.1`,
  `max_tokens = 512`. The older 0.3.4 server sent `repeat_penalty = 1.1` with
  no presence/frequency penalties and llama.cpp defaults for the rest.
- Default system prompt (sent only when a client sends no system message):
  Polish concise-assistant rules that require honesty about missing knowledge,
  hardware-data access, typos, code blocks and safety refusals.

`/etc/komaros/server.toml` sets `context_tokens = 4096`,
`default_model = "qwen3-1.7b-instruct"`, `temperature = 0.3`. Before every
request the Server API counts the real rendered prompt with the model tokenizer,
reserves output tokens, drops old turns, asks the same model for a short Polish
summary of dropped facts/settings and inserts it as a system message. A request
that still does not fit (for example one giant user message) gets HTTP 400 with
the exact token/context numbers instead of a backend HTTP 502.

## Swapping models

1. Place a GGUF in `/opt/komaros/models/` or `/var/lib/komaros/models/`.
2. Update `model`, `model_name`, `model_sha256`, `context`, `threads` in the
   engine TOML.
3. `sudo systemctl restart komaros-ai-cpu` (or `komaros-ai-gpu`).

Run `python3 scripts/tests/cpu_ai_regression.py` after any model change; it
executes 100 real tests with explicit criteria and writes a JSON report.
