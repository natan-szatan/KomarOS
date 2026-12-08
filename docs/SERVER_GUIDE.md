# KomarOS Server

Install KomarOS as a set of services on an existing Debian, Ubuntu or compatible
server. It does not replace the OS, the bootloader or the network configuration.

## Requirements

- systemd, x86_64 Linux (Debian 12/Ubuntu 22.04+ tested by design; others are
  best-effort)
- 2 GB RAM minimum without a model; 8 GB+ recommended with a 7B model
- disk space for models (GGUF files are 1–8 GB each)
- optional: Ollama, NVIDIA/AMD drivers, Tailscale

## Install

```bash
tar -xzf komaros-server-0.1.0-x86_64.tar.gz
cd komaros-server-0.1.0
sudo ./packaging/server/install.sh            # add --port 8080 --no-start if needed
```

The script creates the `komaros` user, installs `komarosd` and `komaros` into
`/usr/local/bin`, writes `komarosd.service`, enables and starts it, and prints the
panel URL and credentials location.

Manual equivalent:

```bash
sudo useradd --system --home /var/lib/komaros --shell /usr/sbin/nologin komaros
sudo install -d -o komaros -g komaros -m 0750 /var/lib/komaros
sudo install -m 0755 komarosd komaros /usr/local/bin/
sudo install -m 0644 packaging/systemd/komarosd.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now komarosd
```

## First start

- The daemon writes `bootstrap-credentials.txt` in `/var/lib/komaros` with a
  random admin password (or use `KOMAROS_ADMIN_PASSWORD` before the first start).
- The panel binds to `127.0.0.1:8080` by default. Log in, change the password,
  delete the credentials file.
- `komaros doctor` reports configuration, database, backends, hardware and tools.

## Configuration

Edit `/var/lib/komaros/komaros.toml` (validated on save through the API) and
restart for bind/backend changes:

```bash
sudo systemctl restart komarosd
```

For remote access without exposing the panel publicly:

```bash
sudo tailscale up --hostname komaros
```

Either set `server.tailscale_bind = true` (listens on all interfaces, still
authenticated) or keep loopback and use `tailscale serve` / an SSH tunnel / a TLS
reverse proxy. Never port-forward the panel to the Internet without TLS and
authentication.

## Reverse proxy example (nginx, TLS)

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_buffering off;          # keep SSE streaming smooth
    proxy_read_timeout 600s;
}
```

## Backups

```bash
komaros backup                # configuration + database + secrets + skills
komaros backup --models       # also weights
```

Restore with `komaros restore <zip> --yes`; the daemon keeps a pre-restore copy.
Schedule it with cron/systemd and copy archives off the machine.

## Upgrade and uninstall

```bash
sudo ./packaging/server/upgrade.sh komaros-server-0.2.0-x86_64.tar.gz
sudo ./packaging/server/uninstall.sh            # keeps data
sudo ./packaging/server/uninstall.sh --purge    # deletes data after typed confirmation
```

## Isolation

The unit runs as `komaros` with `NoNewPrivileges`, `ProtectSystem=full`,
`ProtectHome=read-only` and write access limited to `/var/lib/komaros` and logs.
Tool calls that need root (packet capture, installs, drivers) are executed by the
daemon only after ADMIN/ROOT authorisation and confirmation; they are not granted
by the unit itself. For stronger isolation run tools with `sandbox: "bwrap"`.

## API

```bash
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8080/v1/models
```

Create a token in the panel (API page) — it is shown once. See `docs/API.md`.
