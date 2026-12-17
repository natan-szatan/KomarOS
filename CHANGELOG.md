# Changelog

All notable changes to KomarOS are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
semantic versioning once a stable release exists.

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
