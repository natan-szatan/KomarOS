#!/usr/bin/env bash
# Build the portable KomarOS USB image (live + optional persistence).
#
# Requirements (Debian/Ubuntu host):
#   live-build debootstrap squashfs-tools xorriso isolinux syslinux-efi \
#   grub-pc-bin grub-efi-amd64-bin mtools dosfstools rsync curl
#
# Run as root. The build downloads Debian packages; the resulting ISO contains
# the KomarOS binaries but no AI model (models are large and licensed
# separately). Use `komaros models import` on the live system or add a GGUF to
# the image with --model PATH.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/dist}"
BUILD_DIR="${BUILD_DIR:-$ROOT_DIR/build/usb}"
DISTRO="${DISTRO:-bookworm}"
MODEL=""
MINIMAL=0
CHECK_ONLY=0

usage() {
  cat <<EOF
Usage: sudo ./build-usb.sh [options]

  --out DIR        output directory (default $OUT_DIR)
  --distro NAME    Debian suite (default bookworm)
  --model PATH     copy a GGUF model into the image (adds its size)
  --minimal        no desktop, console only (smaller image)
  --check          only verify that the build dependencies are installed
  -h, --help       this help

The ISO is hybrid: write it with dd or Rufus in DD mode. Add the boot option
"persistence" and a partition labelled "persistence" to keep data between boots.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT_DIR="$2"; shift 2 ;;
    --distro) DISTRO="$2"; shift 2 ;;
    --model) MODEL="$2"; shift 2 ;;
    --minimal) MINIMAL=1; shift ;;
    --check) CHECK_ONLY=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option: $1" >&2; usage; exit 2 ;;
  esac
done

need=(
  lb debootstrap mksquashfs xorriso grub-mkrescue mtools mkfs.vfat
  rsync curl
)
missing=()
for tool in "${need[@]}"; do
  command -v "$tool" >/dev/null 2>&1 || missing+=("$tool")
done
if ((${#missing[@]})); then
  echo "missing build tools: ${missing[*]}" >&2
  echo "install: apt-get install -y live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin mtools dosfstools rsync curl" >&2
  [[ $CHECK_ONLY -eq 1 ]] && exit 1
  exit 1
fi
if [[ $CHECK_ONLY -eq 1 ]]; then
  echo "all build dependencies are present"
  exit 0
fi
 
if [[ $EUID -ne 0 ]]; then echo "error: run as root" >&2; exit 1; fi

find_binary() {
  local name="$1"
  for candidate in "$ROOT_DIR/dist/$name" "$ROOT_DIR/target/release/$name"; do
    [[ -x "$candidate" ]] && { echo "$candidate"; return 0; }
  done
  return 1
}
DAEMON="$(find_binary komarosd)" || { echo "error: build komarosd first (cargo build --release)" >&2; exit 1; }
CLI="$(find_binary komaros)" || { echo "error: build komaros first" >&2; exit 1; }
INSTALLER="$(find_binary komaros-installer || true)"

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR" "$OUT_DIR"
cd "$BUILD_DIR"

lb config \
  --mode debian \
  --distribution "$DISTRO" \
  --archive-areas "main contrib non-free non-free-firmware" \
  --debian-installer false \
  --bootappend-live "boot=live components persistence persistence-storage=filesystem quiet" \
  --iso-application "KomarOS USB" \
  --iso-publisher "KomarOS" \
  --iso-volume "KOMAROS_USB" \
  --memtest none \
  --apt-recommends false

mkdir -p config/package-lists config/includes.chroot/opt/komaros/bin \
  config/includes.chroot/etc/systemd/system \
  config/includes.chroot/etc/komaros \
  config/hooks/live

cat > config/package-lists/komaros.list.chroot <<'PKGS'
systemd-sysv
live-boot
live-config
live-config-systemd
firmware-linux
firmware-linux-nonfree
network-manager
ca-certificates
curl
openssh-client
nano
htop
pciutils
usbutils
lm-sensors
smartmontools
PKGS

if [[ $MINIMAL -eq 0 ]]; then
  cat >> config/package-lists/komaros.list.chroot <<'DESKTOP'
xfce4
lightdm
lightdm-gtk-greeter
firefox-esr
fonts-dejavu
thunar
xfce4-terminal
DESKTOP
fi

install -m 0755 "$DAEMON" config/includes.chroot/opt/komaros/bin/komarosd
install -m 0755 "$CLI" config/includes.chroot/opt/komaros/bin/komaros
if [[ -n "$INSTALLER" ]]; then
  install -m 0755 "$INSTALLER" config/includes.chroot/opt/komaros/bin/komaros-installer
fi

cat > config/hooks/live/0100-komaros.hook.chroot <<'HOOK'
#!/bin/sh
set -e
install -d -m 0750 /var/lib/komaros
install -d -m 0755 /usr/local/bin
ln -sf /opt/komaros/bin/komarosd /usr/local/bin/komarosd
ln -sf /opt/komaros/bin/komaros /usr/local/bin/komaros
[ -x /opt/komaros/bin/komaros-installer ] && ln -sf /opt/komaros/bin/komaros-installer /usr/local/bin/komaros-installer

cat > /etc/systemd/system/komarosd.service <<UNIT
[Unit]
Description=KomarOS daemon (USB live)
After=network.target

[Service]
Type=simple
User=root
Environment=KOMAROS_HOME=/var/lib/komaros
Environment=KOMAROS_EDITION=usb
Environment=KOMAROS_MOCK=0
ExecStart=/usr/local/bin/komarosd
Restart=on-failure

[Install]
WantedBy=multi-user.target
UNIT

systemctl enable komarosd.service || true
# Autologin for the live session; the panel still requires its own login.
if [ -f /etc/lightdm/lightdm.conf ]; then
  sed -i 's/^#\\?autologin-user=.*/autologin-user=komaros/' /etc/lightdm/lightdm.conf || true
  printf '\\n[Seat:*]\\nautologin-user=komaros\\nautologin-user-timeout=0\\n' >> /etc/lightdm/lightdm.conf
fi
useradd -m -s /bin/bash komaros 2>/dev/null || true
echo 'komaros:komaros' | chpasswd || true
HOOK
chmod +x config/hooks/live/0100-komaros.hook.chroot

# Persistence: a small script explains how to prepare the third partition.
cat > config/includes.chroot/opt/komaros/README-PERSISTENCE.txt <<'TXT'
KomarOS USB persistence
========================
The ISO boots live in RAM and does not modify the internal disk.

To keep settings, sessions and models between boots:
  1. write the ISO to a USB stick (dd or Rufus in DD mode)
  2. create a third partition labelled "persistence" (ext4), for example:
       sudo sgdisk -n3:0:+16G -t3:8300 -c3:persistence /dev/sdX
       sudo mkfs.ext4 -L persistence /dev/sdX3
       echo '/ union' | sudo tee /mnt/persistence/persistence.conf
  3. at the boot menu add the option "persistence"

Without that partition everything is lost on shutdown. Models can be stored in
/var/lib/komaros/models on the persistence partition.
TXT

if [[ -n "$MODEL" ]]; then
  [[ -f "$MODEL" ]] || { echo "error: model $MODEL not found" >&2; exit 1; }
  install -d config/includes.chroot/var/lib/komaros/models
  cp --reflink=auto "$MODEL" config/includes.chroot/var/lib/komaros/models/
  echo "model copied into the image: $MODEL ($(du -h "$MODEL" | cut -f1))"
fi

lb build

ISO="$(ls -1 ./*.iso | head -n1)"
TARGET="$OUT_DIR/komaros-usb-amd64.iso"
mv "$ISO" "$TARGET"
sha256sum "$TARGET" > "$TARGET.sha256"
cat <<EOF

USB image built: $TARGET
SHA-256: $(cut -d' ' -f1 "$TARGET.sha256")

Write it to a stick (everything on the stick is erased):
  sudo dd if="$TARGET" of=/dev/sdX bs=4M conv=fsync status=progress

On Windows use Rufus and choose DD image mode when asked.
EOF
