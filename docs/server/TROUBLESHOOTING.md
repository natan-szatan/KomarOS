# Troubleshooting

## API not reachable from LAN

- `systemctl status komaros-api`; `journalctl -u komaros-api -n 100`.
- Check `/etc/komaros/server.toml`: `[server] bind = "0.0.0.0"`, `port = 8080`.
- `ss -ltnp | grep 8080`; `nft list ruleset` — installer accepts 8080 from
  RFC1918 networks only. Do not expose it to the Internet.
- Test locally: `curl http://127.0.0.1:8080/healthz`.

## CPU Chat unavailable

- `systemctl status komaros-ai-cpu`; `journalctl -u komaros-ai-cpu -n 200`.
- Check the model file and checksum in `/opt/komaros/models/` or
  `/var/lib/komaros/models/`.
- `curl http://127.0.0.1:8082/v1/models` must list `qwen3-0.6b-instruct`.
- If the model file is missing, the engine downloads it and verifies SHA-256;
  without internet use the ISO model or copy it manually. `allow_mock` is off
  by design: a missing model returns an error, not fake answers.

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

## Update check fails

- `systemctl status komaros-updater.service`; `komaros update --check` with
  `KOMAROS_CONFIG=/etc/komaros/server.toml`.
- Check DNS/HTTPS from the laptop (`curl -I https://api.github.com`). A test
  network that intercepts TLS will fail certificate validation; KomarOS never
  disables TLS validation.
- Signed manifests are required; unsigned releases are refused.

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
