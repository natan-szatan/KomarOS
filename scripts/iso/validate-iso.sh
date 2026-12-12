#!/usr/bin/env bash
# Structural validation of a built KomarOS ISO.
# Verifies the El Torito boot records, kernel/initramfs/squashfs layout and the
# branding/installer files inside the squashfs. It does not boot the image.
#
# Usage: ./validate-iso.sh dist/iso/KomarOS-Live-x86_64.iso
set -euo pipefail

ISO="${1:-}"
[[ -n "$ISO" && -f "$ISO" ]] || { echo "usage: $0 <image.iso>" >&2; exit 2; }
for tool in xorriso unsquashfs file; do
  command -v "$tool" >/dev/null 2>&1 || { echo "error: missing $tool" >&2; exit 1; }
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
ERRORS=0
fail() { echo "FAIL $*"; ERRORS=$((ERRORS + 1)); }
ok() { echo "ok   $*"; }

size=$(stat -c %s "$ISO")
[[ "$size" -gt 500000000 ]] && ok "size $((size / 1024 / 1024)) MiB" || fail "image is unexpectedly small: $size bytes"

file "$ISO" | grep -q "ISO 9660" && ok "ISO 9660 filesystem" || fail "not an ISO 9660 image"

# El Torito: BIOS (no-emulation) and UEFI entries.
if xorriso -indev "$ISO" -report_el_torito plain 2>/dev/null | grep -qi "El Torito"; then
  ok "El Torito boot catalog present"
else
  fail "no El Torito boot catalog"
fi
if xorriso -indev "$ISO" -report_el_torito plain 2>/dev/null | grep -qi "efi"; then
  ok "UEFI boot entry present"
else
  fail "no UEFI boot entry"
fi
if xorriso -indev "$ISO" -report_el_torito plain 2>/dev/null | grep -qi "isolinux\|no-emulation"; then
  ok "BIOS/ISOLINUX boot entry present"
else
  echo "warn no BIOS boot entry (UEFI-only image)"
fi

for path in /live/vmlinuz /live/initrd.img /live/filesystem.squashfs; do
  if xorriso -indev "$ISO" -find "$path" -exec lsdl 2>/dev/null | grep -q "$path"; then
    ok "ISO contains $path"
  else
    fail "ISO is missing $path"
  fi
done
for path in /EFI/boot/bootx64.efi /isolinux/isolinux.bin; do
  if xorriso -indev "$ISO" -find "$path" -exec lsdl 2>/dev/null | grep -q "$path"; then
    ok "ISO contains $path"
  else
    fail "ISO is missing $path"
  fi
done

echo "extracting squashfs for inspection"
xorriso -osirrox on -indev "$ISO" -extract /live/filesystem.squashfs "$WORK/filesystem.squashfs" >/dev/null 2>&1
if [[ ! -f "$WORK/filesystem.squashfs" ]]; then
  fail "cannot extract /live/filesystem.squashfs"
  echo "$ERRORS error(s)"; exit 1
fi

unsquashfs -l "$WORK/filesystem.squashfs" > "$WORK/squashfs.list" 2>/dev/null || {
  fail "squashfs listing failed"; echo "$ERRORS error(s)"; exit 1
}

required=(
  /usr/bin/komarosd
  /usr/bin/komaros
  /usr/bin/komaros-installer
  /etc/komaros/komaros.toml
  /etc/calamares/settings.conf
  /etc/calamares/branding/komaros/branding.desc
  /etc/calamares/branding/komaros/komaros-logo.png
  /usr/share/backgrounds/komaros/wallpaper-default.png
  /usr/share/applications/komaros-control-center.desktop
  /usr/share/applications/komaros-installer.desktop
  /usr/share/applications/komaros-chat.desktop
  /usr/share/applications/komaros-wallpapers.desktop
  /usr/bin/komaros-wallpaper
  /usr/bin/komaros-wallpapers
  /usr/bin/komaros-desktop-trust
  /usr/bin/komaros-install
  /usr/bin/komaros-installer-logs
  /usr/bin/komaros-live-update-watch
  /etc/xdg/mimeapps.list
  /etc/skel/.config/xfce4/xfconf/xfce-perchannel-xml/xsettings.xml
  /usr/share/plymouth/themes/komaros/komaros.plymouth
  /usr/lib/systemd/system/komaros-llama.service
  /opt/komaros/llama/llama-server
  /opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf
  /usr/share/grub/themes/komaros/theme.txt
  /usr/lib/systemd/system/komaros.service
  /usr/lib/systemd/system/komaros-firstboot.service
  /usr/share/komaros/komaros.toml.default
)
for path in "${required[@]}"; do
  if grep -qx "squashfs-root$path\|squashfs-root/${path#/}" "$WORK/squashfs.list" || grep -q "${path#/}$" "$WORK/squashfs.list"; then
    ok "squashfs contains $path"
  else
    fail "squashfs is missing $path"
  fi
done

if grep -q "squashfs-root/opt/komaros/packages/komaros_.*\.deb" "$WORK/squashfs.list"; then
  ok "offline KomarOS package present in the live image"
else
  fail "offline KomarOS .deb missing from /opt/komaros/packages"
fi

# Branding colours and text must not be placeholders.
if strings "$WORK/filesystem.squashfs" 2>/dev/null | grep -q "LOCAL AI"; then
  ok "branding slogan present in the filesystem image"
else
  echo "warn branding slogan not found as a plain string (may be compressed)"
fi

echo
if [[ $ERRORS -gt 0 ]]; then
  echo "$ERRORS validation error(s)"
  exit 1
fi
echo "ISO structure and required KomarOS content are valid"
