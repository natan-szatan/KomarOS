#!/usr/bin/env bash
# Build the KomarOS Linux packages from release binaries.
#
# Runs on Debian/Ubuntu. Produces:
#   dist/linux/komaros_<version>_amd64.deb
#   dist/linux/komaros-installer_<version>_amd64.deb
#   dist/linux/komaros-installer-x86_64.AppImage  (if appimagetool is available)
#
# The daemon package installs services and the panel; the installer package is a
# separate tool for writing a full KomarOS system to a disk.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN_DIR="${BIN_DIR:-$ROOT/target/release}"
OUT="${OUT:-$ROOT/dist/linux}"
VERSION="${VERSION:-$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
ARCH="${ARCH:-amd64}"
WORK="$ROOT/build/deb"
APPIMAGE="${APPIMAGE:-1}"

usage() {
  cat <<EOF
Usage: build-deb.sh [options]
  --version VERSION   package version (default $VERSION)
  --bin-dir DIR       directory with Linux release binaries (default $BIN_DIR)
  --out DIR           output directory (default $OUT)
  --no-appimage       skip the AppImage build
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --bin-dir) BIN_DIR="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    --no-appimage) APPIMAGE=0; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done

for tool in dpkg-deb install sed file; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing $tool (run on Debian)" >&2; exit 1; }
done
if head -n1 "$ROOT/packaging/calamares/scripts/calamares-finalize.sh" | grep -q $'\r'; then
  echo "error: CRLF line endings in packaging/; run scripts/debian/normalize-line-endings.sh" >&2
  exit 1
fi
for binary in komarosd komaros komaros-installer; do
  [[ -x "$BIN_DIR/$binary" ]] || { echo "missing $BIN_DIR/$binary; build the Linux release first" >&2; exit 1; }
done
file "$BIN_DIR/komarosd" | grep -q ELF || { echo "$BIN_DIR/komarosd is not a Linux ELF binary" >&2; exit 1; }

rm -rf "$WORK"
mkdir -p "$OUT" "$WORK"

stage_common() {
  local pkg="$1"
  local root="$WORK/$pkg"
  mkdir -p "$root/DEBIAN"
  install -d "$root/usr/bin" "$root/usr/lib/komaros" "$root/usr/lib/systemd/system" \
    "$root/usr/lib/tmpfiles.d" "$root/usr/lib/sysusers.d" "$root/etc/komaros" \
    "$root/usr/share/komaros" "$root/usr/share/doc/komaros"
  install -m 0755 "$BIN_DIR/komarosd" "$root/usr/bin/komarosd"
  install -m 0755 "$BIN_DIR/komaros" "$root/usr/bin/komaros"
  install -m 0644 "$ROOT/packaging/systemd/komaros.service" "$root/usr/lib/systemd/system/"
  install -m 0644 "$ROOT/packaging/systemd/komaros-firstboot.service" "$root/usr/lib/systemd/system/"
  install -m 0644 "$ROOT/packaging/systemd/komaros-update.service" "$root/usr/lib/systemd/system/"
  install -m 0644 "$ROOT/packaging/systemd/komaros-update.timer" "$root/usr/lib/systemd/system/"
  install -m 0644 "$ROOT/packaging/systemd/komaros-llama.service" "$root/usr/lib/systemd/system/"
  if [ -d "$ROOT/dist/model/llama" ]; then
    install -d "$root/opt/komaros/llama"
    cp -a "$ROOT/dist/model/llama/." "$root/opt/komaros/llama/"
    chmod 0755 "$root/opt/komaros/llama/llama-server"
  fi
  if [ -x "$ROOT/dist/model/llama-vulkan/llama-server" ]; then
    install -d "$root/opt/komaros/llama-vulkan"
    cp -a "$ROOT/dist/model/llama-vulkan/." "$root/opt/komaros/llama-vulkan/"
    chmod 0755 "$root/opt/komaros/llama-vulkan/llama-server"
  fi
  printf '%s\n' "$VERSION" > "$root/usr/share/komaros/VERSION"
  install -m 0644 "$ROOT/packaging/sysusers/komaros.tmpfiles" "$root/usr/lib/tmpfiles.d/komaros.conf"
  install -m 0644 "$ROOT/packaging/sysusers/komaros.sysusers" "$root/usr/lib/sysusers.d/komaros.conf"
  install -m 0644 "$ROOT/packaging/etc/komaros.toml" "$root/etc/komaros/komaros.toml"
  install -m 0644 "$ROOT/packaging/etc/komaros.toml" "$root/usr/share/komaros/komaros.toml.default"
  install -m 0755 "$ROOT/packaging/calamares/scripts/calamares-finalize.sh" "$root/usr/lib/komaros/calamares-finalize.sh"
  install -m 0755 "$ROOT/packaging/desktop/usr/bin/komaros-open-panel" "$root/usr/bin/komaros-open-panel"
  install -m 0755 "$ROOT/packaging/desktop/usr/bin/komaros-control-center" "$root/usr/bin/komaros-control-center"
  # XFCE names monitors after the real output, so the wallpaper is applied at
  # session start instead of relying on a static xfconf file. The launcher
  # trust helper runs in the session because GVFS metadata cannot be written
  # correctly inside a build chroot.
  for tool in komaros-wallpaper komaros-wallpapers komaros-desktop-trust \
              komaros-firstrun komaros-fetch-model komaros-live-update \
              komaros-live-update-watch komaros-install komaros-installer-logs; do
    install -m 0755 "$ROOT/packaging/desktop/usr/bin/$tool" "$root/usr/bin/$tool"
  done
  install -d "$root/etc/xdg/autostart"
  for entry in komaros-wallpaper komaros-desktop-trust komaros-firstrun \
               komaros-live-update; do
    install -m 0644 "$ROOT/packaging/desktop/etc/xdg/autostart/$entry.desktop" \
      "$root/etc/xdg/autostart/$entry.desktop"
  done
  install -d "$root/etc/xdg"
  install -m 0644 "$ROOT/packaging/desktop/etc/xdg/mimeapps.list" "$root/etc/xdg/mimeapps.list"
  cp -a "$ROOT/packaging/desktop/usr/share/applications/." "$root/usr/share/applications/" 2>/dev/null || {
    install -d "$root/usr/share/applications"
    cp -a "$ROOT/packaging/desktop/usr/share/applications/." "$root/usr/share/applications/"
  }
  install -m 0755 "$ROOT/packaging/desktop/etc/profile.d/komaros-motd.sh" "$root/etc/profile.d/komaros-motd.sh" 2>/dev/null || {
    install -d "$root/etc/profile.d"
    install -m 0755 "$ROOT/packaging/desktop/etc/profile.d/komaros-motd.sh" "$root/etc/profile.d/komaros-motd.sh"
  }

  # Branding: wallpapers, icons, Plymouth, GRUB.
  install -d "$root/usr/share/backgrounds/komaros" "$root/usr/share/plymouth/themes/komaros" \
    "$root/usr/share/grub/themes/komaros" "$root/usr/share/icons/hicolor"
  install -m 0644 "$ROOT/assets/branding/desktop/"*.png "$root/usr/share/backgrounds/komaros/"
  install -m 0644 "$ROOT/packaging/plymouth/komaros/"* "$root/usr/share/plymouth/themes/komaros/"
  install -m 0644 "$ROOT/packaging/grub/theme.txt" "$root/usr/share/grub/themes/komaros/theme.txt"
  install -m 0644 "$ROOT/packaging/grub/background.png" "$root/usr/share/grub/themes/komaros/background.png"
  # Calamares finalisation copies this directory into the installed /boot/grub.
  install -d "$root/usr/share/komaros/grub-theme"
  install -m 0644 "$ROOT/packaging/grub/theme.txt" "$root/usr/share/komaros/grub-theme/theme.txt"
  install -m 0644 "$ROOT/packaging/grub/background.png" "$root/usr/share/komaros/grub-theme/background.png"
  for size in 16 32 48 64 128 256 512; do
    install -d "$root/usr/share/icons/hicolor/${size}x${size}/apps"
    install -m 0644 "$ROOT/assets/branding/icons/app/${size}.png" \
      "$root/usr/share/icons/hicolor/${size}x${size}/apps/komaros.png"
  done
  for module in ai-models agents code terminal hardware security network storage power settings plugins installer; do
    if [[ -f "$ROOT/assets/branding/icons/modules/$module/icon.svg" ]]; then
      install -d "$root/usr/share/icons/hicolor/scalable/apps"
      install -m 0644 "$ROOT/assets/branding/icons/modules/$module/icon.svg" \
        "$root/usr/share/icons/hicolor/scalable/apps/komaros-$module.svg"
    fi
  done
  install -d "$root/usr/share/icons/hicolor/scalable/apps"
  install -m 0644 "$ROOT/assets/branding/icons/app/komaros.svg" "$root/usr/share/icons/hicolor/scalable/apps/komaros.svg"
  # Desktop entries reference names such as komaros-installer / komaros-ai;
  # provide those names instead of letting the desktop fall back to a generic
  # icon.
  install -d "$root/usr/share/icons/hicolor/256x256/apps"
  for alias in komaros-installer komaros-hardware komaros-control-center komaros-ai; do
    case "$alias" in
      komaros-ai) module=ai-models ;;
      *) module=${alias#komaros-} ;;
    esac
    src="$ROOT/assets/branding/icons/modules/$module/icon.svg"
    [[ -f "$src" ]] && install -m 0644 "$src" "$root/usr/share/icons/hicolor/scalable/apps/$alias.svg"
    install -m 0644 "$ROOT/assets/branding/icons/app/256.png" "$root/usr/share/icons/hicolor/256x256/apps/$alias.png"
  done

  # Desktop session configuration (wallpaper, greeter, theme). The xfconf
  # channel files go into /etc/skel so they never collide with the files owned
  # by xfce4-settings/xfwm4 in /etc/xdg.
  # Server Edition units, scripts and configuration ship in the same package;
  # the Server ISO enables them, while the desktop services stay unchanged.
  install -d "$root/usr/lib/komaros" "$root/usr/share/komaros/server"
  for unit in "$ROOT"/packaging/server-edition/systemd/*.service \
              "$ROOT"/packaging/server-edition/systemd/*.timer; do
    install -m 0644 "$unit" "$root/usr/lib/systemd/system/"
  done
  for script in "$ROOT"/packaging/server-edition/usr/lib/komaros/*; do
    install -m 0755 "$script" "$root/usr/lib/komaros/"
  done
  install -m 0644 "$ROOT"/packaging/server-edition/etc/komaros/* "$root/usr/share/komaros/server/"
  for cfg in server.toml ai-cpu.toml ai-gpu.toml battery.toml network.toml tools.toml rea-mcp.json; do
    [ -f "$ROOT/packaging/server-edition/etc/komaros/$cfg" ] || continue
    if [ ! -e "$root/etc/komaros/$cfg" ]; then
      install -m 0664 "$ROOT/packaging/server-edition/etc/komaros/$cfg" "$root/etc/komaros/$cfg"
    fi
  done
  install -d "$root/etc/lightdm/lightdm-gtk-greeter.conf.d" \
    "$root/etc/skel/Desktop" \
    "$root/etc/skel/.config/xfce4/xfconf/xfce-perchannel-xml"
  install -m 0644 "$ROOT/packaging/desktop/etc/lightdm/lightdm-gtk-greeter.conf.d/50-komaros.conf" \
    "$root/etc/lightdm/lightdm-gtk-greeter.conf.d/50-komaros.conf"
  for channel in xfce4-desktop xsettings xfwm4; do
    install -m 0644 "$ROOT/packaging/desktop/etc/skel/.config/xfce4/xfconf/xfce-perchannel-xml/$channel.xml" \
      "$root/etc/skel/.config/xfce4/xfconf/xfce-perchannel-xml/$channel.xml"
  done
  install -m 0755 "$ROOT/packaging/desktop/etc/skel/Desktop/"*.desktop "$root/etc/skel/Desktop/" 2>/dev/null || true

  # Documentation excerpts shipped with the package.
  install -m 0644 "$ROOT/README.md" "$root/usr/share/doc/komaros/README.md"
  install -m 0644 "$ROOT/docs/INSTALL.md" "$root/usr/share/doc/komaros/INSTALL.md"
  install -m 0644 "$ROOT/docs/SECURITY.md" "$root/usr/share/doc/komaros/SECURITY.md"
  install -m 0644 "$ROOT/LICENSE" "$root/usr/share/doc/komaros/copyright"

  cat > "$root/DEBIAN/control" <<EOF
Package: komaros
Version: $VERSION
Section: misc
Priority: optional
Architecture: $ARCH
Maintainer: KomarOS <maintainers@komaros.local>
Depends: libc6 (>= 2.31), systemd, adduser, init-system-helpers, ca-certificates
Recommends: ollama | llama.cpp, tesseract-ocr, poppler-utils, plymouth, xfce4, lightdm, mousepad, xfce4-power-manager, arc-theme, elementary-xfce-icon-theme
Suggests: nvidia-driver | firmware-amd-graphics, tailscale, bubblewrap
Homepage: https://komaros.local
Description: KomarOS local AI system
 KomarOS is a local-first AI environment with a web panel, OpenAI-compatible
 API, multi-agent orchestration, code intelligence and permissioned system
 tooling. This package installs the daemon, CLI, services, panel assets and
 desktop integration. It does not install model weights.
EOF
  cat > "$root/DEBIAN/conffiles" <<'EOF'
/etc/komaros/komaros.toml
EOF
  cat > "$root/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e

if ! getent group komaros >/dev/null 2>&1; then
    addgroup --system komaros
fi
if ! getent passwd komaros >/dev/null 2>&1; then
    adduser --system --ingroup komaros --home /var/lib/komaros \
        --no-create-home --shell /usr/sbin/nologin \
        --gecos "KomarOS service" komaros >/dev/null
fi

# GPU/Vulkan render nodes are group-owned by render (0660). Add the service
# user and existing sudo administrators so Vulkan acceleration works.
if getent group render >/dev/null 2>&1; then
    usermod -aG render komaros >/dev/null 2>&1 || true
    for member in $(getent group sudo 2>/dev/null | cut -d: -f4 | tr ',' ' '); do
        usermod -aG render "$member" >/dev/null 2>&1 || true
    done
fi

install -d -o komaros -g komaros -m 0750 /var/lib/komaros /var/lib/komaros/models /var/log/komaros
chown komaros:komaros /var/lib/komaros/models 2>/dev/null || true
chmod 0750 /var/lib/komaros/models 2>/dev/null || true
install -d -m 0755 -o root -g komaros /etc/komaros
if [ ! -e /etc/komaros/komaros.toml ]; then
    install -m 0664 -o root -g komaros /usr/share/komaros/komaros.toml.default /etc/komaros/komaros.toml
fi
chown root:komaros /etc/komaros/komaros.toml 2>/dev/null || true
chmod 0664 /etc/komaros/komaros.toml 2>/dev/null || true
if [ -d /var/lib/komaros ]; then
    chown komaros:komaros /var/lib/komaros
fi

if command -v systemd-sysusers >/dev/null 2>&1; then
    systemd-sysusers /usr/lib/sysusers.d/komaros.conf >/dev/null 2>&1 || true
fi
if command -v systemd-tmpfiles >/dev/null 2>&1; then
    systemd-tmpfiles --create /usr/lib/tmpfiles.d/komaros.conf >/dev/null 2>&1 || true
fi

if [ -d /run/systemd/system ] && [ -z "${DPKG_ROOT:-}" ]; then
    systemctl daemon-reload >/dev/null 2>&1 || true
    if systemctl is-enabled komaros-api.service >/dev/null 2>&1; then
        # Server Edition: keep desktop units masked, expose the emergency
        # console on tty2 and clean up the kernel console for older installs.
        # Migrate 0.3.4-generation configs to the 4096-context Qwen3-1.7B
        # defaults without touching configs the administrator already changed.
        for cfg in server.toml ai-cpu.toml ai-gpu.toml; do
            if [ ! -f "/etc/komaros/$cfg" ] && [ -f "/usr/share/komaros/server/$cfg" ]; then
                install -m 0664 -o root -g komaros "/usr/share/komaros/server/$cfg" "/etc/komaros/$cfg"
            elif [ -f "/etc/komaros/$cfg" ] && [ -f "/usr/share/komaros/server/$cfg" ]; then
                if grep -qE '^(model_name = "qwen3-0\.6b-instruct"|model = "/opt/komaros/models/qwen3-0\.6b-instruct|default_model = "qwen3-0\.6b-instruct"|context = 2048|context_tokens = 2048)' "/etc/komaros/$cfg"; then
                    install -m 0664 -o root -g komaros "/usr/share/komaros/server/$cfg" "/etc/komaros/$cfg"
                fi
            fi
        done
        systemctl enable getty@tty2.service >/dev/null 2>&1 || true
        systemctl start --no-block getty@tty2.service >/dev/null 2>&1 || true
        if [ -f /etc/default/grub ] && ! grep -q 'loglevel=3' /etc/default/grub; then
            sed -i 's/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="quiet loglevel=3"/' /etc/default/grub >/dev/null 2>&1 || true
            if command -v update-grub >/dev/null 2>&1; then
                update-grub >/dev/null 2>&1 || true
            fi
        fi
    else
        systemctl enable komaros.service >/dev/null 2>&1 || true
        systemctl enable komaros-firstboot.service >/dev/null 2>&1 || true
        systemctl enable komaros-update.timer >/dev/null 2>&1 || true
        if [ -x /opt/komaros/llama/llama-server ] && \
           [ -f /opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf ]; then
            systemctl enable komaros-llama.service >/dev/null 2>&1 || true
            systemctl restart komaros-llama.service >/dev/null 2>&1 || true
        fi
        if [ -x /usr/bin/komarosd ]; then
            systemctl restart komaros.service >/dev/null 2>&1 || true
        fi
    fi
fi

if [ ! -e /var/lib/komaros/.firstboot-done ]; then
    echo "KomarOS: first boot setup will run on the next boot (or run: komaros firstboot)."
fi
exit 0
POST
  cat > "$root/DEBIAN/prerm" <<'PRE'
#!/bin/sh
set -e
if [ -d /run/systemd/system ] && [ -z "${DPKG_ROOT:-}" ]; then
    case "$1" in
        remove|deconfigure)
            systemctl stop komaros.service >/dev/null 2>&1 || true
            systemctl disable komaros.service >/dev/null 2>&1 || true
            systemctl disable komaros-firstboot.service >/dev/null 2>&1 || true
            systemctl disable komaros-update.timer >/dev/null 2>&1 || true
            ;;
    esac
fi
exit 0
PRE
  chmod 0755 "$root/DEBIAN/postinst" "$root/DEBIAN/prerm"
  dpkg-deb --root-owner-group --build "$root" "$OUT/komaros_${VERSION}_${ARCH}.deb"
}

stage_common komaros

# --- installer package -------------------------------------------------------
INST="$WORK/komaros-installer"
mkdir -p "$INST/DEBIAN" "$INST/usr/bin" "$INST/usr/share/doc/komaros-installer"
install -m 0755 "$BIN_DIR/komaros-installer" "$INST/usr/bin/komaros-installer"
# The desktop entry is shipped by the `komaros` package (it launches this tool);
# duplicating it here makes dpkg refuse to unpack both packages together.
install -m 0644 "$ROOT/docs/INSTALLER_GUIDE.md" "$INST/usr/share/doc/komaros-installer/INSTALLER_GUIDE.md" 2>/dev/null || true
cat > "$INST/DEBIAN/control" <<EOF
Package: komaros-installer
Version: $VERSION
Section: admin
Priority: optional
Architecture: $ARCH
Maintainer: KomarOS <maintainers@komaros.local>
Depends: libc6 (>= 2.31), debootstrap, parted, gdisk, dosfstools, e2fsprogs, util-linux, rsync, grub-pc-bin, grub-efi-amd64-bin, kmod, pciutils, usbutils, mount
Recommends: squashfs-tools, btrfs-progs, xfsprogs
Homepage: https://komaros.local
Description: KomarOS full-system installer
 Installs a complete KomarOS/Debian system on a selected disk. The installer
 refuses the running-system disk, validates the target repeatedly, supports
 UEFI and BIOS, and requires an exact confirmation token. This is separate from
 installing the KomarOS application on the current system.
EOF
dpkg-deb --root-owner-group --build "$INST" "$OUT/komaros-installer_${VERSION}_${ARCH}.deb"

# --- AppImage ---------------------------------------------------------------
if [[ "$APPIMAGE" -eq 1 ]]; then
  if command -v appimagetool >/dev/null 2>&1 || [[ -x "$ROOT/tools/appimagetool-x86_64.AppImage" ]]; then
    APP="$WORK/AppDir"
    mkdir -p "$APP/usr/bin" "$APP/usr/share/applications" "$APP/usr/share/icons/hicolor/256x256/apps"
    install -m 0755 "$BIN_DIR/komaros-installer" "$APP/usr/bin/komaros-installer"
    install -m 0644 "$ROOT/packaging/desktop/usr/share/applications/komaros-installer.desktop" \
      "$APP/komaros-installer.desktop"
    install -m 0644 "$ROOT/assets/branding/icons/app/256.png" "$APP/komaros.png"
    # appimagetool matches the icon name to Icon= in the desktop file and wants
    # a .DirIcon; both must exist or the bundle is not desktop-integratable.
    install -m 0644 "$ROOT/assets/branding/icons/app/256.png" "$APP/komaros-installer.png"
    install -m 0644 "$ROOT/assets/branding/icons/app/256.png" "$APP/.DirIcon"
    cat > "$APP/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
if [ "$(id -u)" -ne 0 ]; then
    echo "KomarOS Installer needs root to write a disk."
    echo "Run: sudo $0 $*"
    exit 1
fi
exec "$HERE/usr/bin/komaros-installer" "$@"
APPRUN
    chmod 0755 "$APP/AppRun" "$APP/komaros-installer.desktop"
    TOOL="appimagetool"
    RUNTIME_ARG=()
    if ! command -v appimagetool >/dev/null 2>&1; then
      TOOL="$ROOT/tools/appimagetool-x86_64.AppImage"
      export APPIMAGE_EXTRACT_AND_RUN=1
    fi
    if [ -f "$ROOT/tools/appimage-runtime" ]; then
      RUNTIME_ARG=(--runtime-file "$ROOT/tools/appimage-runtime")
    fi
    ARCH=x86_64 "$TOOL" "${RUNTIME_ARG[@]}" "$APP" "$OUT/komaros-installer-x86_64.AppImage" || \
      echo "warning: AppImage build failed; the .deb packages are still valid" >&2
  else
    echo "appimagetool not found; skipping AppImage (install it or set PATH)" >&2
  fi
fi

( cd "$OUT" && sha256sum komaros_* komaros-installer_* 2>/dev/null > SHA256SUMS || true )
cat > "$OUT/manifest.json" <<EOF
{
  "product": "KomarOS",
  "version": "$VERSION",
  "architecture": "$ARCH",
  "built_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "packages": [
    "komaros_${VERSION}_${ARCH}.deb",
    "komaros-installer_${VERSION}_${ARCH}.deb"
  ]
}
EOF
ls -lh "$OUT"

