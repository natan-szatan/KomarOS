# Changelog

All notable changes to KomarOS are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
semantic versioning once a stable release exists.

## [0.3.8] - 2026-12-18

### Fixed

- **TTY monitor stayed open while a task was active:** the new task/queue
  block called a helper named `pct_text`, but the battery block defined a local
  variable with the same name, causing `UnboundLocalError` on the first active
  task and exiting `display.py` to the tty1 login prompt. Renamed the helper to
  `format_pct`; the panel now stays up and shows the current task, queue,
  stage/progress and next queued task. Verified live with an active job and a
  second queued job.

## [0.3.7] - 2026-12-18

### Fixed

- **Server monitor now shows the real task queue and current task:** the API
  publishes `/run/komaros/jobs-state.json` every second from the SQLite jobs
  table, including queued/running jobs, per-backend (`cpu`/`gpu`) queue size,
  current job, task text, stage and progress. The agent workers merge that data
  into `/run/komaros/agents/{cpu,gpu}.json` heartbeats (and read the real engine
  model name instead of a hard-coded one). The tty1 panel (`display.py`) adds a
  prominent `ZADANIA / KOLEJKA` block near the top with the current task,
  queue size, running count and next queued task; each AGENT block shows its
  task, queue, stage, progress and job id. The panel reloads itself after an
  in-place package update without restarting a tty1 login.
- **Real queueing for agent tasks:** `POST /v1/agents/run` jobs remain in the
  `queued` state while the configurable `agents.max_parallel` execution slots
  are busy (one on the Server default), then start in order; the queue is
  visible in the monitor, `/api/v1/agents`, `/v1/system/status`,
  `/api/v1/system` and `/api/v1/agents/tasks`. Jobs left queued/running by a
  previous API process are marked failed with `interrupted by service restart`
  on startup so stale work never appears permanently in the queue.
- **API/web consistency:** `/api/v1/agents` exposes `queue`, `running`,
  `current_task`, `current_job`, `current_stage`, `current_progress` and jobs;
  the web Dashboard shows the current task in the queue card; the Tasks table
  shows the task text; the Agents form now sends the selected agent/team in the
  `agents` field the API expects (the API also accepts `agent`/`team` and an
  optional `backend: "cpu"|"gpu"`).

## [0.3.6] - 2026-12-18

### Fixed

- **CPU AI engine repair (Qwen3-1.7B-Instruct Q4_K_M):** the weak bundled
  Qwen3-0.6B model is replaced as the primary CPU/GPU model by
  `qwen3-1.7b-instruct` (1.28 GB, SHA-256 pinned), downloaded once into
  `/var/lib/komaros/models/` with `flock` serialization, resume (`curl -C -`)
  and a readable HTTP 503 while loading. The bundled 0.6B model remains an
  offline fallback and is recorded honestly in `ai-*-state.json`.
- **Context overflow fixed:** default context raised from 2048 to 4096 tokens
  (`--parallel 1`), chat requests are measured with the real model tokenizer
  via llama.cpp `/apply-template` + `/tokenize`, output tokens are reserved,
  old turns are replaced with a short Polish fact-preserving summary, and an
  oversized single message returns HTTP 400 with the token/context numbers
  instead of backend HTTP 502. 8192 context was also tested (see
  `CPU_AI_REPAIR_REPORT.md`).
- **Repetition and prompt fixes:** llama.cpp now receives repetition/presence/
  frequency penalties (`repeat_penalty 1.05`, `repeat_last_n 128`,
  `presence_penalty 0.1`, `frequency_penalty 0.1`, `temperature 0.3`,
  `top_p 0.8`, `top_k 20`); a concise Polish default system prompt is injected
  only when the client sends none; Qwen3 hidden thinking stays disabled
  (`--reasoning off --jinja`); model aliases and agent heartbeats report the
  real model name.
- **Token streaming for Server chat API:** `POST /api/v1/chat/cpu` and
  `/api/v1/chat/gpu` now support `stream: true` and emit OpenAI-compatible SSE
  chunks (in addition to `/v1/chat/completions` streaming).
- **GPU Vulkan render-node access:** `komaros`, sudo administrators and
  Calamares-created users are added to the `render` group; the AI/API/hardware
  monitor units get `SupplementaryGroups=video render`; model downloads are
  allowed by `ReadWritePaths=/var/lib/komaros/models`. AI engine memory caps
  raised to 3072M for the 1.7B model at 4096 context.
- **Regression suite:** added `scripts/tests/cpu_ai_regression.py` with 100
  real-model tests (20 technical, 20 typos, 10 math, 10 programming with
  code execution/C compilation, 10 Linux, 10 hardware, 10 multi-turn, 10
  safety) and explicit merytoryczne criteria, plus `CPU_AI_REPAIR_REPORT.md`
  with audit findings and measured results.

## [0.3.5] - 2026-12-17

### Fixed

- **AC power lifts every battery restriction immediately:** plugging in the
  charger now forces the effective profile to `normal` regardless of the
  battery percentage (even at 5%), starts both AI engines
  (`komaros-ai-cpu`, `komaros-ai-gpu`) and the background services
  (`komaros-agent-gpu`, `komaros-agent-cpu`, `komaros-code-runner`), cancels
  any scheduled shutdown and removes CPU/GPU restrictions. The eight battery
  bands and hysteresis apply only while running on battery; unplugging at a
  low percentage reapplies them immediately.
- The tty1 panel shows `pełna moc, bez ograniczeń` while AC is connected and
  the normal threshold line only on battery.

## [0.3.4] - 2026-12-17

### Fixed

- **Clean boot console and working TTY login:** `komaros-firstboot-server`
  logs only to the journal (no longer floods tty1), and the installed GRUB
  command line uses `quiet loglevel=3` so harmless Lenovo ACPI BIOS errors are
  not printed on the console (still available in the journal). The tty1 status
  panel now runs under `/usr/lib/komaros/tty1.sh`: pressing `q` or Ctrl+C
  closes it and starts a normal login prompt on tty1; logging out returns to
  the panel. `getty@tty2` is enabled as an emergency console (`Ctrl+Alt+F2`)
  and the panel footer shows the shortcuts.
- **GPU detection fixed:** `lspci -mm` parsing used the vendor field as the
  GPU name, so the panel showed only "Intel Corporation" and "Advanced Micro
  Devices" with 0 MB. It now shows real devices such as "Intel HD Graphics
  5500" and "AMD Radeon R5 M330", their kernel driver and available VRAM, and
  only claims Vulkan when a hardware Vulkan device actually matches (llvmpipe
  is ignored).
- **Vulkan GPU engine binary bundled:** the pinned `llama.cpp` Vulkan server
  (`b13171`, SHA-256 checked) is shipped at
  `/opt/komaros/llama-vulkan/llama-server`; `komaros-ai-gpu` now selects
  Vulkan on machines with a real GPU (e.g. Intel HD 5500) instead of always
  falling back to CPU. If no usable Vulkan device is present it still reports
  `cpu_fallback` honestly and the panel shows the reason.
- **GPU drivers/firmware bundled and installable:** the Server ISO now includes
  `firmware-intel-graphics` and `firmware-misc-nonfree` in addition to
  `firmware-amd-graphics`, WiFi/Ethernet firmware, `mesa-vulkan-drivers`,
  `vulkan-tools`, `libvulkan1` and `clinfo`. New `komaros drivers` command
  shows detected GPUs, kernel drivers, backends and firmware package status;
  `sudo komaros drivers --install` installs the Debian Intel/AMD Vulkan and
  firmware packages (offline-first, apt update only if a package is missing).
- **Server Edition self-update works:** the release workflow now publishes a
  signed `update-manifest.json` and `.sig` (Ed25519) next to the Server .deb
  and ISO; Server config uses `tag_prefix = "server-v"` so desktop releases
  are ignored. New `sudo komaros update --install` performs check, download,
  signature/checksum verification and installation in one step; on Server it
  restarts `komaros-api`, both AI engines and supporting services, verifies the
  new version from `/healthz`, and supports `sudo komaros update --rollback`.
  `sudo komaros update` now auto-detects the Server configuration/data
  directory without extra environment variables. The panel displays update
  availability. Future Server releases can be installed without reinstalling
  the ISO.

### Changed

- Build workflow fetches the CPU and Vulkan llama.cpp servers before building
  packages, installs `/opt/komaros/llama-vulkan` in the `komaros` package,
  writes `/usr/share/komaros/VERSION` from the package version, and removes
  build-time `.deb`/installer staging from the live squashfs to stay strictly
  below the 2 GiB GitHub asset limit.
- Server package post-install updates older installations' GRUB command line
  (`quiet loglevel=3`) and enables `getty@tty2`.
- GPU driver plans now use Debian 13 package names and work offline when the
  bundled packages are already installed.

## [0.3.3] - 2026-12-17

### Fixed

- Server ISO now ships the Calamares `mount.conf` (plus `fstab.conf`,
  `machineid.conf`, `grubcfg.conf`, `initramfs.conf`, `umount.conf`). Debian's
  `calamares` package does not include default module configuration, so the
  `mount` module previously ran without extra mounts: the target chroot had no
  `/proc`, `/sys`, `/dev`, `/run`, `/run/udev`, `/dev/pts` or `efivarfs`.
  `grub-install` therefore failed with exit code 1 ("cannot find a device for
  `/boot/efi` (is /dev mounted?)"), and EFI boot entry registration could not
  work. With `extraMounts` restored, the same grub-install command finishes
  successfully in a UEFI QEMU test.
- Server ISO validator now requires `mount.conf` and checks that it contains
  the proc, sysfs, /dev, /run, /run/udev, /dev/pts and efivarfs mounts.

## [0.3.2] - 2026-12-17

### Fixed

- Server ISO now includes GRUB tools and modules in the target filesystem:
  `grub2-common` (`grub-install`, `grub-mkconfig`), `grub-efi-amd64-bin`
  (`/usr/lib/grub/x86_64-efi`), `grub-pc-bin` (`/usr/lib/grub/i386-pc`),
  `os-prober`, `efibootmgr` and `mtools`. Calamares bootloader installation
  previously failed with exit code 127 because `grub-install` was missing.
- Added `util-linux-extra` so Debian 13's `hwclock` command exists for the
  Calamares `hwclock` module (it was split out of `util-linux` in trixie).
- Server ISO validator now explicitly checks `grub-install`, `grub-mkconfig`,
  `hwclock` and both EFI/BIOS module trees so a release cannot be built without
  them.
- Trimmed optional Server ISO packages (`tshark`, `fio`, `stress-ng`, `lynis`,
  `firmware-misc-nonfree`) so the image stays strictly below the 2 GiB GitHub
  release asset limit; the size guard now rejects an image of exactly 2 GiB.

## [0.3.1] - 2026-12-16

### Fixed

- The Server live ISO now masks the legacy desktop `komaros-firstboot`,
  `komaros.service`, `komaros-llama` and update units so the installer boots
  directly without a blocking first-boot wizard on tty1. Calamares finalize
  unmasks/enables only the Server Edition units.
- Branding version updated for the Server installer.

## [0.3.0] - 2026-12-16

### Added — KomarOS Server Edition

- Headless Debian 13 (trixie) Server Edition ISO with Calamares installer,
  no desktop environment and no display manager on the target system.
- Separate systemd services: `komaros-api`, `komaros-ai-cpu`, `komaros-ai-gpu`,
  `komaros-agent-cpu`, `komaros-agent-gpu`, `komaros-battery-manager`,
  `komaros-hardware-monitor`, `komaros-display`, `komaros-code-runner`,
  `komaros-tools`, `komaros-updater`, `komaros-firstboot-server`.
- Server API under `/api/v1`: GPU/CPU chat, images (analysis, honest
  unsupported generation), system hardware, independent agents, files,
  sandboxed code execution, battery policy/actions/events/WebSocket, tools,
  OpenAPI and self-contained docs.
- Battery manager with eight configurable levels, hysteresis, events,
  emergency shutdown with 120 s lead time, 30 s immediate shutdown, AC
  cancellation and 40% restore.
- TTY status panel (`display.py`) on tty1 without X11/Wayland.
- bubblewrap code sandbox with no network, resource/time limits and safe ZIP
  extraction.
- Server configs in `/etc/komaros/{server,ai-cpu,ai-gpu,battery,network,tools}.toml`.
- First-boot hardware audit (`lspci -nnk`, `lshw`, `dmidecode`, `sensors`,
  `lsblk`, power supply, GPU/Vulkan/OpenCL) and admin/API-token bootstrap.
- Optional REA adapter (MIT) and Kali tool-level configuration.

## [0.2.1] - 2026-12-12

### Fixed

- Live media now enables `komaros-llama.service` for the bundled Qwen3 model.
  The hook still checked the old Qwen2.5 filename, so the model server never
  started and the panel reported no loaded model.
- Disabled the automatic mock backend. A configuration without a reachable
  model now reports an error instead of answering with deterministic fake text;
  tests and demos opt in with `ai.allow_mock = true`.
- Live update checking runs from a watcher after login, waits for networking
  and repeats every six hours; the manual **KomarOS Live Update** entry remains
  available.

## [0.2.0] - 2026-12-11

### Added

- First-run administrator registration in the panel (`GET /api/auth/status`,
  `POST /api/auth/setup`). A fresh install no longer writes a random
  root-only password the desktop user cannot read.
- Bundled small CPU model: Qwen3-0.6B-Instruct Q4_K_M (Polish/English,
  Apache-2.0) and a CPU-only `llama.cpp` server at `127.0.0.1:8082`, with a
  `komaros-llama.service` unit and a visible **KomarOS Chat** launcher.
- `komaros-wallpapers`: picker for every wallpaper shipped with the system.
- `komaros-desktop-trust`: marks desktop launchers trusted at session start, so
  XFCE no longer shows the untrusted-launcher dialog.
- `komaros-install` and `komaros-installer-logs`: Calamares runs through a
  logging wrapper; failures show a dialog and keep the installer, session and
  kernel logs.
- Signed update manifests now include the Live ISO (`iso_url`,
  `iso_sha256`). The live updater downloads the newest image and verifies its
  SHA-256 before telling the user to write a new USB stick.
- Modern XFCE defaults: Arc-Dark, elementary XFCE icons, Noto Sans, a two-
  workspace Arc window theme, power manager and battery tray support.

### Changed

- Live startup opens the panel once so the administrator account is created
  before the user starts working.
- `.txt`, Markdown, JSON, CSV and log files open in Mousepad by default.
- The installer finalisation timeout was raised for slow disks and virtual
  machines.
- Documentation describes first-run registration instead of
  `bootstrap-credentials.txt`.

### Fixed

- The KomarOS wallpaper is applied to the real monitor names at session start,
  including outputs xfdesktop has not seen yet.
- Desktop launchers stay trusted after the squashfs/ISO copy changed their
  inodes.

## [0.1.2] - 2026-12-11

### Added

- `komaros-fetch-model`: downloads and imports a recommended small CPU-only
  model (Qwen2.5-0.5B-Instruct, Polish/English, Apache-2.0) in one command,
  plus a desktop entry.
- `komaros-live-update`: on live boot, checks for a newer release and offers to
  open the release page (a live image updates by downloading the new ISO).
- The live desktop launchers are marked trusted so XFCE runs them without the
  "untrusted application launcher" dialog.

### Changed

- The live updater now points at the project repository by default.

## [0.1.1] - 2026-12-09

### Fixed

- The LightDM login window is centred. The greeter expects `position = x y`
  (percentages); the previous `center` value failed to parse and the window was
  placed in the top-left corner.
- The XFCE wallpaper is applied on every monitor by a session-start helper
  (`komaros-wallpaper`), so the live desktop uses the KomarOS artwork.

## [Unreleased]

### Added

- Linux distribution pipeline: Debian 12 live-build images (`Live` and
  `Installer`), Calamares configuration and branding, Plymouth and GRUB themes.
- `CONTRIBUTORS.md`, which records the maintainer and the AI pair engineer that
  worked on the distribution pipeline under the maintainer's direction.
- Debian packages: `komaros` (daemon, CLI, panel, services) and
  `komaros-installer` (full-system installer), plus an AppImage build path.
- GitHub Releases update source with Ed25519-signed `update-manifest.json`,
  `komaros update --download/--apply/--rollback` and a health check with
  automatic rollback.
- First-boot setup, terminal MOTD and `komaros doctor` diagnostics.
- Branding: logo family, application and module icons, wallpapers, boot splash,
  installer artwork, web panel integration.

### Changed

- The updater refuses GitHub releases that are not signed; there is no bypass
  switch.
- Installer finalisation removes the live account, its passwordless sudo rule and
  the live autologin before the installed system boots.

### Security

- Update manifests are verified with Ed25519 before any download is installed.
- Full-system installs require an explicit confirmation token and refuse the
  running-system disk.

## [0.1.0] - 2026-12-08

### Added

- Initial public snapshot: local AI daemon, OpenAI-compatible API, agents, code
  intelligence, permissioned tools, web panel, CLI and Windows/Linux packaging.
