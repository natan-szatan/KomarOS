#!/usr/bin/env bash
# Structural validation of KomarOS Server Edition ISO.
set -euo pipefail

ISO="${1:-}"
[[ -n "$ISO" && -f "$ISO" ]] || { echo "usage: $0 <server.iso>" >&2; exit 2; }
for tool in xorriso unsquashfs file; do
    command -v "$tool" >/dev/null 2>&1 || { echo "error: missing $tool" >&2; exit 1; }
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
ERRORS=0
fail() { echo "FAIL $*"; ERRORS=$((ERRORS + 1)); }
ok() { echo "ok   $*"; }

size=$(stat -c %s "$ISO")
[[ "$size" -gt 500000000 ]] && ok "size $((size / 1024 / 1024)) MiB" || fail "image unexpectedly small: $size"
if [[ "$size" -ge $((2 * 1024 * 1024 * 1024)) ]]; then
    fail "image is not strictly below the 2 GiB GitHub release asset limit"
fi
file "$ISO" | grep -q "ISO 9660" && ok "ISO 9660" || fail "not an ISO 9660 image"
xorriso -indev "$ISO" -report_el_torito plain 2>/dev/null | grep -qi "efi" && ok "UEFI entry" || fail "no UEFI entry"
xorriso -indev "$ISO" -report_el_torito plain 2>/dev/null | grep -qi "isolinux\|no-emulation" && ok "BIOS entry" || fail "no BIOS entry"
for path in /live/vmlinuz /live/initrd.img /live/filesystem.squashfs; do
    xorriso -indev "$ISO" -find "$path" -exec lsdl 2>/dev/null | grep -q "$path" || fail "missing $path"
done
for path in /EFI/boot/bootx64.efi /isolinux/isolinux.bin; do
    xorriso -indev "$ISO" -find "$path" -exec lsdl 2>/dev/null | grep -q "$path" || fail "missing $path"
done

xorriso -osirrox on -indev "$ISO" -extract /live/filesystem.squashfs "$WORK/filesystem.squashfs" >/dev/null 2>&1
[[ -f "$WORK/filesystem.squashfs" ]] || { echo "FAIL cannot extract squashfs"; exit 1; }
unsquashfs -l "$WORK/filesystem.squashfs" > "$WORK/files.txt" 2>/dev/null

required=(
  /usr/bin/komarosd
  /usr/bin/komaros
  /etc/komaros/server.toml
  /etc/komaros/ai-cpu.toml
  /etc/komaros/ai-gpu.toml
  /etc/komaros/battery.toml
  /etc/calamares/settings.conf
  /etc/calamares/modules/mount.conf
  /etc/calamares/modules/fstab.conf
  /etc/calamares/modules/machineid.conf
  /etc/calamares/modules/grubcfg.conf
  /etc/calamares/modules/initramfs.conf
  /etc/calamares/modules/umount.conf
  /etc/calamares/branding/komaros/branding.desc
  /usr/lib/komaros/ai-engine.sh
  /usr/lib/komaros/display.py
  /usr/lib/komaros/firstboot-server.sh
  /usr/lib/komaros/live-installer-session.sh
  /usr/lib/komaros/calamares-finalize-server.sh
  /usr/lib/systemd/system/komaros-api.service
  /usr/lib/systemd/system/komaros-battery-manager.service
  /usr/lib/systemd/system/komaros-ai-cpu.service
  /usr/lib/systemd/system/komaros-ai-gpu.service
  /usr/lib/systemd/system/komaros-agent-cpu.service
  /usr/lib/systemd/system/komaros-agent-gpu.service
  /usr/lib/systemd/system/komaros-hardware-monitor.service
  /usr/lib/systemd/system/komaros-display.service
  /usr/lib/systemd/system/komaros-code-runner.service
  /usr/lib/systemd/system/komaros-tools.service
  /usr/lib/systemd/system/komaros-updater.service
  /usr/lib/systemd/system/komaros-firstboot-server.service
  /usr/lib/systemd/system/komaros-installer-live.service
  /usr/sbin/grub-install
  /usr/sbin/grub-mkconfig
  /usr/sbin/hwclock
  /opt/komaros/llama-vulkan/llama-server
  /usr/bin/vulkaninfo
  /usr/lib/x86_64-linux-gnu/libvulkan.so.1
  /usr/lib/komaros/tty1.sh
  /usr/share/backgrounds/komaros/wallpaper-default.png
)
for path in "${required[@]}"; do
    if grep -qx "squashfs-root$path\|squashfs-root/${path#/}" "$WORK/files.txt" || grep -q "${path#/}$" "$WORK/files.txt"; then
        ok "$path"
    else
        fail "missing $path"
    fi
done

for pattern in '/opt/komaros/llama/llama-server' '/opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf'; do
    if grep -q "$pattern" "$WORK/files.txt"; then ok "$pattern"; else fail "missing $pattern"; fi
done
if grep -q 'usr/lib/grub/x86_64-efi/.*\.mod$' "$WORK/files.txt"; then
    ok "GRUB x86_64-efi modules present for UEFI installs"
else
    fail "GRUB x86_64-efi modules missing: Calamares EFI grub-install would exit 127"
fi
if grep -q 'usr/lib/grub/i386-pc/.*\.mod$' "$WORK/files.txt"; then
    ok "GRUB i386-pc modules present for BIOS installs"
else
    fail "GRUB i386-pc modules missing: Calamares BIOS grub-install would fail"
fi
if unsquashfs -cat "$WORK/filesystem.squashfs" etc/calamares/modules/mount.conf > "$WORK/mount.conf" 2>/dev/null; then
    for needle in 'extraMounts:' 'mountPoint: /proc' 'mountPoint: /sys' \
        'mountPoint: /dev' 'mountPoint: /run' 'mountPoint: /run/udev' \
        'mountPoint: /dev/pts' 'mountPoint: /sys/firmware/efi/efivars' 'fs: efivarfs'; do
        if grep -qF -- "$needle" "$WORK/mount.conf"; then
            ok "mount.conf $needle"
        else
            fail "Calamares mount.conf missing '$needle' (target chroot would lack virtual filesystems and grub-install would fail)"
        fi
    done
else
    fail "cannot read etc/calamares/modules/mount.conf from squashfs"
fi
# Desktop environments must not be in Server Edition.
if grep -Eq 'squashfs-root/usr/bin/(xfce4-session|gnome-shell|startkde)$' "$WORK/files.txt"; then
    fail "desktop environment present in Server Edition"
else
    ok "no desktop environment"
fi
if [[ "$ERRORS" -gt 0 ]]; then echo "$ERRORS error(s)"; exit 1; fi
echo "server ISO validation passed"
