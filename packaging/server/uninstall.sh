#!/usr/bin/env bash
# Remove KomarOS from a server. Data is kept unless --purge is given.
set -euo pipefail

PURGE=0
ASSUME_YES=0
PREFIX=/usr/local/bin
DATA_DIR=/var/lib/komaros
UNIT=/etc/systemd/system/komarosd.service

while [[ $# -gt 0 ]]; do
  case "$1" in
    --purge) PURGE=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    --prefix) PREFIX="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: sudo ./uninstall.sh [--purge] [--yes] [--prefix DIR]"
      exit 0
      ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

if [[ $EUID -ne 0 ]]; then echo "error: run as root" >&2; exit 1; fi

if systemctl list-unit-files | grep -q '^komarosd.service'; then
  systemctl stop komarosd || true
  systemctl disable komarosd || true
fi
rm -f "$UNIT"
systemctl daemon-reload || true
rm -f "$PREFIX/komarosd" "$PREFIX/komaros"

echo "binaries and service removed"

if [[ $PURGE -eq 1 ]]; then
  echo
  echo "WARNING: --purge deletes $DATA_DIR (database, config, secrets, models)."
  if [[ $ASSUME_YES -ne 1 ]]; then
    read -r -p "Type DELETE-KOMAROS-DATA to continue: " answer
    [[ "$answer" == "DELETE-KOMAROS-DATA" ]] || { echo "purge aborted"; exit 1; }
  fi
  rm -rf "$DATA_DIR"
  echo "data directory removed"
  if id komaros >/dev/null 2>&1; then
    userdel komaros 2>/dev/null || true
    echo "user komaros removed"
  fi
else
  echo "data kept in $DATA_DIR (remove with --purge)"
fi
