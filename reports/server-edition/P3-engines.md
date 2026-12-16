# P3 — GPU Chat and CPU Chat

- CPU engine: `komaros-ai-cpu.service` → `ai-engine.sh cpu` → llama.cpp on
  127.0.0.1:8082 with Qwen3-0.6B-Instruct Q4_K_M, 2048 ctx, 4 threads,
  `--reasoning off --jinja`, 1800 MB MemoryMax, 300% CPUQuota.
- GPU engine: `komaros-ai-gpu.service` → `ai-engine.sh gpu` on 127.0.0.1:8081.
  Detection uses `vulkaninfo --summary` ignoring software devices; requires
  `/opt/komaros/llama-vulkan/llama-server`. Otherwise CPU binary fallback and
  `acceleration="cpu_fallback"` in `/run/komaros/ai-gpu-state.json`.
- API `/api/v1/chat/gpu` and `/api/v1/chat/cpu` route to separate configured
  backends (`gpu` 8081, `cpu` 8082) and return acceleration/engine metadata.
- Model download fallback verifies SHA-256
  `9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14` before use.
- Tests: API tests for both chat routes with mock backends; model smoke test in
  CI; `ai-engine.sh` syntax checked. GPU hardware not available on build host —
  fallback path is the default and is honest.
