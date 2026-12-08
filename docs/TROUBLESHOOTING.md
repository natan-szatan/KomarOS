# Troubleshooting

## The panel says "no model selected"

Install and activate a model:

```bash
komaros models import /path/model.gguf
komaros models activate model-name --backend local
# or, with Ollama running:
komaros models pull llama3.1:8b
komaros models activate llama3.1:8b --backend ollama
```

`komaros doctor` shows which backends are reachable and how many models each has.

## 401 immediately after a restart

Session tokens are kept in memory and are intentionally invalidated by a restart.
Log in again, or create an API token (`POST /api/tokens`) for scripts. A stored
CLI token from the previous process is stale; `komaros login` refreshes it.

## Ollama is unreachable

- `ollama serve` running? `curl http://127.0.0.1:11434/api/tags`.
- Endpoint in `komaros.toml` matches (WSL users often need the Windows host IP).
- Docker Ollama needs a published port and `OLLAMA_HOST=0.0.0.0`.

## Pithos refuses to start

The adapter reports the exact preflight failure. Common ones:

- `lfm3-next` not built or not on the path (`make lfm3` in Pith_OS).
- `tokenizer.bin` missing next to the executable (the engine locates it via
  `/proc/self/exe`).
- The GGUF is LFM2.5: the HTTP server exists for LFM3 only; use the local chat or
  another backend.
- CPU lacks AVX2/FMA/F16C, or Secure Boot blocks the bare-metal image.
- Port 8081 already in use.

## No GPU / VRAM reported

- Windows: `nvidia-smi` must be on PATH. Without it the GPU is listed from CIM with
  `problem: telemetry unverified` and no CUDA backend.
- WSL: NVIDIA drivers belong to Windows; install `nvidia-smi` inside WSL only via
  the Windows driver package.
- AMD Linux: install `rocm-smi` for telemetry; without it the card cannot be
  scheduled.
- The scheduler will use CPU and say why.

## Architecture map is empty or misses modules

- The path must be a directory; the endpoint returns an error for a file.
- Vendor/build directories are skipped by design (`.git`, `target`,
  `node_modules`, `dist`, …).
- Unresolved imports are omitted instead of being invented. Check
  `validation` and the `index` counts in the response.
- Very large repositories are capped at 20 000 files.

## Tool execution fails

| Error | Meaning |
| --- | --- |
| `not installed` (422) | binary not on PATH; install the package or a profile |
| `permission denied` (403) | effective level too low, or a missing confirmation |
| `unknown sandbox` | only `none`, `bwrap`, `docker` are supported |
| `docker is not installed` | the sandbox was requested but is unavailable |
| timeout | raise `timeout_secs` or narrow the command |

Raw commands always require ROOT and `RUN-RAW-COMMAND`; use catalog tools when
possible.

## Agent job stuck or cancelled

Cancellation is cooperative: the job is marked `cancelling`, and the in-flight
model call finishes before the next boundary. If the backend hangs, the request
timeout applies. Check `GET /v1/jobs/{id}` events for the last stage.

## PDF/OCR unsupported

- PDF text needs `pdftotext` (poppler-utils).
- OCR needs `tesseract` plus a language pack (`tesseract-ocr-pol`).
- Image analysis needs a multimodal model; the error explains which is missing.

## Installer

- `execute` refuses non-Linux hosts except for `--dry-run`.
- A disk containing `/` is refused outright.
- The wizard requires typing the exact device path; non-interactive installs need
  the `WIPE-<device>` token from the plan.
- The target needs network access because the base system is installed with
  `debootstrap`.

## ISO builds fail

The scripts check for `lb`, `debootstrap`, `mksquashfs`, `xorriso`,
`grub-mkrescue`. Install `live-build debootstrap squashfs-tools xorriso
grub-pc-bin grub-efi-amd64-bin mtools dosfstools`. Builds need root and network
and can take a long time; they are not run on Windows/macOS.

## Port already in use / second daemon

```
KomarOS: cannot bind 127.0.0.1:8080: ...
```

Change `server.port` or stop the other process. A stale `komarosd.lock` is
detected by PID; if the PID was reused by an unrelated process, delete the lock
after confirming no daemon is running.

## SQLite "database is locked"

Only one daemon should own the database. The connection uses WAL and a 5 s busy
timeout. Stop duplicate instances (the lock check normally prevents them).

## Polish characters look wrong in the Windows console

The daemon prints UTF-8 but `cmd.exe` may use CP1250. Use Windows Terminal or
`chcp 65001`. The web panel is unaffected.

## Remote access

The daemon has no TLS. Use Tailscale (encrypted) or a TLS reverse proxy; keep
`require_auth = true`. Setting `server.tailscale_bind = true` listens on all
interfaces; the API stays authenticated.

## Logs and audit

- `GET /v1/system/logs?limit=500` or `<data>/logs/komaros.log`
- `<data>/logs/audit.jsonl` and `GET /v1/system/audit`
- `komaros doctor` for a one-shot diagnosis
