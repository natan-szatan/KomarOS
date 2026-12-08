# KomarOS Desktop

Full installation on the internal disk, with a desktop session, the panel, the
AI engine, agents, tools and the code intelligence stack.

## Two ways to install

1. **KomarOS Desktop ISO** — boot the live desktop, try it, then run
   `komaros-installer` (also offered by an autostart entry) to install to disk.
2. **KomarOS Installer ISO** — a minimal console image whose only job is the
   installer. See `INSTALLER_GUIDE.md`.

Both use the same installer engine and the same KomarOS binaries.

## Build the desktop ISO

```bash
sudo apt-get install -y live-build debootstrap squashfs-tools xorriso \
  grub-pc-bin grub-efi-amd64-bin mtools dosfstools rsync curl
cargo build --release
sudo packaging/desktop/build-desktop.sh
```

Output: `dist/komaros-desktop-amd64.iso`. It contains XFCE, LightDM, Firefox,
firmware, the KomarOS daemon and installer. It is large; expect several GB and a
long build.

## Install

1. Boot the ISO (Secure Boot off).
2. Try the live session; the panel starts automatically on `127.0.0.1:8080`.
3. Run **Install KomarOS** (or `sudo komaros-installer`).
4. Choose the disk. The installer refuses the disk hosting the running system
   and shows model, size, partitions and a destructive-operation warning.
5. Choose mode (`desktop`), firmware (UEFI or BIOS), hostname, user, timezone,
   filesystem and optional Tailscale.
6. Review the plan. Every step is listed; destructive steps are marked.
7. Type the exact device path, then confirm. The installer partitions, formats,
   debootstraps Debian, installs the desktop and KomarOS, configures GRUB,
   creates the user, fstab and optionally swap.
8. Reboot; the installed system starts with `komarosd` enabled.

## Partitioning

The plan uses:

- UEFI/GPT: 512 MB EFI system partition + the rest for `/` (ext4 by default).
- BIOS/MBR: 1 MiB `bios_grub` + the rest for `/`.

Encryption is **not** implemented in this version; `--encrypt` produces a
warning rather than an encrypted install. Dual-boot alongside another OS is not
automated: use manual partitioning from a full installer if you need it, and keep
backups. The installer never silently picks a different disk.

## After installation

```bash
komaros doctor
komaros models pull llama3.1:8b         # or import a GGUF
komaros models activate llama3.1:8b --backend ollama
```

Open the panel, log in as the admin created on first start, change the password,
delete `bootstrap-credentials.txt`, and configure backups.

## Updates

Use the panel (Updates) or `sudo packaging/server/upgrade.sh` with a release
archive. The database migrates forward; configuration and models are kept.

## Hardware notes

- NVIDIA: install the driver from the distribution (the GPU page produces a plan;
  execution is Linux-only and requires confirmation).
- No GPU: everything runs on CPU; the scheduler states the fallback.
- Laptops: the Power Manager reduces parallelism and unloads models on low
  battery. Wake-on-AC depends on firmware and is not promised by KomarOS.

## Limitations

- The desktop ISO build was not executed in this environment; it requires a
  Debian host with live-build.
- The installer writes only Linux disks and needs network access for debootstrap.
- Kali metapackages are not installed automatically on Debian; the tool profiles
  install distribution packages instead.
