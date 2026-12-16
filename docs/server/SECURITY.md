# Security

## Network exposure

- API listens on `0.0.0.0:8080` for LAN clients, not on the public Internet.
  The installer nftables ruleset only accepts 22 and 8080 from RFC1918 ranges
  (plus SSH on port 22) and drops other inbound traffic.
- SSH: root login disabled, password authentication enabled for the installer
  user, public keys supported; `fail2ban` is installed.
- Prefer SSH keys; use Tailscale only as an explicit opt-in.
- TLS is not weakened; GitHub update checks use HTTPS with the CA store.

## Authentication and authorization

- `security.require_auth = true` by default. There is no default password.
  First boot generates a random admin password and a random API token, writes
  them to root-only files (`0600`) and never logs the password.
- Four access levels (`READ_ONLY < USER < ADMIN < ROOT`); API tokens are stored
  hashed. Code and tool execution require USER/ADMIN and are audited.
- Rate limiting (`server.rate_limit_per_minute`, default 240) and login
  throttling/lockout apply. Anonymous callers cannot execute code or tools.
- CORS origins are configurable; default is restrictive.

## Code sandbox

`/api/v1/code/*` uses `bubblewrap`:

- `--unshare-all` (network, PID, IPC, UTS, user namespaces), `--die-with-parent`
- read-only `/usr`, `/bin`, `/lib`, `/lib64`; private `/tmp`, `/proc`, `/dev`
- isolated per-job working directory, uid/gid 65534 inside the namespace
- `ulimit -v` memory, `ulimit -t` CPU seconds, `ulimit -u 128` process limit
- 1–120 s timeout, output capped at 512 KiB
- if `bwrap` is unavailable the API refuses to run code on the host
- ZIP uploads: path traversal and absolute paths rejected, 500 files and 20 MiB
  uncompressed limits, per-entry size check

## Uploads and tools

Uploads are sanitized, size-limited (25 MiB request body), stored under
`/var/lib/komaros/files`, and served only after canonical path verification.
Tools run with `komaros` privileges (not root), permission checks, optional
confirmation tokens and audit logging. Kali/security tools may only be used on
systems for which the operator has authorization.

## Services

All KomarOS units use `NoNewPrivileges=true`, `PrivateTmp=true`,
`ProtectSystem=strict`, `ProtectHome=true`, limited `ReadWritePaths` and
`MemoryMax`. The battery manager is root only because it controls systemd and
shutdown. It starts before the API and cannot be blocked by an AI agent.
