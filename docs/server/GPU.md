# GPU Chat and graphics

## Hardware reality

Lenovo G50-80 units with an i7-5500U may have only Intel HD Graphics 5500 or
also an AMD Radeon R5 M330 (1/2 GB). The R5 M330 is not a ROCm-supported
compute card; ROCm is not assumed and not installed. The kernel may drive it
with `amdgpu` or legacy `radeon` depending on the exact chip and kernel.

The first-boot audit records the real PCI ID, kernel driver, VRAM and
Vulkan/OpenCL probe result. Until that report confirms the device, no model
is named as detected hardware.

## Detection and engine selection

`komaros-ai-gpu.service` runs `/usr/lib/komaros/ai-engine.sh gpu`:

1. Reads `/etc/komaros/ai-gpu.toml`.
2. Runs `vulkaninfo --summary` (if installed) and looks for a non-software
   Vulkan device (ignores `llvmpipe`/`SwiftShader`).
3. If a Vulkan `llama-server` exists at `/opt/komaros/llama-vulkan/llama-server`
   and a real device is visible, it starts that binary with
   `GGML_VK_VISIBLE_DEVICES=<index>` and writes
   `/run/komaros/ai-gpu-state.json` with `"acceleration": "vulkan"`.
4. Otherwise it starts the bundled CPU binary, writes
   `"acceleration": "cpu_fallback"` and records the reason. The API returns
   that exact value; CPU work is never reported as GPU acceleration.

The server ISO includes Mesa Vulkan drivers (`mesa-vulkan-drivers`),
`vulkan-tools`, `clinfo` and firmware. The Vulkan llama.cpp build is optional
and can be staged at `/opt/komaros/llama-vulkan/llama-server` (upstream
`llama-*-bin-ubuntu-vulkan-x64.tar.gz`). The bundled CPU engine is always
available.

## API

- `POST /api/v1/chat/gpu` — uses the `gpu` backend (127.0.0.1:8081). The JSON
  response includes `acceleration`, `engine.device`, `engine.reason`.
- `GET /api/v1/system/gpu` — detection, `vulkaninfo` summary and the current
  GPU engine state.

## Limits

`MemoryMax=2500M`, `CPUQuota=200%`. Battery policy stops the GPU service at the
critical bands (see `BATTERY.md`). Image generation is not promised on this
hardware; `POST /api/v1/images/generate` returns `UNSUPPORTED_CAPABILITY`.
