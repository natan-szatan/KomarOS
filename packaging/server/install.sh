#!/usr/bin/env bash
# KomarOS Server installer: adds the daemon to an existing Debian/Ubuntu system.
# It does not replace the OS, the bootloader or the network configuration.
set -euo pipefail

PREFIX=/usr/local/bin
PORT=""
NO_START=0
ASSUME_YES=0
DATA_DIR=/var/lib/komaros
UNIT_DIR=/etc/systemd/system
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"

usage() {
  cat <<EOF
Usage: sudo ./install.sh [options]

  --prefix DIR     install binaries into DIR (default /usr/local/bin)
  --port PORT      set the HTTP port in the unit (default: from config, 8080)
  --no-start       install but do not enable/start the service
  --yes            do not ask for confirmation
  -h, --help       show this help

The installer creates the system user "komaros", stores data in $DATA_DIR and
installs komarosd.service. Existing KomarOS configuration is never overwritten.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix) PREFIX="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    --no-start) NO_START=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option: $1" >&2; usage; exit 2 ;;
  esac
done

if [[ $EUID -ne 0 ]]; then
  echo "error: run as root (sudo)" >&2
  exit 1
fi

if [[ -f /etc/os-release ]]; then
  # shellcheck disable=SC1091
  . /etc/os-release
  echo "KomarOS Server installer on ${PRETTY_NAME:-unknown Linux}"
  case "${ID:-}" in
    debian|ubuntu|kali|linuxmint|pop) ;;
    *) echo "warning: ${ID:-unknown} is not a tested distribution; installation continues, but systemd and paths are assumed." ;;
  esac
else
  echo "warning: /etc/os-release missing; assuming a systemd-based Linux"
fi

if ! command -v systemctl >/dev/null 2>&1; then
  echo "error: systemd is required for the service integration" >&2
  exit 1
fi

find_binary() {
  local name="$1"
  for candidate in \
    "$ROOT_DIR/dist/$name" \
    "$ROOT_DIR/target/release/$name" \
    "$ROOT_DIR/target/x86_64-unknown-linux-gnu/release/$name"; do
    if [[ -x "$candidate" ]]; then
      echo "$candidate"
      return 0
    fi
  done
  return 1
}

DAEMON="$(find_binary komarosd)" || { echo "error: komarosd binary not found; run 'cargo build --release' or unpack the release archive first" >&2; exit 1; }
CLI="$(find_binary komaros)" || { echo "error: komaros CLI binary not found" >&2; exit 1; }

echo
echo "This will install:"
echo "  $DAEMON -> $PREFIX/komarosd"
echo "  $CLI -> $PREFIX/komaros"
echo "  service komarosd.service"
echo "  data directory $DATA_DIR (created if missing)"
echo
if [[ $ASSUME_YES -ne 1 ]]; then
  read -r -p "Continue? [y/N] " answer
  [[ "${answer:-n}" =~ ^[Yy]$ ]] || { echo "aborted"; exit 1; }
fi

if ! id komaros >/dev/null 2>&1; then
  useradd --system --home "$DATA_DIR" --shell /usr/sbin/nologin --comment "KomarOS service" komaros
  echo "created user komaros"
fi

install -d -o komaros -g komaros -m 0750 "$DATA_DIR"
install -d -m 0755 "$UNIT_DIR"
install -m 0755 "$DAEMON" "$PREFIX/komarosd"
install -m 0755 "$CLI" "$PREFIX/komaros"

UNIT="$UNIT_DIR/komarosd.service"
if [[ -f "$UNIT" ]]; then
  cp -a "$UNIT" "$UNIT.bak.$(date +%Y%m%d%H%M%S)"
  echo "existing unit backed up"
fi
install -m 0644 "$SCRIPT_DIR/../systemd/komarosd.service" "$UNIT"
if [[ -n "$PORT" ]]; then
  sed -i "s|^Environment=KOMAROS_HOME=.*|&\nEnvironment=KOMAROS_PORT=$PORT|" "$UNIT"
fi

systemctl daemon-reload
if [[ $NO_START -eq 1 ]]; then
  echo "installed; start later with: systemctl enable --now komarosd"
else
  systemctl enable --now komarosd
  sleep 2
  systemctl --no-pager --lines=5 status komarosd || true
fi

PORT_SHOWN="${PORT:-8080}"
cat <<EOF

KomarOS Server is installed.

  panel:  http://127.0.0.1:${PORT_SHOWN}/
  API:    http://127.0.0.1:${PORT_SHOWN}/v1
  data:   $DATA_DIR
  logs:   journalctl -u komarosd -f
  admin:  the first start writes $DATA_DIR/bootstrap-credentials.txt

Next steps:
  1. open the panel and log in as admin (delete the credentials file afterwards)
  2. import a GGUF model or connect Ollama in Models
  3. optionally enable Tailscale: sudo tailscale up --hostname komaros
     and set server.tailscale_bind = true in $DATA_DIR/komaros.toml

EOF
