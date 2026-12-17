#!/usr/bin/env bash
# Build the bootable KomarOS Server Edition installer ISO (Debian 13 trixie).
#
# The ISO boots directly into the Calamares installer on a minimal X session.
# The target system has no desktop, no display manager and starts the distinct
# Server Edition services (API, battery manager, two AI engines/agents,
# hardware monitor, TTY status panel, sandbox runner, tools, updater).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="${OUT:-$ROOT/dist/iso-server}"
BUILD="${BUILD:-$ROOT/build/iso-server}"
VERSION="${VERSION:-$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
DEB_DIR="${DEB_DIR:-$ROOT/dist/linux}"
MODEL_DIR="${MODEL_DIR:-$ROOT/dist/model}"
MODEL_NAME="qwen3-0.6b-instruct-q4_k_m.gguf"
TEST_MODE="${KOMAROS_TEST_ISO:-0}"
ALLOW_NO_MODEL="${KOMAROS_ALLOW_NO_MODEL:-0}"

usage() {
    cat <<EOF
Usage: build-server-iso.sh [--out DIR] [--build DIR] [--deb-dir DIR] [--test]
EOF
}
while [[ $# -gt 0 ]]; do
    case "$1" in
        --out) OUT="$2"; shift 2 ;;
        --build) BUILD="$2"; shift 2 ;;
        --deb-dir) DEB_DIR="$2"; shift 2 ;;
        --test) TEST_MODE=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 2 ;;
    esac
done

[[ $EUID -eq 0 ]] || { echo "error: run as root (live-build)" >&2; exit 1; }
for tool in lb debootstrap mksquashfs xorriso; do
    command -v "$tool" >/dev/null 2>&1 || { echo "error: missing $tool" >&2; exit 1; }
done
DEB=$(ls -1 "$DEB_DIR"/komaros_*.deb 2>/dev/null | head -n1 || true)
DEB_INSTALLER=$(ls -1 "$DEB_DIR"/komaros-installer_*.deb 2>/dev/null | head -n1 || true)
[[ -n "$DEB" && -n "$DEB_INSTALLER" ]] || { echo "error: .deb packages missing in $DEB_DIR" >&2; exit 1; }
[[ -x "$ROOT/target/release/komarosd" ]] || { echo "error: target/release/komarosd missing" >&2; exit 1; }
if [[ "$ALLOW_NO_MODEL" != "1" ]]; then
    [[ -f "$MODEL_DIR/$MODEL_NAME" ]] || { echo "error: $MODEL_DIR/$MODEL_NAME missing" >&2; exit 1; }
    [[ -x "$MODEL_DIR/llama/llama-server" ]] || { echo "error: $MODEL_DIR/llama/llama-server missing" >&2; exit 1; }
    [[ -x "$MODEL_DIR/llama-vulkan/llama-server" ]] || { echo "error: $MODEL_DIR/llama-vulkan/llama-server missing (run packaging/model/build-llama-vulkan.sh)" >&2; exit 1; }
fi

mkdir -p "$OUT" "$BUILD/logs"
work="$BUILD/server"
rm -rf "$work"
mkdir -p "$work"
cd "$work"

bootappend="boot=live components quiet console=tty0 console=ttyS0,115200n8"
if [[ "$TEST_MODE" == "1" ]]; then
    bootappend="$bootappend komaros.test=1"
fi

bootloader_args=()
if lb config --help 2>&1 | grep -q -- '--bootloaders'; then
    bootloader_args=(--bootloaders "syslinux grub-efi")
fi

lb_args=(
    --mode debian
    --distribution trixie
    --archive-areas "main contrib non-free non-free-firmware"
    --debian-installer none
    --bootappend-live "$bootappend"
    --iso-application "KomarOS Server ${VERSION}"
    --iso-publisher "KomarOS"
    --iso-volume "KOMAROS_SERVER"
    --memtest none
    "${bootloader_args[@]}"
    --initramfs live-boot
)
lb config "${lb_args[@]}" 2>&1 | tee "$BUILD/logs/server-lb-config.log"
if [ ${#bootloader_args[@]} -eq 0 ]; then
    grep -q '^LB_BOOTLOADERS=' config/common 2>/dev/null || printf '\nLB_BOOTLOADERS="syslinux grub-efi"\n' >> config/common
fi

cp -a "$ROOT/packaging/server-edition/live/." config/
chmod 0755 config/hooks/live/*.hook.chroot 2>/dev/null || true

inc="config/includes.chroot"
install -d "$inc/opt/komaros/packages" "$inc/opt/komaros/server/etc/komaros" \
    "$inc/opt/komaros/server/usr/lib/komaros" "$inc/usr/share/komaros" \
    "$inc/usr/lib/systemd/system" "$inc/usr/lib/komaros" "$inc/usr/share/komaros/server"
install -m 0644 "$DEB" "$inc/opt/komaros/packages/"
install -m 0644 "$DEB_INSTALLER" "$inc/opt/komaros/packages/"
# Test serial console unit is shipped in every ISO but only becomes active when
# the kernel command line contains komaros.test=1. Calamares finalize masks it
# on the installed target.
install -m 0644 "$ROOT/packaging/systemd/komaros-test-serial.service" "$inc/usr/lib/systemd/system/"
cp -a "$ROOT/packaging/server-edition/etc/komaros/." "$inc/opt/komaros/server/etc/komaros/"
cp -a "$ROOT/packaging/server-edition/etc/komaros/." "$inc/usr/share/komaros/server/"
install -m 0755 "$ROOT/packaging/server-edition/usr/lib/komaros/"* "$inc/opt/komaros/server/usr/lib/komaros/"
install -m 0755 "$ROOT/packaging/server-edition/usr/lib/komaros/"* "$inc/usr/lib/komaros/"
install -m 0644 "$ROOT/packaging/server-edition/systemd/"*.service \
    "$ROOT/packaging/server-edition/systemd/"*.timer "$inc/usr/lib/systemd/system/" 2>/dev/null || {
    for u in "$ROOT"/packaging/server-edition/systemd/*.service "$ROOT"/packaging/server-edition/systemd/*.timer; do
        install -m 0644 "$u" "$inc/usr/lib/systemd/system/"
    done
}
install -m 0755 "$ROOT/packaging/server-edition/calamares/scripts/calamares-finalize-server.sh" \
    "$inc/usr/lib/komaros/calamares-finalize-server.sh"

# Calamares settings, modules and branding.
install -d "$inc/opt/komaros/calamares"
cp -a "$ROOT/packaging/server-edition/calamares/settings.conf" "$inc/opt/komaros/calamares/"
cp -a "$ROOT/packaging/server-edition/calamares/modules" "$inc/opt/komaros/calamares/"
cp -a "$ROOT/packaging/calamares/branding" "$inc/opt/komaros/calamares/"
install -d "$inc/usr/share/backgrounds/komaros"
install -m 0644 "$ROOT/assets/branding/desktop/"*.png "$inc/usr/share/backgrounds/komaros/" 2>/dev/null || true
install -m 0644 "$ROOT/packaging/grub/theme.txt" "$inc/usr/share/komaros/grub-theme/theme.txt" 2>/dev/null || {
    install -d "$inc/usr/share/komaros/grub-theme"
    install -m 0644 "$ROOT/packaging/grub/theme.txt" "$inc/usr/share/komaros/grub-theme/theme.txt"
    install -m 0644 "$ROOT/packaging/grub/background.png" "$inc/usr/share/komaros/grub-theme/background.png"
}
printf '%s\n' "$VERSION" > "$inc/usr/share/komaros/VERSION"

if [[ "$ALLOW_NO_MODEL" != "1" ]]; then
    install -d "$inc/opt/komaros/models" "$inc/opt/komaros/llama" "$inc/opt/komaros/llama-vulkan"
    install -m 0644 "$MODEL_DIR/$MODEL_NAME" "$inc/opt/komaros/models/$MODEL_NAME"
    cp -a "$MODEL_DIR/llama/." "$inc/opt/komaros/llama/"
    cp -a "$MODEL_DIR/llama-vulkan/." "$inc/opt/komaros/llama-vulkan/"
    chmod 0755 "$inc/opt/komaros/llama/llama-server" "$inc/opt/komaros/llama-vulkan/llama-server"
fi

if [[ "$TEST_MODE" == "1" ]]; then
    install -m 0644 "$ROOT/packaging/systemd/komaros-test-serial.service" "$inc/usr/lib/systemd/system/"
fi

chmod 0755 config/hooks/live/*.hook.chroot config/hooks/live/*.hook.binary 2>/dev/null || true
lb build 2>&1 | tee "$BUILD/logs/server-build.log"

iso=$(ls -1 ./*.iso 2>/dev/null | head -n1 || true)
[[ -n "$iso" ]] || { echo "error: live-build produced no ISO" >&2; exit 1; }
name="KomarOS-Server-x86_64.iso"
mv "$iso" "$OUT/$name"
echo "built $OUT/$name ($(du -h "$OUT/$name" | cut -f1))"
( cd "$OUT" && sha256sum "$name" > SHA256SUMS && cat SHA256SUMS )
cat > "$OUT/manifest.json" <<EOF
{
  "product": "KomarOS Server",
  "version": "$VERSION",
  "edition": "server",
  "base": "Debian 13 (trixie)",
  "architecture": "x86_64",
  "built_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "image": "$name",
  "test_mode": "$TEST_MODE",
  "build_logs": "$BUILD/logs"
}
EOF
