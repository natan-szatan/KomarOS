# P12 — Optimization, documentation, release

## Performance and limits

- Two independent llama.cpp engines, 127.0.0.1:8082 (CPU) and 127.0.0.1:8081
  (GPU/Vulkan or honest CPU fallback); primary Qwen3-1.7B-Instruct Q4_K_M
  (1.28 GB, downloaded and SHA-256-verified into `/var/lib/komaros/models/`),
  with the bundled Qwen3-0.6B Q4_K_M (484 MB) kept as an offline fallback.
- systemd resource caps: API 512M, battery 128M, CPU engine 3072M (300% CPU),
  GPU engine 3072M (200% CPU), monitor 256M, display 128M, agents/tools/runner
  128M each; context 4096, max output 512 tokens; real-tokenizer trimming and
  summarization; `scripts/tests/cpu_ai_regression.py` 100-test suite; see
  `CPU_AI_REPAIR_REPORT.md` for measured results.
- Battery profile stops GPU and background services at the critical bands and
  unloads heavy work; AC restore requires 40%.
- Code sandbox limits: 1–120 s, 32–2048 MB hint, 128 processes, 512 KiB output,
  no network; uploads 25 MiB; ZIP 20 MiB / 500 files.
- Hardware monitor writes a compact JSON snapshot every 2 s; display redraws
  once per second reading files only (no polling of hardware per frame).

## Documentation delivered

Root and Server docs: `docs/server/README.md`, `INSTALL.md`, `API.md`,
`OPENAPI.md`, `HARDWARE.md`, `GPU.md`, `BATTERY.md`, `MODELS.md`, `SECURITY.md`,
`TOOLS.md`, `REA_INTEGRATION.md`, `TROUBLESHOOTING.md`, `BUILD_ISO.md`,
`rea-skill.md`. Stage reports: `reports/server-edition/P1..P12`.

Configuration files: `/etc/komaros/server.toml`, `ai-cpu.toml`, `ai-gpu.toml`,
`battery.toml`, `network.toml`, `tools.toml`, `rea-mcp.json`. No secrets are
stored in the repository; first boot generates credentials/token on target.

## Release

- Version 0.3.7; tag `server-v0.3.7`; workflow
  `.github/workflows/server-release.yml` builds Debian 13 binaries in a
  `debian:trixie`-equivalent debootstrap chroot, builds .deb packages, fetches
  the pinned model and llama.cpp, builds and validates the Server ISO, and
  creates a draft pre-release with `KomarOS-Server-x86_64.iso`, `komaros_*.deb`,
  `SHA256SUMS` and `manifest.json`.
- Existing desktop Live/Installer pipeline and APIs remain available; Server
  services are shipped in the same package and enabled only by the Server ISO.
- Remaining before marking stable: complete a real QCOW2/UEFI/BIOS install +
  first boot on KVM or the Lenovo G50-80, verify real battery/Vulkan readings
  and the GitHub update check on a normal network.
