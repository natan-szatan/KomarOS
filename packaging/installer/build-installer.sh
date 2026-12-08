#!/usr/bin/env bash
# Build the minimal KomarOS Installer ISO.
#
# It boots a console-only Debian live system and starts the installer wizard.
# The target installation is performed by debootstrap from the network, so the
# machine needs a working Internet connection during installation.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/dist}"
BUILD_DIR="${BUILD_DIR:-$ROOT_DIR/build/installer}"
DISTRO="${DISTRO:-bookworm}"

for tool in lb debootstrap mksquashfs xorriso grub-mkrescue; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "error: $tool is missing (live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin)" >&2
    exit 1
  }
done
[[ $EUID -eq 0 ]] || { echo "error: run as root" >&2; exit 1; }

find_binary() {
  local name="$1"
  for candidate in "$ROOT_DIR/dist/$name" "$ROOT_DIR/target/release/$name"; do
    [[ -x "$candidate" ]] && { echo "$candidate"; return 0; }
  done
  return 1
}
INSTALLER="$(find_binary komaros-installer)" || { echo "error: build komaros-installer first" >&2; exit 1; }

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR" "$OUT_DIR"
cd "$BUILD_DIR"

lb config \
  --mode debian --distribution "$DISTRO" \
  --archive-areas "main contrib non-free non-free-firmware" \
  --debian-installer false \
  --bootappend-live "boot=live components quiet console=tty0" \
  --iso-application "KomarOS Installer" \
  --iso-publisher "KomarOS" \
  --iso-volume "KOMAROS_INST" \
  --memtest none

mkdir -p config/package-lists config/includes.chroot/opt/komaros/bin \
  config/includes.chroot/etc/systemd/system config/hooks/live

cat > config/package-lists/installer.list.chroot <<'PKGS'
systemd-sysv
live-boot
live-config
live-config-systemd
firmware-linux
firmware-linux-nonfree
network-manager
ca-certificates
curl
debootstrap
parted
gdisk
dosfstools
e2fsprogs
btrfs-progs
xfsprogs
squashfs-tools
rsync
grub-pc-bin
grub-efi-amd64-bin
efibootmgr
util-linux
console-setup
kbd
PKGS

install -m 0755 "$INSTALLER" config/includes.chroot/opt/komaros/bin/komaros-installer

cat > config/hooks/live/0100-komaros-installer.hook.chroot <<'HOOK'
#!/bin/sh
set -e
ln -sf /opt/komaros/bin/komaros-installer /usr/local/bin/komaros-installer

# Root autologin on tty1 of a throwaway live system; the installer still
# requires typing the device path before writing anything.
mkdir -p /etc/systemd/system/getty@tty1.service.d
cat > /etc/systemd/system/getty@tty1.service.d/autologin.conf <<CONF
[Service]
ExecStart=
ExecStart=-/sbin/agetty --autologin root --noclear %I \$TERM
CONF

cat > /root/.bash_profile <<'PROFILE'
if [ "$(tty)" = "/dev/tty1" ] && [ ! -e /tmp/komaros-installer-started ]; then
  touch /tmp/komaros-installer-started
  echo
  echo "KomarOS Installer — this console writes disks. Read the plan before confirming."
  echo
  /usr/local/bin/komaros-installer
fi
PROFILE
HOOK
chmod +x config/hooks/live/0100-komaros-installer.hook.chroot

lb build
ISO="$(ls -1 ./*.iso | head -n1)"
TARGET="$OUT_DIR/komaros-installer-amd64.iso"
mv "$ISO" "$TARGET"
sha256sum "$TARGET" > "$TARGET.sha256"
cat <<EOF
built $TARGET

Write it to a USB stick with dd or Rufus (DD mode), boot the target machine,
and follow the wizard. Nothing is written until you type the exact device path
and confirm again.
EOF
