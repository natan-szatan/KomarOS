# First boot

First boot configures a freshly installed system without downloading models.

## When it runs

`komaros-firstboot.service` runs once after `komaros.service` when
`/var/lib/komaros/.firstboot-done` does not exist. It takes over tty1, so the
login prompt does not appear behind the wizard. On a headless install it runs
non-interactively and writes the marker.

## Steps

1. Show version, slogan and measured hardware (CPU, RAM, GPU).
2. Language and timezone (defaults from the installer/calamares).
3. Network interfaces and addresses; no automatic reconfiguration.
4. GPU detection and driver state; a plan is shown, nothing is installed.
5. AI backend selection (Ollama, llama.cpp, Pithos, mock) with reachability.
6. Optional GGUF import from a path; no model is downloaded.
7. If no backend is reachable and no model is configured, the deterministic mock
   backend is selected so the panel is usable; the text says so.
8. Write `/etc/komaros/komaros.toml` and verify:
   - database opens,
   - panel `/healthz` state,
   - paths exist.
9. Write `/var/lib/komaros/.firstboot-done`.

## What it does not do

- It does not download multi-gigabyte models.
- It does not install GPU drivers.
- It does not change network configuration.
- It does not claim the panel is ready if `/healthz` does not answer.

## Manual run

```bash
sudo komaros firstboot --force
sudo komaros firstboot --yes --backend ollama --model /data/model.gguf
```

The wizard is terminal-based; the graphical Calamares installer already handles
locale, keyboard, user, password, hostname, timezone and partitioning.

## Configuration

The daemon reads `/etc/komaros/komaros.toml` (override with `KOMAROS_CONFIG`).
Data lives in `/var/lib/komaros`, logs in `/var/log/komaros`. The service runs as
the unprivileged `komaros` user.

## After first boot

- Log in to `http://127.0.0.1:8080` as the user created by the installer
  (application installs use the `admin` account with a generated password).
- Import a model or connect Ollama in **Models**.
- Review **GPU** before installing a driver.
- Configure Tailscale in **Network** if remote access is needed.
