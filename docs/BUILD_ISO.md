# Building the ISOs

The step-by-step procedure for a Debian 12 host — dependency install, QEMU boot
tests, the Calamares installation test and the list of files to send back — is
in `BUILD_ON_DEBIAN.md`. This document explains the pipeline itself.

The ISO pipeline is Debian live-build based and must run on a Debian 12 host
(root, network). It was **not executed on Windows**; the QEMU VM prepared for it
is documented in `TEST_REPORT.md`.

## Prerequisites

```bash
sudo apt-get update
sudo apt-get install -y \
  live-build debootstrap squashfs-tools xorriso \
  grub-pc-bin grub-efi-amd64-bin mtools dosfstools rsync curl \
  cargo rustc pkg-config build-essential libssl-dev
```

Rust 1.80+ is required for the workspace. Install Rust with rustup if the
distribution version is older.

## 1. Build Linux binaries and packages

```bash
cd /path/to/teps
cargo build --release
packaging/debian/build-deb.sh
```

`build-deb.sh` refuses non-ELF binaries. It produces `dist/linux/komaros_*.deb`
and `komaros-installer_*.deb`, plus an AppImage if `appimagetool` is available.

## 2. Build the images

```bash
sudo packaging/iso/build-iso.sh                # both variants
sudo packaging/iso/build-iso.sh --variants live
sudo KOMAROS_TEST_ISO=1 packaging/iso/build-iso.sh --test
```

What the script does:

1. checks `lb`, `debootstrap`, `mksquashfs`, `xorriso` and the `.deb`;
2. runs `lb config` for Debian bookworm with main/contrib/non-free-firmware,
   live-boot, GRUB EFI and ISOLINUX;
3. overlays `packaging/live/common` plus the `live` or `installer` variant;
4. installs the KomarOS `.deb`, Calamares settings/branding, Plymouth/GRUB themes,
   wallpapers and desktop entries into the live root;
5. runs the build hooks (user creation, autologin, service enablement, cleanup);
6. runs `lb build`, renames the hybrid ISO and writes `SHA256SUMS` and
   `manifest.json`.

Outputs:

```
dist/iso/KomarOS-Live-x86_64.iso
dist/iso/KomarOS-Installer-x86_64.iso
dist/iso/SHA256SUMS
dist/iso/manifest.json
build/iso/logs/*.log
```

## 3. Validate

```bash
scripts/iso/validate-iso.sh dist/iso/KomarOS-Live-x86_64.iso
```

The validator checks ISO 9660, El Torito BIOS/UEFI entries, `/live/vmlinuz`,
`/live/initrd.img`, `/live/filesystem.squashfs`, and inside the squashfs:
daemon/CLI/installer binaries, configuration, Calamares settings/branding,
wallpaper, desktop entries, Plymouth/GRUB themes and the offline `.deb`. It does
not boot the image; boot tests are separate.

## 4. Boot and installation tests

```bash
sudo scripts/iso/test-qemu.sh dist/iso/KomarOS-Live-x86_64.iso --firmware uefi
sudo scripts/iso/test-qemu.sh dist/iso/KomarOS-Installer-x86_64.iso --install /tmp/komaros-install.qcow2
```

The script uses QEMU with OVMF/SeaBIOS, a blank disk, a serial log and an
`expect` session. It requires a test ISO built with `KOMAROS_TEST_ISO=1` (serial
root console) and a host with KVM ideally; without KVM it is very slow.

## Reproducibility

- The image content depends on the Debian snapshot/current repository state; pin
  a snapshot for byte-identical rebuilds.
- Build timestamps are recorded in `manifest.json`.
- SHA-256 sums cover the final ISO files.
- Signing (GPG/Secure Boot) is not performed by these scripts; see
  `SECURITY_INSTALLER.md`.

## Size expectations

- Live ISO: roughly 2.0–3.0 GiB with XFCE, Firefox and firmware.
- Installer ISO: roughly 1.5–2.5 GiB with Calamares and XFCE.
- The images do not contain AI models.
