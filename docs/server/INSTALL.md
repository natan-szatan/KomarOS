# Installing KomarOS Server Edition

## ISO

`KomarOS-Server-x86_64.iso` is a Debian 13 (trixie) live image whose only
graphical application is the Calamares installer. It includes the KomarOS
binaries, the Server Edition configuration, the TTY status panel, bubblewrap,
SSH, nftables, NetworkManager, GPU firmware/Vulkan tools and the bundled
Qwen3-0.6B fallback model. On first service start the engines download and
SHA-256-verify the primary Qwen3-1.7B Q4_K_M model (1.28 GB) into
`/var/lib/komaros/models/`; without internet they fall back to the bundled
0.6B model and chat returns HTTP 503 while the download is still running.

## Installer steps

1. Boot from the USB stick (UEFI or BIOS; both boot entries are built).
2. Calamares starts automatically on a minimal Xorg/openbox session.
3. Choose language and keyboard.
4. Choose the target disk. The model and size are shown; **no partitioning
   mode is preselected** and no disk is touched without confirmation.
5. Choose automatic or manual partitioning, filesystem (ext4 or xfs), and
   summary confirms the exact changes.
6. Set hostname and create the administrator user (sudo group).
7. Confirm the summary. Calamares unpacks the squashfs, installs GRUB for UEFI
   or BIOS, writes fstab, sets up services and reboots.

Wi-Fi can be joined in the live environment from the console (`Ctrl+Alt+F2`,
`nmtui`) or on the installed system with `nmcli`/`nmtui`. The target installs
NetworkManager, SSH and the KomarOS services without any desktop environment.

## First boot

`komaros-firstboot-server.service` runs once after installation:

- collects real hardware data with `lspci -nnk`, `lshw`, `dmidecode`, `sensors`,
  `lsblk`, `free`, `/sys/class/power_supply` and GPU/Vulkan/OpenCL probes;
- writes `/var/lib/komaros/server-hardware.json` and
  `/var/lib/komaros/server-firstboot-report.txt`;
- creates the panel administrator on first run and writes
  `/root/komaros-credentials.txt` (mode 0600);
- obtains an API token and writes `/root/komaros-api-token.txt` (mode 0600);
- checks the CPU and GPU engine endpoints and records service status; a failed
  GPU check never blocks boot and CPU Chat remains available.

## After installation

```bash
systemctl status komaros-api komaros-battery-manager komaros-ai-cpu \
  komaros-ai-gpu komaros-display komaros-hardware-monitor
cat /var/lib/komaros/server-firstboot-report.txt
journalctl -u komaros-api -u komaros-ai-cpu -u komaros-ai-gpu -n 100
```

The API listens on `0.0.0.0:8080`. Keep it on the LAN; do not forward port 8080
to the Internet. Use SSH or an optional Tailscale setup for remote access.

## Console, drivers and updates

- The physical screen shows the status panel on tty1. Press `q` or Ctrl+C to
  close it and log in on tty1; logging out returns to the panel. `Ctrl+Alt+F2`
  opens the emergency text console (`getty@tty2`). First-boot audit logs go to
  `journalctl -u komaros-firstboot-server`, not the console.
- Check GPUs and drivers with `komaros drivers`; install missing bundled
  Debian firmware/Vulkan packages with `sudo komaros drivers --install`.
- Update the installed Server in place (signed manifest + SHA-256 + health
  check + rollback):

```bash
sudo komaros update --install
sudo komaros update --rollback   # only if an update fails its health check
```

The update service auto-detects the Server configuration and data directory;
`komaros` also works with explicit `KOMAROS_CONFIG=/etc/komaros/server.toml`.
After installation, future Server releases are published with
`update-manifest.json` and its Ed25519 signature and do not require burning a
new ISO.

## Manual package install (existing Debian 13)

```bash
sudo apt-get install ./komaros_<version>_amd64.deb ./komaros-installer_<version>_amd64.deb
sudo install -m 0644 packaging/server-edition/etc/komaros/*.toml /etc/komaros/
# copy the server units and scripts from packaging/server-edition/ as in BUILD_ISO.md
sudo systemctl enable --now komaros-api komaros-battery-manager komaros-ai-cpu \
  komaros-ai-gpu komaros-agent-cpu komaros-agent-gpu komaros-hardware-monitor \
  komaros-display komaros-firstboot-server
```
