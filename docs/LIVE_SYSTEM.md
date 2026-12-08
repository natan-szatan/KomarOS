# Live system

`KomarOS-Live-x86_64.iso` is a Debian 12 live image with the KomarOS desktop,
daemon, panel, CLI and installer.

## Boot

- Hybrid image: UEFI (GRUB EFI) and BIOS (ISOLINUX) where the build includes it.
- GRUB menu offers the normal live session and a serial-console entry for
  recovery/testing.
- Boot parameters: `boot=live components quiet splash console=tty0
  console=ttyS0,115200n8`. A serial console receives boot logs and, only with
  `komaros.test=1`, a root test shell (see `SECURITY_INSTALLER.md`).
- Secure Boot must be disabled because the Debian kernel and NVIDIA modules are
  not signed by KomarOS.

## Runtime model

- The root filesystem is copied to a RAM-backed overlay; the internal disks are
  never mounted read-write automatically.
- `/var/lib/komaros` is ephemeral unless a persistence partition is configured.
- The live user is `KomarOS` with password `KomarOS` (passwordless sudo) and is
  auto-logged into XFCE. This account exists only on live media; the installer
  removes it from the target system.
- `komaros.service` runs as the unprivileged `komaros` user and starts the panel
  on `127.0.0.1:8080`.
- First-boot setup is masked in the live session; it belongs to installed
  systems.
- The Calamares installer is available from the desktop shortcut and, in the
  Installer ISO, started automatically after login.

## Desktop

- XFCE, LightDM, Firefox, Thunar, terminal.
- Wallpaper `/usr/share/backgrounds/komaros/wallpaper-default.png`.
- Shortcuts: Control Center, Install KomarOS, Terminal, Hardware Diagnostics,
  AI Manager.
- The terminal banner (`/etc/profile.d/komaros-motd.sh`) prints measured state:
  service active, configured backend/model, CPU/RAM/GPU. It never says "ready"
  when the daemon is stopped.

## Data and persistence

Live data lives in RAM. To keep configuration, sessions and models on the USB
stick, prepare a third partition labelled `persistence` (ext4) with
`persistence.conf` containing `/ union`, and boot with the `persistence` option.
This is a Debian live-boot feature, not a KomarOS-specific disk format. The stick
is not encrypted by the image; use LUKS yourself if it may be lost.

## Hardware

- Firmware for common Intel/AMD/NVIDIA GPUs and Wi-Fi is included.
- NVIDIA: the live image uses `nouveau` unless you install a driver; CUDA is not
  available in the live session until a driver is installed. The panel shows the
  detected card and the supported-driver plan without installing anything.
- AMD/Intel: Mesa and Vulkan userspace are included; ROCm is not preinstalled.
- Bluetooth, Ethernet, Wi-Fi (NetworkManager), USB storage and printing basics
  are available.

## What the live system does not do

- It does not partition, format or install anything automatically.
- It does not download models.
- It does not run the first-boot wizard.
- It does not claim the panel is ready before the service answers.

## Verification on real hardware

1. Boot the ISO in UEFI and BIOS mode.
2. Confirm the desktop, wallpaper, shortcuts and panel load.
3. Run `komaros doctor` in a terminal.
4. Confirm `curl http://127.0.0.1:8080/healthz` answers.
5. Open Calamares and stop at the disk selection page; confirm the live disk is
   not offered as a target.
