# P9 — REA and additional tools

- Audited https://github.com/morluto/rea: MIT, TypeScript, ~350 MB repo, npm
  `rea-agents` 7.1.0, requires Node >=22.23.4 or 24.22+/26.12+, optional heavy
  native bridges (Hopper/Ghidra/IDA/jadx/mitmproxy). Debian 13 stock Node is
  too old; not bundled on 8 GB laptop.
- Added optional `/usr/lib/komaros/rea-adapter.sh` (`--check` JSON, `--mcp`),
  `/etc/komaros/rea-mcp.json`, docs/server/REA_INTEGRATION.md, rea-skill.md.
  Adapter reports available=false with exact reason when Node/REA missing;
  never claims integration without a passing probe.
- Additional tools evaluated: llama.cpp (bundled CPU), bubblewrap, OpenAPI,
  SQLite, systemd, smartmontools, lm-sensors, nftables, fail2ban, NetworkManager,
  SSH. Open WebUI listed as optional external client only; Prometheus/Tailscale
  optional and not installed by default.
