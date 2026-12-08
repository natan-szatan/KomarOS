#!/usr/bin/env bash
# Build the KomarOS Desktop ISO: a live environment that can install KomarOS on
# an internal disk, and also run the full desktop session live.
#
# Requires a Debian/Ubuntu build host with live-build, debootstrap, squashfs and
# GRUB tooling. Run as root. The ISO is large (desktop packages + firmware).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/dist}"
BUILD_DIR="${BUILD_DIR:-$ROOT_DIR/build/desktop}"
DISTRO="${DISTRO:-bookworm}"

for tool in lb debootstrap mksquashfs xorriso grub-mkrescue; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "error: $tool is missing; install live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin" >&2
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
DAEMON="$(find_binary komarosd)" || { echo "error: build komarosd first" >&2; exit 1; }
CLI="$(find_binary komaros)" || { echo "error: build komaros first" >&2; exit 1; }
INSTALLER="$(find_binary komaros-installer)" || { echo "error: build komaros-installer first" >&2; exit 1; }

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR" "$OUT_DIR"
cd "$BUILD_DIR"

lb config \
  --mode debian --distribution "$DISTRO" \
  --archive-areas "main contrib non-free non-free-firmware" \
  --debian-installer false \
  --bootappend-live "boot=live components quiet" \
  --iso-application "KomarOS Desktop" \
  --iso-publisher "KomarOS" \
  --iso-volume "KOMAROS_DESKTOP" \
  --memtest none

mkdir -p config/package-lists config/includes.chroot/opt/komaros/bin \
  config/includes.chroot/etc/systemd/system config/hooks/live

cat > config/package-lists/desktop.list.chroot <<'PKGS'
systemd-sysv
live-boot
live-config
live-config-systemd
firmware-linux
firmware-linux-nonfree
network-manager
ca-certificates
curl
xfce4
lightdm
lightdm-gtk-greeter
firefox-esr
thunar
xfce4-terminal
fonts-dejavu
nano
htop
pciutils
usbutils
lm-sensors
parted
gdisk
dosfstools
debootstrap
grub-pc-bin
grub-efi-amd64-bin
efibootmgr
squashfs-tools
rsync
PKGS

install -m 0755 "$DAEMON" config/includes.chroot/opt/komaros/bin/komarosd
install -m 0755 "$CLI" config/includes.chroot/opt/komaros/bin/komaros
install -m 0755 "$INSTALLER" config/includes.chroot/opt/komaros/bin/komaros-installer

cat > config/hooks/live/0100-komaros-desktop.hook.chroot <<'HOOK'
#!/bin/sh
set -e
install -d -m 0750 /var/lib/komaros
ln -sf /opt/komaros/bin/komarosd /usr/local/bin/komarosd
ln -sf /opt/komaros/bin/komaros /usr/local/bin/komaros
ln -sf /opt/komaros/bin/komaros-installer /usr/local/bin/komaros-installer

cat > /etc/systemd/system/komarosd.service <<UNIT
[Unit]
Description=KomarOS daemon (desktop live)
After=network.target
[Service]
Type=simple
User=root
Environment=KOMAROS_HOME=/var/lib/komaros
Environment=KOMAROS_EDITION=usb
ExecStart=/usr/local/bin/komarosd
Restart=on-failure
[Install]
WantedBy=multi-user.target
UNIT
systemctl enable komarosd.service || true

cat > /etc/xdg/autostart/komaros-installer.desktop <<DESK
[Desktop Entry]
Type=Application
Name=Install KomarOS
Comment=Install KomarOS on this computer's disk
Exec=xfce4-terminal -e "sudo komaros-installer"
Icon=drive-harddisk
Terminal=false
DESK
chmod 644 /etc/xdg/autostart/komaros-installer.desktop
HOOK
chmod +x config/hooks/live/0100-komaros-desktop.hook.chroot

lb build
ISO="$(ls -1 ./*.iso | head -n1)"
TARGET="$OUT_DIR/komaros-desktop-amd64.iso"
mv "$ISO" "$TARGET"
sha256sum "$TARGET" > "$TARGET.sha256"
echo "built $TARGET"
echo "boot it, use the desktop live session, or run: sudo komaros-installer"
