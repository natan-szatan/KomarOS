#!/usr/bin/env bash
# Remove KomarOS from a server. Data is kept unless --purge is given.
set -euo pipefail

PURGE=0
ASSUME_YES=0
PREFIX=/usr/local/bin
DATA_DIR=/var/lib/komaros
CONFIG_DIR=/etc/komaros
LOG_DIR=/var/log/komaros

while [[ $# -gt 0 ]]; do
  case "$1" in
    --purge) PURGE=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    --prefix) PREFIX="$2"; shift 2 ;;
    -h|--help) echo "Usage: sudo ./uninstall.sh [--purge] [--yes] [--prefix DIR]"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[[ $EUID -eq 0 ]] || { echo "error: run as root" >&2; exit 1; }

if dpkg -s komaros >/dev/null 2>&1; then
  apt-get remove -y komaros || true
fi
for unit in komaros.service komaros-firstboot.service komaros-update.timer komaros-update.service; do
  systemctl stop "$unit" 2>/dev/null || true
  systemctl disable "$unit" 2>/dev/null || true
  rm -f "/usr/lib/systemd/system/$unit" "/etc/systemd/system/$unit"
done
systemctl daemon-reload || true
rm -f "$PREFIX/komarosd" "$PREFIX/komaros" "$PREFIX/komaros-open-panel" "$PREFIX/komaros-control-center"
echo "binaries, units and panel helpers removed"

if [[ $PURGE -eq 1 ]]; then
  echo "WARNING: --purge deletes $DATA_DIR, $CONFIG_DIR and $LOG_DIR."
  if [[ $ASSUME_YES -ne 1 ]]; then
    read -r -p "Type DELETE-KOMAROS-DATA to continue: " answer
    [[ "$answer" == "DELETE-KOMAROS-DATA" ]] || { echo "purge aborted"; exit 1; }
  fi
  rm -rf "$DATA_DIR" "$CONFIG_DIR" "$LOG_DIR"
  id komaros >/dev/null 2>&1 && userdel komaros 2>/dev/null || true
  echo "data, configuration and service user removed"
else
  echo "data kept in $DATA_DIR; configuration in $CONFIG_DIR"
fi
