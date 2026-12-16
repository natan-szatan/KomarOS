# P2 — Server Edition base and systemd services

Added `packaging/server-edition/`:

- `etc/komaros/{server,ai-cpu,ai-gpu,battery,network,tools}.toml`
- systemd units: `komaros-api`, `komaros-battery-manager`, `komaros-ai-cpu`,
  `komaros-ai-gpu`, `komaros-agent-cpu`, `komaros-agent-gpu`,
  `komaros-hardware-monitor`, `komaros-display`, `komaros-code-runner`,
  `komaros-tools`, `komaros-updater` (+ timer), `komaros-firstboot-server`,
  `komaros-installer-live` (live only).
- `komarosd --role battery-manager|hardware-monitor|agent`.
- Resource limits (MemoryMax, CPUQuota), Restart policies, NoNewPrivileges,
  ProtectSystem=strict, PrivateTmp, ReadWritePaths, RuntimeDirectory tmpfiles.
- Server live package list (Debian 13, no desktop, minimal Xorg/openbox only
  for Calamares), server build script and validator.
- Desktop units are masked by Server finalize; old desktop `komaros.service`
  is not used.

Tests: `cargo check --workspace`, unit/API tests; ISO validation script added.
