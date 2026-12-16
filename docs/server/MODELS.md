# Models and engines

## Bundled model

- Name: `qwen3-0.6b-instruct`
- File: `/opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf` (484,220,320 bytes)
- License: Apache-2.0 (Qwen3-0.6B upstream; Q4_K_M quantization by bartowski)
- SHA-256: `9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14`
- URL: `https://huggingface.co/bartowski/Qwen_Qwen3-0.6B-GGUF/resolve/main/Qwen_Qwen3-0.6B-Q4_K_M.gguf`

The model is bundled in the Server ISO. For a `.deb` installation the engine
script and the first-boot flow also download it from the official URL and
verify the SHA-256 before use; a mismatch deletes the file.

## Engine configuration

Separate files: `/etc/komaros/ai-cpu.toml` and `/etc/komaros/ai-gpu.toml`.
Each engine has its own systemd unit, port, log (journald unit), context,
thread count, memory cap and idle policy.

- CPU: `127.0.0.1:8082`, context 2048, max tokens 512, 4 threads, `MemoryMax=1800M`.
- GPU: `127.0.0.1:8081`, same model, Vulkan if verified otherwise CPU fallback,
  `MemoryMax=2500M`.

`--reasoning off --jinja` are used so Qwen3 answers directly instead of
spending the token budget in hidden thinking. `allow_mock` is disabled in
`/etc/komaros/server.toml`; if a backend is down the API returns a real error,
never deterministic fake text.

## Swapping models

1. Place a GGUF in `/opt/komaros/models/` or `/var/lib/komaros/models/`.
2. Update `model`, `model_name`, `model_sha256`, `context`, `threads` in the
   engine TOML.
3. `sudo systemctl restart komaros-ai-cpu` (or `komaros-ai-gpu`).

Do not load two large models on 8 GB. The bundled 0.6B model is intentionally
small; larger models must be benchmarked on the actual G50-80 before use.
