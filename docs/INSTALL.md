# Installation

## Platforms

| Platform | Daemon + panel | Tooling | Installer | ISO builds |
| --- | --- | --- | --- | --- |
| Linux x86_64 (Debian/Ubuntu/Kali) | yes | full (apt/dnf/pacman) | yes (live ISO) | yes (build host) |
| Windows 10/11 | yes | catalogue detection, most CLI tools, no apt | plan only | no |
| macOS | build expected, not tested here | partial | plan only | no |

The installer refuses to write disks outside Linux. USB/desktop/installer ISO
scripts need a Debian build host with `live-build`; they are not run on Windows.

## From source

Requirements:

- Rust 1.80+ and a C toolchain (MSVC on Windows; `build-essential` on Linux)
- Git
- optional: Ollama, `tesseract-ocr`, `pdftotext` (poppler), `bwrap`/`docker` for sandboxing

```bash
git clone <this repository> komaros
cd komaros
cargo build --release
./target/release/komaros init
./target/release/komaros serve
```

First start:

1. Open `http://127.0.0.1:8080/`; the panel offers **Utwórz konto administratora** (first-run registration) and signs you in. Set `KOMAROS_ADMIN_PASSWORD` before the first start only for unattended installs.
2. Open **Models**, import a GGUF or pull from Ollama, then **Activate** it. A bundled CPU model is available on the live/installer ISO.

## Data locations

| Platform | Default |
| --- | --- |
| Linux | `$XDG_DATA_HOME/komaros` or `~/.local/share/komaros` |
| Windows | `%APPDATA%\KomarOS` |
| macOS | `~/Library/Application Support/KomarOS` |
| Override | `KOMAROS_HOME=/path` |

Layout: `komaros.toml`, `komaros.db`, `secrets.enc`, `secrets.key`, `models/`,
`skills/`, `plugins/`, `workspace/`, `cache/`, `logs/`, `backups/`, `files/`.

Set `KOMAROS_HOME` before `init` to keep a portable installation on a USB stick.

## Configuration (`komaros.toml`)

Defaults are written on first start. Important sections:

```toml
edition = "server"            # usb | desktop | server | installer | dev
language = "pl"
timezone = "Europe/Warsaw"

[server]
bind = "127.0.0.1"
port = 8080
tailscale_bind = false
request_timeout_secs = 600
rate_limit_per_minute = 240
openapi_enabled = true

[ai]
default_backend = "ollama"
default_model = ""
compute_mode = "AUTO"         # CPU_ONLY | GPU_ONLY | HYBRID | AUTO
context_tokens = 8192
max_tokens = 1024
temperature = 0.7
keep_alive_secs = 300

[agents]
enabled = true
max_parallel = 4
max_agents = 15
require_review_for_code = true
enable_hooks = false

[tools]
default_level = "USER"
max_output_bytes = 524288
default_timeout_secs = 300
sandbox_mode = "none"         # none | bwrap | docker (per call)

[hardware]
sample_interval_secs = 5
cpu_threads = 0               # 0 = auto
reserve_ram_mb = 1024
max_temperature_c = 95

[power]
normal_percent = 60
saver_percent = 40
conserve_percent = 25
critical_percent = 15
shutdown_percent = 0          # 0 disables automatic shutdown
unload_models_on_critical = true

[security]
require_auth = true
session_ttl_hours = 72
max_login_attempts = 8
lockout_minutes = 15
agent_default_level = "USER"
max_agent_level = "ADMIN"

[search]
provider = "duckduckgo"
allow_private_networks = false

[tailscale]
hostname = "komaros"
enabled = false
```

Backend entries:

```toml
[[ai.backends]]
id = "ollama"
kind = "ollama"
enabled = true
endpoint = "http://127.0.0.1:11434"

[[ai.backends]]
id = "llamacpp"
kind = "openai"
enabled = true
endpoint = "http://127.0.0.1:8082"

[[ai.backends]]
id = "pithos"
kind = "pithos"
enabled = true
endpoint = "http://127.0.0.1:8081"
binary = "/opt/pithos/lfm3-next"
model_path = "/var/lib/komaros/models/LFM3-1.7B-Q4_K_M.gguf"
api_key_env = "LFM_API_KEY"
```

API keys are read from the named environment variable first, then from the
encrypted store (`backend.<id>.key`). Never put keys in the TOML file.

Environment overrides: `KOMAROS_HOME`, `KOMAROS_BIND`, `KOMAROS_PORT`,
`KOMAROS_DEFAULT_BACKEND`, `KOMAROS_DEFAULT_MODEL`, `KOMAROS_COMPUTE_MODE`,
`KOMAROS_REQUIRE_AUTH`, `KOMAROS_TAILSCALE`, `KOMAROS_MOCK=1`,
`KOMAROS_ADMIN_PASSWORD`, `KOMAROS_UPDATE_FEED`, `KOMAROS_LOG`.

## Running as a service

```bash
sudo ./packaging/server/install.sh            # Debian/Ubuntu, systemd
journalctl -u komarosd -f
```

The unit runs as the unprivileged `komaros` user with `ProtectSystem=full` and
write access only to `/var/lib/komaros`. Tailscale traffic reaches the panel
only if you set `server.tailscale_bind = true` (listens on all interfaces) or put
a reverse proxy in front. Authentication stays mandatory.

## Connecting a model

- **Ollama:** install Ollama, `ollama serve`, then `komaros models pull <name>`
  and `komaros models activate <name> --backend ollama`.
- **llama.cpp:** start `llama-server -m model.gguf --port 8082`, set the backend
  endpoint, then the model id reported by `/v1/models`.
- **Pithos:** build LFM3 as described in `docs/AI_ENGINE.md`.
- **Vision:** use a multimodal model (for example `llava` or `qwen2.5-vl` in
  Ollama). OCR works independently with tesseract.

## Updating

- Server: `sudo ./packaging/server/upgrade.sh <release.tar.gz>` (backs up config
  and database first).
- Any platform: `komaros backup`, then replace binaries; the database migrates
  forward automatically.
- Update feed: set `KOMAROS_UPDATE_FEED` to a JSON feed and use **Updates**.

## Verification after install

```bash
komaros doctor
curl -s http://127.0.0.1:8080/healthz
```
