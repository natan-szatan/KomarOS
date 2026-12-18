# Hardware: Lenovo G50-80

## Reference configuration

- CPU: Intel Core i7-5500U (2 cores / 4 threads, Broadwell, AVX2).
- RAM: 8 GB DDR3 (single/dual channel depending on installed SODIMMs).
- Integrated GPU: Intel HD Graphics 5500.
- Discrete GPU: optional AMD Radeon R5 M330 (1 GB or 2 GB) — **not assumed**.
- Storage: 2.5" SATA HDD/SSD; firmware and kernel support both AHCI and legacy
  SATA.
- Power: battery + AC adapter; Lenovo ACPI battery in `/sys/class/power_supply`.
- Network: Realtek Ethernet + Intel/Realtek/Atheros/Broadcom Wi-Fi depending on
  the exact model; the ISO carries the common non-free firmware packages.

## What first boot measures

`komaros-firstboot-server.service` runs real probes and stores both a text
report and JSON:

`lspci -nnk`, `lshw`, `dmidecode -t system -t battery -t memory`, `sensors`,
`lsblk -o ...`, `free -h`, every `/sys/class/power_supply/*` attribute,
`/sys/class/drm/card*/device/{vendor,device,driver}`, `vulkaninfo --summary`,
`clinfo`, and the complete `/proc/cpuinfo`/`/proc/meminfo`.

Files:

- `/var/lib/komaros/server-firstboot-report.txt`
- `/var/lib/komaros/server-hardware.json`

## Hardware API

- `GET /api/v1/system/cpu` — model, physical/logical cores, SIMD flags,
  current frequency and usage, temperature when a sensor exists.
- `GET /api/v1/system/ram` — total/used/available and swap in MB.
- `GET /api/v1/system/gpu` — detected GPUs, vendor, VRAM, driver, compute
  backends, `vulkaninfo` summary and GPU engine acceleration state.
- `GET /api/v1/system/temperatures` — CPU, GPU and battery temperatures,
  maximum value.
- `GET /api/v1/system/storage` — mounts, sizes, free space, diskstats probe.
- `GET /api/v1/system/network` — interfaces, addresses, link state, Tailscale.
- `GET /api/v1/system` — combined snapshot used by the TTY panel.

Missing sensors are returned as `null`/unavailable, never as fabricated values.

## TTY monitor: task queue and current task

The tty1 panel shows a `ZADANIA / KOLEJKA` block near the top (current task,
backend/stage/progress, queue size, running count and the next queued task) and
per-agent blocks with `zadanie`, `kolejka`, stage/progress and job id. Data
comes from `/run/komaros/jobs-state.json` (written by the API every second) and
`/run/komaros/agents/{cpu,gpu}.json` heartbeats. `/api/v1/agents`,
`/v1/system/status` and the web Dashboard/Tasks pages expose the same live
queue data. Jobs left active by a previous API process are marked failed on
startup (`interrupted by service restart`).

## Resource budget for 8 GB RAM

| Component | Limit |
| --- | --- |
| `komaros-api` | 512 MB (systemd MemoryMax) |
| `komaros-battery-manager` | 128 MB |
| `komaros-ai-cpu` | 3072 MB (Qwen3-1.7B Q4_K_M at 4096 ctx) |
| `komaros-ai-gpu` | 3072 MB (Vulkan or CPU fallback) |
| `komaros-code-runner` / agents / tools | 128 MB each |
| `komaros-hardware-monitor` | 256 MB |
| `komaros-display` | 128 MB |
| Model files | 1.28 GB primary in `/var/lib/komaros/models/` + 484 MB bundled 0.6B fallback |

The Server ISO keeps the 0.6B model to stay below the 2 GiB GitHub asset
limit; the primary Qwen3-1.7B model is downloaded and SHA-256-verified on first
start. Both services mmap the same file, so the weights are shared in the page
cache; the per-service anonymous RSS (KV cache + compute buffers) is bounded by
`MemoryMax=3072M`. At 4096 context the laptop with 8 GB RAM fits both engines;
8192 context was tested separately (see `CPU_AI_REPAIR_REPORT.md`) and is
possible on one engine but leaves less headroom when both engines run.
