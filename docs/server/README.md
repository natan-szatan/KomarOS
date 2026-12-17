# KomarOS Server Edition

KomarOS Server Edition is the headless build of KomarOS for the Lenovo G50-80
(Intel Core i7-5500U, 8 GB RAM, Intel HD 5500 + optional AMD Radeon R5 M330).
It installs Debian 13 (trixie) without a desktop environment, no display
manager and no X11/Wayland on the target system. The physical laptop screen is
driven by `komaros-display.service`, a full-screen TTY panel.

## Components

| Service | Purpose |
| --- | --- |
| `komaros-api.service` | LAN API on port 8080 (REST, WebSocket, SSE `/v1/chat/completions`, OpenAPI) |
| `komaros-ai-cpu.service` | CPU Chat engine, `llama.cpp` on 127.0.0.1:8082 |
| `komaros-ai-gpu.service` | GPU Chat engine on 127.0.0.1:8081; Vulkan only if verified, otherwise honest CPU fallback |
| `komaros-agent-cpu.service` / `komaros-agent-gpu.service` | independent agent workers/status |
| `komaros-battery-manager.service` | battery policy, service control, shutdown/cancel and events |
| `komaros-hardware-monitor.service` | live hardware snapshot for the screen |
| `komaros-display.service` | TTY panel on tty1 (no desktop); `q`/Ctrl+C -> login on tty1, logout -> panel |
| `komaros-code-runner.service` | sandbox service for `POST /api/v1/code/*` (bubblewrap) |
| `komaros-tools.service` | tools/Kali catalog service |
| `komaros-updater.service` + timer | signed GitHub Server release update checks; `sudo komaros update --install` installs |
| `komaros-firstboot-server.service` | one-shot hardware audit, admin/API token, model check |

## Hardware honesty

The Lenovo G50-80 shipped with several graphics configurations. The system
does not hard-code an R5 M330. First boot runs `lspci -nnk`, `lshw`,
`dmidecode`, `lsensors`, `lsblk`, `/sys/class/power_supply`, driver checks and
`vulkaninfo`/`clinfo`, writes `/var/lib/komaros/server-hardware.json` and
`/var/lib/komaros/server-firstboot-report.txt`.

GPU acceleration is reported as active only when the bundled Vulkan llama.cpp
binary at `/opt/komaros/llama-vulkan/llama-server` is present and a real
hardware Vulkan device (not `llvmpipe`) is matched to the detected GPU.
Otherwise the GPU agent starts the CPU binary and the API returns
`acceleration: "cpu_fallback"` with the reason. ROCm is not assumed on
R5 M330. The ISO bundles Intel/AMD graphics firmware, Mesa Vulkan drivers and
`vulkan-tools`; `komaros drivers` shows the real GPU names, kernel drivers,
VRAM and package status, and `sudo komaros drivers --install` installs the
Debian driver/firmware packages if anything is missing.

## Quick start

1. Write `KomarOS-Server-x86_64.iso` to a USB stick (`dd`/balenaEtcher).
2. Boot the USB (UEFI or BIOS). Calamares starts directly.
3. Choose language, keyboard, disk, partitioning, hostname and user.
4. After reboot the tty1 panel shows battery, agents, GPU and update status.
   Press `q` or Ctrl+C on tty1 for a login prompt; `Ctrl+Alt+F2` opens the
   emergency console on tty2. Logging out on tty1 returns to the panel.
5. Read the first-boot report and credentials on the console or over SSH:
   `/var/lib/komaros/server-firstboot-report.txt`,
   `/root/komaros-credentials.txt`, `/root/komaros-api-token.txt`.
6. Install future Server releases in place:
   `sudo komaros update --install` (signed manifest, checksum, health check and
   rollback). No ISO reinstall is required for later updates.
7. Call the API from the LAN:

```bash
TOKEN=$(cat /root/komaros-api-token.txt)
curl -H "Authorization: Bearer $TOKEN" http://<server-ip>:8080/api/v1/system
curl -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"messages":[{"role":"user","content":"Cześć"}]}' \
  http://<server-ip>:8080/api/v1/chat/cpu
```

## Documentation

- [INSTALL.md](INSTALL.md) — installer and first boot
- [API.md](API.md) — LAN API, authentication and endpoints
- [OPENAPI.md](OPENAPI.md) — OpenAPI and docs URL
- [HARDWARE.md](HARDWARE.md) — target hardware and first-boot audit
- [GPU.md](GPU.md) — Intel/AMD detection, Vulkan, fallback
- [BATTERY.md](BATTERY.md) — thresholds, events, shutdown/cancel
- [MODELS.md](MODELS.md) — CPU/GPU models, limits, checksums
- [SECURITY.md](SECURITY.md) — API auth, sandbox, firewall, secrets
- [TOOLS.md](TOOLS.md) — Kali tool levels and API
- [REA_INTEGRATION.md](REA_INTEGRATION.md) — REA audit and optional adapter
- [TROUBLESHOOTING.md](TROUBLESHOOTING.md)
- [BUILD_ISO.md](BUILD_ISO.md)
