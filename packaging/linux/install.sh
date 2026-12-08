#!/usr/bin/env bash
# KomarOS Linux installer entry point.
#
# Two clearly separate operations:
#   --app      install the KomarOS application (daemon, panel, CLI) on THIS system
#   --system   install a complete KomarOS system on a disk (destructive)
#
# The full-system path uses komaros-installer. It never touches a disk without
# the plan and the WIPE-* confirmation token.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODE=""
DISK=""
DRY_RUN=0
ASSUME_YES=0
EXTRA=()

usage() {
  cat <<EOF
Usage: sudo ./install.sh --app [--deb FILE] [--yes]
       sudo ./install.sh --system [--disk /dev/sdX] [--dry-run]

  --app            install KomarOS as an application on the current system
                   (daemon, panel, CLI, systemd services, desktop entries)
  --system         install a complete KomarOS system on a disk; destructive
  --disk DEVICE    target disk for --system (the wizard asks if omitted)
  --deb FILE       app package to install (default: komaros_*.deb next to this script)
  --dry-run        print actions without changing anything
  --yes            non-interactive confirmation for --app
  -h, --help       this help

This script does not replace the bootloader of the current system in --app mode.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) MODE=app; shift ;;
    --system) MODE=system; shift ;;
    --disk) DISK="$2"; shift 2 ;;
    --deb) EXTRA+=("--deb" "$2"); shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option: $1" >&2; usage; exit 2 ;;
  esac
done

if [[ -z "$MODE" ]]; then usage; exit 2; fi
if [[ $EUID -ne 0 ]]; then
  echo "error: this operation requires root (sudo)." >&2
  exit 1
fi
if [[ "$(uname -m)" != "x86_64" ]]; then
  echo "error: only x86_64 is supported by these packages (found $(uname -m))." >&2
  exit 1
fi
if [[ ! -f /etc/os-release ]]; then
  echo "error: /etc/os-release is missing; cannot verify the distribution." >&2
  exit 1
fi
. /etc/os-release
case "${ID:-} ${ID_LIKE:-}" in
  *debian*|*ubuntu*|*mint*) ;;
  *) echo "warning: ${PRETTY_NAME:-unknown} is not Debian-based; the packages may not be compatible." ;;
esac
if ! command -v systemctl >/dev/null 2>&1; then
  echo "error: systemd is required." >&2
  exit 1
fi
if ! dpkg --print-architecture >/dev/null 2>&1; then
  echo "error: dpkg is required (Debian-based system)." >&2
  exit 1
fi

available_kb=$(df -Pk / | awk 'NR==2 {print $4}')
if [[ "$MODE" == "app" && "$available_kb" -lt 2097152 ]]; then
  echo "error: at least 2 GB free space is required for the application." >&2
  exit 1
fi

run() {
  if [[ $DRY_RUN -eq 1 ]]; then
    printf '[dry-run] %s\n' "$*"
  else
    "$@"
  fi
}

finish() {
  echo
  if [[ $DRY_RUN -eq 1 ]]; then
    echo "dry-run completed; nothing was changed."
    return 0
  fi
  if command -v komaros >/dev/null 2>&1; then
    komaros doctor || true
  fi
  echo "KomarOS: http://127.0.0.1:8080 (login credentials in /var/lib/komaros/bootstrap-credentials.txt)"
}

if [[ "$MODE" == "app" ]]; then
  echo "== KomarOS application install =="
  echo "This installs services on the CURRENT system. It does not partition disks."
  DEB=""
  i=0
  while [[ $i -lt ${#EXTRA[@]} ]]; do
    if [[ "${EXTRA[$i]}" == "--deb" ]]; then DEB="${EXTRA[$((i+1))]}"; fi
    i=$((i+2))
  done
  if [[ -z "$DEB" ]]; then
    DEB=$(ls -1 "$SCRIPT_DIR"/komaros_*.deb 2>/dev/null | head -n1 || true)
  fi
  [[ -n "$DEB" && -f "$DEB" ]] || { echo "error: komaros_*.deb not found next to this script; pass --deb FILE." >&2; exit 1; }
  echo "package: $DEB"
  if [[ $DRY_RUN -eq 0 && $ASSUME_YES -ne 1 ]]; then
    read -r -p "Install KomarOS on this system? [y/N] " answer
    [[ "${answer:-n}" =~ ^[Yy]$ ]] || { echo "aborted"; exit 1; }
  fi
  if command -v apt-get >/dev/null 2>&1; then
    run apt-get install -y "$DEB"
  else
    run dpkg -i "$DEB"
    run apt-get -f install -y
  fi
  # Verify the service really is present.
  if [[ $DRY_RUN -eq 0 ]]; then
    systemctl is-enabled komaros.service >/dev/null 2>&1 || echo "warning: komaros.service is not enabled" >&2
    systemctl is-active komaros.service >/dev/null 2>&1 || systemctl start komaros.service || true
    sleep 2
    if ! systemctl is-active --quiet komaros.service; then
      echo "error: komaros.service did not start; inspect journalctl -u komaros" >&2
      exit 1
    fi
    if ! curl -fsS --max-time 3 http://127.0.0.1:8080/healthz >/dev/null 2>&1; then
      echo "warning: the panel is not answering /healthz yet; check journalctl -u komaros" >&2
    fi
  fi
  finish
  exit 0
fi

echo "== KomarOS full-system install =="
echo "WARNING: this writes a disk. The current system is not modified."
echo "The target's partition table and data will be destroyed."
if [[ $DRY_RUN -eq 0 ]]; then
  if [[ $ASSUME_YES -ne 1 ]]; then
    read -r -p "Continue to the disk installer? [y/N] " answer
    [[ "${answer:-n}" =~ ^[Yy]$ ]] || { echo "aborted"; exit 1; }
  fi
fi

if ! command -v komaros-installer >/dev/null 2>&1; then
  INSTALLER_DEB=$(ls -1 "$SCRIPT_DIR"/komaros-installer_*.deb 2>/dev/null | head -n1 || true)
  [[ -n "$INSTALLER_DEB" ]] || {
    echo "error: komaros-installer is not installed and komaros-installer_*.deb is missing." >&2
    exit 1
  }
  run apt-get install -y "$INSTALLER_DEB"
fi

if [[ -n "$DISK" ]]; then
  run komaros-installer plan --disk "$DISK" --mode desktop --user operator
  echo "Review the generated plan, then run:"
  echo "  sudo komaros-installer install --plan komaros-install-plan.json --confirm WIPE-..."
else
  run komaros-installer
fi
finish

