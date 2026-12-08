#!/usr/bin/env bash
# Upgrade KomarOS Server from a release archive (.tar.gz) or a .deb.
set -euo pipefail

SOURCE="${1:-}"
PREFIX=/usr/local/bin
DATA_DIR=/var/lib/komaros
BACKUP_DIR="$DATA_DIR/backups"
[[ -n "$SOURCE" && -f "$SOURCE" ]] || { echo "usage: sudo ./upgrade.sh <archive.tar.gz|package.deb>" >&2; exit 2; }
[[ $EUID -eq 0 ]] || { echo "error: run as root" >&2; exit 1; }

STAMP="$(date +%Y%m%d-%H%M%S)"
install -d -o komaros -g komaros -m 0750 "$BACKUP_DIR/pre-upgrade-$STAMP"
for file in komaros.toml komaros.db secrets.enc secrets.key; do
  [[ -f "$DATA_DIR/$file" ]] && cp -a "$DATA_DIR/$file" "$BACKUP_DIR/pre-upgrade-$STAMP/" || true
done
echo "backup written to $BACKUP_DIR/pre-upgrade-$STAMP"

case "$SOURCE" in
  *.deb)
    systemctl stop komaros.service 2>/dev/null || true
    apt-get install -y "$SOURCE"
    systemctl start komaros.service
    ;;
  *)
    WORK="$(mktemp -d)"; trap 'rm -rf "$WORK"' EXIT
    tar -xzf "$SOURCE" -C "$WORK"
    NEW_DAEMON="$(find "$WORK" -maxdepth 2 -type f -name komarosd -perm -u+x | head -n1)"
    NEW_CLI="$(find "$WORK" -maxdepth 2 -type f -name komaros -perm -u+x | head -n1)"
    [[ -n "$NEW_DAEMON" && -n "$NEW_CLI" ]] || { echo "archive lacks binaries" >&2; exit 1; }
    systemctl stop komaros.service 2>/dev/null || true
    install -m 0755 "$NEW_DAEMON" "$PREFIX/komarosd.new"
    install -m 0755 "$NEW_CLI" "$PREFIX/komaros.new"
    mv "$PREFIX/komarosd.new" "$PREFIX/komarosd"
    mv "$PREFIX/komaros.new" "$PREFIX/komaros"
    systemctl start komaros.service
    ;;
esac

for _ in $(seq 1 30); do
  if curl -fsS --max-time 2 http://127.0.0.1:8080/healthz >/dev/null 2>&1; then
    echo "upgrade completed; health check passed"
    exit 0
  fi
  sleep 1
done
echo "error: the daemon did not answer /healthz; inspect journalctl -u komaros" >&2
systemctl status komaros.service --no-pager --lines=20 || true
exit 1
