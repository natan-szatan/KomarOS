#!/usr/bin/env bash
# Install KomarOS Server on an existing Debian/Ubuntu system.
# Prefers the .deb package; falls back to installing the release binaries.
set -euo pipefail

PREFIX=/usr/local/bin
NO_START=0
ASSUME_YES=0
DATA_DIR=/var/lib/komaros
CONFIG_DIR=/etc/komaros
LOG_DIR=/var/log/komaros
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"

usage() {
  cat <<EOF
Usage: sudo ./install.sh [options]
  --prefix DIR   binary prefix for the fallback path (default $PREFIX)
  --no-start     install without starting the service
  --yes          non-interactive confirmation
  -h, --help
Prefer: sudo apt-get install ./komaros_<version>_amd64.deb
EOF
}
while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix) PREFIX="$2"; shift 2 ;;
    --no-start) NO_START=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

[[ $EUID -eq 0 ]] || { echo "error: run as root" >&2; exit 1; }
command -v systemctl >/dev/null 2>&1 || { echo "error: systemd required" >&2; exit 1; }

DEB=$(ls -1 "$ROOT_DIR"/dist/linux/komaros_*.deb "$SCRIPT_DIR"/komaros_*.deb 2>/dev/null | head -n1 || true)
if [[ -n "$DEB" ]]; then
  echo "Installing package $DEB"
  if [[ $ASSUME_YES -ne 1 ]]; then
    read -r -p "Install KomarOS on this system? [y/N] " answer
    [[ "${answer:-n}" =~ ^[Yy]$ ]] || { echo "aborted"; exit 1; }
  fi
  apt-get install -y "$DEB"
  if [[ $NO_START -eq 0 ]]; then
    systemctl enable --now komaros.service komaros-update.timer
  fi
  echo "KomarOS installed. Panel: http://127.0.0.1:8080"
  echo "Admin credentials: $DATA_DIR/bootstrap-credentials.txt (first start)"
  exit 0
fi

# Fallback: binaries from target/release or dist/
find_binary() {
  local name="$1"
  for candidate in "$ROOT_DIR/dist/$name" "$ROOT_DIR/target/release/$name"; do
    [[ -x "$candidate" ]] && { echo "$candidate"; return 0; }
  done
  return 1
}
DAEMON="$(find_binary komarosd)" || { echo "error: komarosd not found; build it or use the .deb" >&2; exit 1; }
CLI="$(find_binary komaros)" || { echo "error: komaros not found" >&2; exit 1; }

if ! id komaros >/dev/null 2>&1; then
  adduser --system --ingroup komaros --home "$DATA_DIR" --no-create-home \
    --shell /usr/sbin/nologin --gecos "KomarOS service" komaros 2>/dev/null || {
      addgroup --system komaros
      adduser --system --ingroup komaros --home "$DATA_DIR" --no-create-home \
        --shell /usr/sbin/nologin --gecos "KomarOS service" komaros
    }
fi
install -d -o komaros -g komaros -m 0750 "$DATA_DIR" "$LOG_DIR"
install -d -o root -g komaros -m 0750 "$CONFIG_DIR"
if [[ ! -f "$CONFIG_DIR/komaros.toml" ]]; then
  install -m 0660 -o root -g komaros "$ROOT_DIR/packaging/etc/komaros.toml" "$CONFIG_DIR/komaros.toml"
fi
install -m 0755 "$DAEMON" "$PREFIX/komarosd"
install -m 0755 "$CLI" "$PREFIX/komaros"
install -d /usr/lib/komaros /usr/lib/systemd/system
install -m 0755 "$ROOT_DIR/packaging/calamares/scripts/calamares-finalize.sh" /usr/lib/komaros/
install -m 0644 "$ROOT_DIR/packaging/systemd/komaros.service" /usr/lib/systemd/system/
install -m 0644 "$ROOT_DIR/packaging/systemd/komaros-firstboot.service" /usr/lib/systemd/system/
install -m 0644 "$ROOT_DIR/packaging/systemd/komaros-update.service" /usr/lib/systemd/system/
install -m 0644 "$ROOT_DIR/packaging/systemd/komaros-update.timer" /usr/lib/systemd/system/
install -m 0644 "$ROOT_DIR/packaging/sysusers/komaros.tmpfiles" /usr/lib/tmpfiles.d/komaros.conf
install -m 0644 "$ROOT_DIR/packaging/sysusers/komaros.sysusers" /usr/lib/sysusers.d/komaros.conf
systemd-tmpfiles --create /usr/lib/tmpfiles.d/komaros.conf 2>/dev/null || true
systemctl daemon-reload
if [[ $NO_START -eq 0 ]]; then
  systemctl enable --now komaros.service komaros-update.timer
fi
sleep 2
systemctl --no-pager --lines=5 status komaros.service || true
echo "KomarOS installed. Panel: http://127.0.0.1:8080"
