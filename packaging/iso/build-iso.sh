#!/usr/bin/env bash
# Build the KomarOS Live and Installer ISOs with Debian live-build.
#
# Requirements (Debian 12 build host, root, network):
#   live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin
#   mtools dosfstools rsync curl
#
# The Rust binaries and the KomarOS .deb must have been built for Linux first:
#   cargo build --release
#   packaging/debian/build-deb.sh
#
# Output:
#   dist/iso/KomarOS-Live-x86_64.iso
#   dist/iso/KomarOS-Installer-x86_64.iso
#   dist/iso/SHA256SUMS, dist/iso/manifest.json, logs in build/iso/logs
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VARIANTS="${VARIANTS:-live installer}"
OUT="${OUT:-$ROOT/dist/iso}"
BUILD="${BUILD:-$ROOT/build/iso}"
VERSION="${VERSION:-$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
DEB_DIR="${DEB_DIR:-$ROOT/dist/linux}"
MODEL_DIR="${MODEL_DIR:-$ROOT/dist/model}"
MODEL_NAME="qwen3-0.6b-instruct-q4_k_m.gguf"
TEST_MODE="${KOMAROS_TEST_ISO:-0}"

usage() {
  cat <<EOF
Usage: build-iso.sh [options]
  --out DIR        output directory (default $OUT)
  --build DIR      build directory (default $BUILD)
  --variants "live installer"
  --deb-dir DIR    directory with komaros_*.deb (default $DEB_DIR)
  --test           add the serial root test entry (komaros.test=1) to GRUB
  -h, --help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --build) BUILD="$2"; shift 2 ;;
    --variants) VARIANTS="$2"; shift 2 ;;
    --deb-dir) DEB_DIR="$2"; shift 2 ;;
    --test) TEST_MODE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done

[[ $EUID -eq 0 ]] || { echo "error: run as root (live-build needs chroot and loop mounts)" >&2; exit 1; }
if head -n1 "$ROOT/packaging/live/common/hooks/live/0100-komaros.hook.chroot" | grep -q $'\r'; then
  echo "error: CRLF line endings in packaging/; run scripts/debian/normalize-line-endings.sh" >&2
  exit 1
fi
for tool in lb debootstrap mksquashfs xorriso; do
  command -v "$tool" >/dev/null 2>&1 || { echo "error: missing $tool" >&2; exit 1; }
done
DEB=$(ls -1 "$DEB_DIR"/komaros_*.deb 2>/dev/null | head -n1 || true)
[[ -n "$DEB" ]] || { echo "error: no komaros_*.deb in $DEB_DIR; run packaging/debian/build-deb.sh first" >&2; exit 1; }
DEB_INSTALLER=$(ls -1 "$DEB_DIR"/komaros-installer_*.deb 2>/dev/null | head -n1 || true)
[[ -n "$DEB_INSTALLER" ]] || { echo "error: no komaros-installer_*.deb in $DEB_DIR" >&2; exit 1; }
[[ -x "$ROOT/target/release/komarosd" ]] || { echo "error: target/release/komarosd missing" >&2; exit 1; }
if [[ "${KOMAROS_ALLOW_NO_MODEL:-0}" != "1" ]]; then
  [[ -f "$MODEL_DIR/$MODEL_NAME" ]] || {
    echo "error: $MODEL_DIR/$MODEL_NAME missing; run packaging/model/fetch-gguf.sh" >&2
    exit 1
  }
  [[ -x "$MODEL_DIR/llama-server" ]] || {
    echo "error: $MODEL_DIR/llama-server missing; run packaging/model/build-llama.sh" >&2
    exit 1
  }
  [[ -d "$MODEL_DIR/llama" ]] || {
    echo "error: $MODEL_DIR/llama (server libraries) missing; run packaging/model/build-llama.sh" >&2
    exit 1
  }
fi

mkdir -p "$OUT" "$BUILD/logs"
printf '%s\n' "$VARIANTS" | tr ' ' '\n' | while read -r variant; do
  [[ -n "$variant" ]] || continue
  work="$BUILD/$variant"
  echo "=== building $variant ==="
  rm -rf "$work"
  mkdir -p "$work"
  cd "$work"

  bootappend="boot=live components quiet splash console=tty0 console=ttyS0,115200n8"
  if [[ "$TEST_MODE" == "1" ]]; then
    bootappend="$bootappend komaros.test=1"
  fi

  # Valid live-build (bookworm) values: --debian-installer none|live|..., and
  # --bootloaders takes a space-separated list of syslinux,grub-pc,grub-efi.
  # Some distributions ship an older live-build without --bootloaders; fall
  # back to the configuration variable in that case.
  bootloader_args=()
  if lb config --help 2>&1 | grep -q -- '--bootloaders'; then
    bootloader_args=(--bootloaders "syslinux grub-efi")
  else
    echo "live-build has no --bootloaders; setting LB_BOOTLOADERS in config/common"
  fi

  lb_args=(
    --mode debian
    --distribution bookworm
    --archive-areas "main contrib non-free non-free-firmware"
    --debian-installer none
    --bootappend-live "$bootappend"
    --iso-application "KomarOS ${variant}"
    --iso-publisher "KomarOS"
    --iso-volume "KOMAROS_$(echo "$variant" | tr '[:lower:]' '[:upper:]')"
    --memtest none
    "${bootloader_args[@]}"
    --initramfs live-boot
  )
  # shellcheck disable=SC2086
  lb config "${lb_args[@]}" 2>&1 | tee "$BUILD/logs/$variant-lb-config.log"

  if [ ${#bootloader_args[@]} -eq 0 ]; then
    if ! grep -q '^LB_BOOTLOADERS=' config/common 2>/dev/null; then
      printf '\nLB_BOOTLOADERS="syslinux grub-efi"\n' >> config/common
    fi
  fi

  # Overlay our configuration after lb config created the skeleton.
  cp -a "$ROOT/packaging/live/common/." config/
  if [[ -d "$ROOT/packaging/live/$variant" ]]; then
    cp -a "$ROOT/packaging/live/$variant/." config/
  fi

  install -d config/includes.chroot/opt/komaros/packages
  install -m 0644 "$DEB" config/includes.chroot/opt/komaros/packages/
  install -m 0644 "$DEB_INSTALLER" config/includes.chroot/opt/komaros/packages/
  install -d config/includes.chroot/usr/share/komaros
  install -m 0644 "$ROOT/packaging/etc/komaros.toml" config/includes.chroot/usr/share/komaros/komaros.toml.default

  # Bundled small CPU model and its server. Installing from the ISO copies the
  # squashfs, so the model is available offline on the target system too.
  if [[ "${KOMAROS_ALLOW_NO_MODEL:-0}" != "1" ]]; then
    install -d config/includes.chroot/opt/komaros/models config/includes.chroot/opt/komaros/llama
    install -m 0644 "$MODEL_DIR/$MODEL_NAME" \
      config/includes.chroot/opt/komaros/models/$MODEL_NAME
    cp -a "$MODEL_DIR/llama/." config/includes.chroot/opt/komaros/llama/
    chmod 0755 config/includes.chroot/opt/komaros/llama/llama-server
  fi

  # Calamares settings and branding. They are staged outside /etc/calamares and
  # copied there by 0100-komaros.hook.chroot, which runs after the Debian
  # package has been installed (so the Debian defaults cannot overwrite them).
  install -d config/includes.chroot/opt/komaros/calamares
  cp -a "$ROOT/packaging/calamares/settings.conf" config/includes.chroot/opt/komaros/calamares/
  cp -a "$ROOT/packaging/calamares/modules" config/includes.chroot/opt/komaros/calamares/
  cp -a "$ROOT/packaging/calamares/branding" config/includes.chroot/opt/komaros/calamares/
  install -d config/includes.chroot/usr/lib/komaros
  install -m 0755 "$ROOT/packaging/calamares/scripts/calamares-finalize.sh" \
    config/includes.chroot/usr/lib/komaros/calamares-finalize.sh
  # The finalize script expects the GRUB theme in /usr/share/komaros/grub-theme.
  install -d config/includes.chroot/usr/share/komaros/grub-theme
  install -m 0644 "$ROOT/packaging/grub/theme.txt" config/includes.chroot/usr/share/komaros/grub-theme/theme.txt
  install -m 0644 "$ROOT/packaging/grub/background.png" config/includes.chroot/usr/share/komaros/grub-theme/background.png

  # GRUB menu branding: replace the live-build splash/menu text where possible.
  install -d config/includes.chroot/etc/default
  if [[ -f config/includes.chroot/etc/default/grub ]]; then
    sed -i 's/^GRUB_DISTRIBUTOR=.*/GRUB_DISTRIBUTOR="KomarOS"/' config/includes.chroot/etc/default/grub || true
  fi

  # live-build runs hooks after installing packages; add executable bit.
  chmod 0755 config/hooks/live/*.hook.chroot config/hooks/live/*.hook.binary 2>/dev/null || true

  lb build 2>&1 | tee "$BUILD/logs/$variant-build.log"

  iso=$(ls -1 ./*.iso 2>/dev/null | head -n1 || true)
  [[ -n "$iso" ]] || { echo "error: live-build produced no ISO for $variant" >&2; exit 1; }
  if [[ "$variant" == "live" ]]; then
    name="KomarOS-Live-x86_64.iso"
  else
    name="KomarOS-Installer-x86_64.iso"
  fi
  mv "$iso" "$OUT/$name"
  echo "built $OUT/$name ($(du -h "$OUT/$name" | cut -f1))"
done

( cd "$OUT" && sha256sum ./*.iso > SHA256SUMS )
cat > "$OUT/manifest.json" <<EOF
{
  "product": "KomarOS",
  "version": "$VERSION",
  "base": "Debian 12 (bookworm)",
  "architecture": "x86_64",
  "built_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "images": [
    "KomarOS-Live-x86_64.iso",
    "KomarOS-Installer-x86_64.iso"
  ],
  "test_mode": "$TEST_MODE",
  "build_logs": "$BUILD/logs"
}
EOF
echo
cat "$OUT/SHA256SUMS"
echo "manifest: $OUT/manifest.json"


