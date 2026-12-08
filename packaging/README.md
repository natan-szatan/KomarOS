# Packaging

One core, four delivery shapes. The binaries are identical; only startup,
packaging and default configuration differ.

| Product | Artifact | Build |
| --- | --- | --- |
| KomarOS Live | `dist/iso/KomarOS-Live-x86_64.iso` | `packaging/iso/build-iso.sh` |
| KomarOS Installer | `dist/iso/KomarOS-Installer-x86_64.iso` | `packaging/iso/build-iso.sh` |
| KomarOS Server (app) | `dist/linux/komaros_<v>_amd64.deb` | `packaging/debian/build-deb.sh` |
| Full-system tool | `dist/linux/komaros-installer_<v>_amd64.deb` | `packaging/debian/build-deb.sh` |
| Portable installer | `dist/linux/komaros-installer-x86_64.AppImage` | `build-deb.sh` (needs appimagetool) |

## Prerequisites

The ISO and DEB builds must run on Debian 12 (root, network):

```bash
sudo apt-get install -y \
  live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin \
  mtools dosfstools rsync curl dpkg-dev fakeroot file
cargo build --release
```

The Windows build produces `.exe` files only and cannot create Debian packages or
bootable ISOs. WSL2 with a Debian distribution is sufficient if KVM or TCG is not
needed for ISO building.

## Recommended sequence

```bash
./scripts/branding/generate-assets.py
./scripts/branding/validate-assets.py
cargo test --workspace
cargo build --release
packaging/debian/build-deb.sh
sudo packaging/iso/build-iso.sh
scripts/iso/validate-iso.sh dist/iso/KomarOS-Live-x86_64.iso
sudo scripts/iso/test-qemu.sh dist/iso/KomarOS-Live-x86_64.iso --firmware uefi
```

## What is where

- `packaging/debian/build-deb.sh` — package staging, conffiles, maintainer scripts.
- `packaging/linux/install.sh` — user-facing installer (`--app` vs `--system`).
- `packaging/server/` — legacy binary install/upgrade/uninstall for tar releases.
- `packaging/systemd/` — `komaros.service`, firstboot, update timer, serial test.
- `packaging/sysusers/` — user and directory definitions.
- `packaging/etc/komaros.toml` — default Linux configuration.
- `packaging/calamares/` — installer settings, modules, branding, finaliser.
- `packaging/plymouth/` — boot splash theme.
- `packaging/grub/` — GRUB theme.
- `packaging/live/` — live-build package lists, hooks, autostart.
- `packaging/iso/build-iso.sh` — orchestration and checksums.
- `scripts/iso/validate-iso.sh` — structural validation.
- `scripts/iso/test-qemu.sh` — UEFI/BIOS boot and install harness.

## Defaults

- Server/app: `/var/lib/komaros`, service user `komaros`, panel on 127.0.0.1:8080.
- Live: user `live`, ephemeral `/var/lib/komaros`, RAM-backed; no disk writes.
- Installer: Calamares starts after login; writes only after confirmation.
- Installed system: `komaros.service` enabled, first-boot wizard on tty1.

## Verification status

See `docs/TEST_REPORT.md`. In this Windows workspace only Rust tests, asset
validation, panel browser checks and shell syntax checks were executed. The
Linux package/ISO build and QEMU installation tests are documented as blocked,
with the exact prerequisite commands above.

## Signing

The scripts do not sign anything. Sign releases and ISOs with your own key and
publish SHA-256 sums. Secure Boot needs your own MOK key; the images are unsigned.
