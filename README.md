<p align="center">
  <img src="assets/branding/logo/komaros-horizontal.png" alt="KomarOS" width="420">
</p>

<p align="center"><strong>LOCAL AI • OFFLINE FIRST</strong></p>

# KomarOS

Local AI operating system. An offline-first AI platform with agents, tools,
system management and secure automation. KomarOS runs as a self-hosted daemon
with a web panel and a command line, and ships as a Debian-based Live ISO, a
graphical installer and a plain Debian package.

The system does not send prompts, files or telemetry to a cloud service. Models
run on your hardware; the panel binds to `127.0.0.1` by default.

## Features

- **Local AI runtime** — Ollama, llama.cpp and an OpenAI-compatible API surface.
  A missing model returns an explicit error (no automatic mock answers).
- **KomarOS Server Edition** — headless Debian 13 build for the Lenovo G50-80
  with a LAN API, separate CPU/GPU engines, battery manager, sandboxed code
  runner and a TTY status panel; see `docs/server/README.md`.
- **Agents** — planning, task execution, cancellation, per-agent scopes and an
  audit trail. An agent cannot claim success without evidence from a workspace.
- **Code intelligence** — repository map, search and controlled edits.
- **Permissioned tools** — every tool declares `READ_ONLY`, `USER` or `ROOT`;
  `ROOT` operations require an explicit confirmation token and are audited.
- **System management** — hardware, GPU, disks, network, power, backup and
  restore, all measured rather than assumed.
- **Web panel** — login, dashboard with live hardware data, models, agents,
  sessions, code, tools, network, security and settings.
- **Linux distribution** — Live ISO, Calamares installer, Plymouth and GRUB
  branding, first-boot setup and systemd services.
- **Signed updates** — GitHub Releases with an Ed25519-signed manifest, verified
  checksums, health check and rollback.

## Architecture

```
komarosd (Rust, systemd service)
├── komaros-core      config, paths, errors, version, auth primitives
├── komaros-store     SQLite, migrations, FTS5, secrets at rest
├── komaros-ai        model manager, backends, OpenAI-compatible API
├── komaros-agents    planner, executor, scopes, cancellation
├── komaros-code      repository map, search, edits
├── komaros-tools     tool catalogue, permissions, audit, sandbox
├── komaros-sys       hardware, GPU, disks, services, backup, updates
├── komaros-server    HTTP API, auth, embedded panel
├── komaros-cli       `komaros` command line, first boot, MOTD, updates
└── komaros-installer disk planning and full-system installation
```

| Path | Content |
| --- | --- |
| `/usr/bin/komarosd`, `/usr/bin/komaros` | daemon and CLI |
| `/etc/komaros/komaros.toml` | configuration (group-writable by `komaros`) |
| `/var/lib/komaros` | database, secrets, models, skills, backups |
| `/var/log/komaros` | daemon and audit logs |
| `/usr/share/komaros` | assets, GRUB theme, default configuration |

## Hardware requirements

| | Minimum | Recommended |
| --- | --- | --- |
| CPU | x86_64, 4 cores | 8 cores with AVX2 |
| RAM | 8 GB | 16 GB or more |
| Disk | 20 GB | 60 GB (models grow) |
| GPU | optional | NVIDIA (Pascal or newer) or AMD with ROCm |

CPU-only operation is supported. The scheduler reports which backend it selected
and why.

## Supported systems

- Debian 12 (bookworm) and derivatives — packages, Live ISO, installer.
- Windows 10/11 x86_64 — development and application use.


Secure Boot is not supported: the shipped kernel and modules are unsigned.

## Installation

### Debian package (existing system)

```bash
sudo apt-get install ./komaros_0.1.0_amd64.deb
sudo systemctl status komaros
komaros doctor
```

The package creates the `komaros` service user, installs the default
configuration only if none exists, enables the services and starts the daemon
outside chroot installs. On first start the panel offers first-run
administrator registration; no random password is written.

### ISO

- `KomarOS-Live-x86_64.iso` — runs from USB/RAM, does not write disks.
- `KomarOS-Installer-x86_64.iso` — boots into Calamares and installs a complete
  system.

Write the image to a USB stick with `dd` or a similar tool and disable Secure
Boot in the firmware. The live session never partitions a disk by itself.

## Running

```bash
komaros doctor                 # measured environment report
komaros firstboot --yes        # non-interactive setup on a headless system
komaros update --check
```

Open `http://127.0.0.1:8080/` and sign in with the bootstrap account.

## AI configuration

`/etc/komaros/komaros.toml`:

```toml
[ai]
default_backend = "ollama"
default_model = ""
context_size = 8192

[[ai.backends]]
id = "ollama"
kind = "ollama"
endpoint = "http://127.0.0.1:11434"
```

Models are never downloaded by the installer or the first-boot wizard. Import a
GGUF file or connect an existing server in **Models**.

## Model backends

| Backend | Compute | Notes |
| --- | --- | --- |
| Ollama | CPU, CUDA, ROCm | recommended default |
| llama.cpp server | CPU, CUDA, ROCm | OpenAI-compatible endpoint |
| Pithos CORE | CPU | requires AVX2, FMA, F16C |
| Mock | CPU | deterministic, for UI and tests only |

The panel shows the detected GPU, driver state and the supported compute
backends. It does not claim CUDA availability when `nvidia-smi` is missing.

## Updates

Updates come from GitHub Releases and are signed:

```bash
komaros update --check
komaros update --download
sudo komaros update --apply
sudo komaros update --rollback
```

The manifest must carry a valid Ed25519 signature; unsigned releases are refused.
`--apply` backs up the current binaries, installs the package, restarts the
service and rolls back automatically if `/healthz` does not answer. OS packages,
the kernel and GRUB are **not** updated by this mechanism — use `apt`.

See `docs/UPDATES.md` and `docs/GITHUB_RELEASES.md`.

## Security

- Argon2id password hashing, hashed API tokens, encrypted backend keys.
- The daemon listens on `127.0.0.1` unless the operator explicitly changes it.
- `ROOT` tools require a confirmation token and are audited.
- The installer refuses the running-system disk and requires `WIPE-<device>`.
- Installer finalisation removes the live account, its passwordless sudo rule and
  the live autologin.
- Report vulnerabilities privately; see `SECURITY.md`.

## Building from source

```bash
cargo build --release --workspace
packaging/debian/build-deb.sh
sudo packaging/iso/build-iso.sh
```

Building the `.deb` and the ISOs requires Debian 12 with live-build, Calamares
dependencies, xorriso and squashfs-tools. The full procedure, including QEMU
tests, is in `docs/BUILD_ON_DEBIAN.md`.

## Testing

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
scripts/iso/validate-iso.sh dist/iso/KomarOS-Live-x86_64.iso
```

The suite covers configuration, SQLite and FTS5, model management, agents, code
intelligence, tool permissions and audit, hardware detection, backup/restore,
the HTTP API, the installer plan and the update signature path.

## Project status

KomarOS is an early project. The daemon, CLI, panel and installer tooling are
usable; the distribution images are built and validated by CI on every release.
Features that are not implemented are listed under known limitations instead of
being described as finished.

## Known limitations

- Secure Boot is not supported (unsigned kernel and modules).
- Disk encryption (LUKS) is not implemented.
- Btrfs is not offered by the installer until subvolume and rollback handling is
  tested.
- OS-level updates are handled by `apt`; the application updater does not touch
  the kernel or the bootloader.
- GPU driver installation is planned and audited, but not automatic.
- The Live ISO boot menu is generated by live-build; the KomarOS GRUB theme is
  applied to installed systems.
- Models are not bundled. A machine without a model runs the mock backend.

## License

MIT — see `LICENSE`. Third-party components and their licenses are listed in
`docs/LICENSES.md` and `docs/AUDIT.md`. The people and tools behind the project
are listed in `CONTRIBUTORS.md`.
