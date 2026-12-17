# Troubleshooting

## API not reachable from LAN

- `systemctl status komaros-api`; `journalctl -u komaros-api -n 100`.
- Check `/etc/komaros/server.toml`: `[server] bind = "0.0.0.0"`, `port = 8080`.
- `ss -ltnp | grep 8080`; `nft list ruleset` — installer accepts 8080 from
  RFC1918 networks only. Do not expose it to the Internet.
- Test locally: `curl http://127.0.0.1:8080/healthz`.

## CPU Chat unavailable

- `systemctl status komaros-ai-cpu`; `journalctl -u komaros-ai-cpu -n 200`.
- Check the model file and checksum in `/var/lib/komaros/models/` (primary
  Qwen3-1.7B) or `/opt/komaros/models/` (bundled 0.6B fallback).
- `curl http://127.0.0.1:8082/v1/models` must list `qwen3-1.7b-instruct`
  (or `qwen3-0.6b-instruct` if the fallback was selected).
- On first start after 0.3.6 the engine downloads and SHA-256-verifies the
  1.7B model into `/var/lib/komaros/models/`; chat endpoints return HTTP 503
  with `downloading model ...` until it is ready. Without internet the bundled
  0.6B model is used as an offline fallback. `allow_mock` is off by design: a
  missing model returns an error, not fake answers.
- `journalctl -u komaros-ai-cpu -n 100` shows download progress/fallback
  messages; `/run/komaros/ai-cpu-state.json` holds the active model and
  acceleration.
- The service user needs write access to `/var/lib/komaros/models` and the
  unit must include `ReadWritePaths=/var/lib/komaros/models` (shipped in
  0.3.6). `sudo rasctl ...` is not needed; `systemctl restart komaros-ai-cpu`
  resumes interrupted downloads.

## GPU Chat reports CPU fallback

- `GET /api/v1/system/gpu` and `cat /run/komaros/ai-gpu-state.json`.
- `vulkaninfo --summary`: without a non-software AMD/Intel device, or without
  `/opt/komaros/llama-vulkan/llama-server`, CPU fallback is the correct,
  truthful state. R5 M330 does not use ROCm.
- Never change the state file to `vulkan` manually; the API would then
  misreport acceleration.

## Battery fields show null

The Lenovo EC exposes only what the kernel driver publishes. Some batteries do
not provide `power_now`, `temp`, `cycle_count` or `time_to_full_now`; those
fields are listed in `unavailable` and the panel shows `n/a`.

## Display panel is blank

- `systemctl status komaros-display`; `journalctl -u komaros-display`.
- The service runs on `/dev/tty1`. Switch with `Ctrl+Alt+F1`.
- `display.py` reads `/run/komaros/hardware-state.json` and
  `/run/komaros/battery-state.json`; check the monitor and battery services.
- No X11/Wayland is required or installed on the target.

## Code execution rejected

- `POST /api/v1/code/run` returns 422 when `/usr/bin/bwrap` is missing; install
  `bubblewrap`. It returns 400 for unsupported languages/oversized code.
- Check `GET /api/v1/code/jobs/{id}` for stdout/stderr/exit code.
- Unprivileged user namespaces must be enabled in the kernel
  (`/proc/sys/kernel/unprivileged_userns_clone` on some kernels; Debian 13
  default allows them).

## Console, login and ACPI BIOS errors

- `ACPI BIOS Error (bug): Could not resolve symbol [\_SB.PCI0.GFX0.DSM.ECR1]`
  comes from the old Lenovo firmware and is harmless. The installed GRUB
  command line uses `quiet loglevel=3` (suppresses it on the console; still in
  `journalctl -k`). If you installed an older release, 0.3.4 updates the line
  in postinst or run:
  `sudo sed -i 's/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="quiet loglevel=3"/' /etc/default/grub && sudo update-grub`.
- tty1 runs the status panel. Press `q` or Ctrl+C to close the panel and get a
  normal login prompt on tty1; logging out returns to the panel. `Ctrl+Alt+F2`
  switches to the `getty@tty2` emergency console; `Ctrl+Alt+F1` returns.
- First-boot audit output goes to the journal, not the console:
  `journalctl -u komaros-firstboot-server -b`.

## GPU not used / no GPU acceleration

- Run `komaros drivers` and `vulkaninfo --summary`. The panel shows real names
  (`Intel HD Graphics 5500`, `AMD Radeon R5 M330`); `llvmpipe` means software
  Vulkan and correctly remains `cpu_fallback`.
- `/dev/dri/renderD128` and `renderD129` are `root:render 0660`. 0.3.6 adds
  `komaros` and sudo administrators to the `render` group and sets
  `SupplementaryGroups=video render` on the AI/API/monitor units. After the
  update, existing admin shells need a new login (or `newgrp render`) before
  `vulkaninfo` works as that user; the systemd services already have the group.
- Check access with `ls -l /dev/dri/renderD*` and
  `sudo -u komaros head -c 0 /dev/dri/renderD128` (must not say permission
  denied); `journalctl -u komaros-ai-gpu` should then show the Vulkan device.
- The Vulkan engine binary must exist at
  `/opt/komaros/llama-vulkan/llama-server`; check
  `systemctl status komaros-ai-gpu` and `/run/komaros/ai-gpu-state.json`
  (`reason` explains a fallback).
- Missing firmware/Vulkan packages: `sudo komaros drivers --install` (bundled
  packages work offline; apt-get update is only attempted if a package is
  missing).
- The Radeon R5 M330 (GCN 1.0 mobile) may not expose usable Vulkan even with
  firmware; Intel HD 5500 via Mesa ANV is used when available.

## Update check fails

- `systemctl status komaros-updater.service`; test manually with
  `sudo komaros update --check` (auto-detects `/etc/komaros/server.toml`) or
  `sudo komaros update --install` to check, download, verify and install.
- Check DNS/HTTPS from the laptop (`curl -I https://api.github.com`). A test
  network that intercepts TLS will fail certificate validation; KomarOS never
  disables TLS validation.
- Signed manifests are required; unsigned releases are refused. Server Edition
  only considers `server-v*` releases and publishes `update-manifest.json`
  plus `.sig` next to the `.deb` and ISO.
- Check `/var/lib/komaros/update-status.json`, `/var/lib/komaros/update-history.jsonl`
  and `journalctl -u komaros-updater.service -u komaros-api.service`.

## Installer / GRUB

- Installer logs: `~/.local/state/komaros/logs` is not present in the minimal
  live environment; use `journalctl -b` and `/var/log/calamares` or the
  Calamares session log under `/root/.cache/calamares/`. Add `calamares --debug`
  is already used by the live installer session.
- UEFI: check `/sys/firmware/efi`; BIOS: GRUB is installed to the disk MBR.
- If `grub-install` returns exit code 1, inspect the Calamares session log for
  the first error line. Server 0.3.3+ ships `/etc/calamares/modules/mount.conf`,
  which mounts `/proc`, `/sys`, `/dev`, `/run`, `/dev/pts` and `efivarfs` in the
  target chroot. Without those mounts `grub-install` reports
  `cannot find a device for /boot/efi (is /dev mounted?)`.
