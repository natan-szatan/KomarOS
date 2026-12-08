#!/usr/bin/env bash
# Upgrade an existing KomarOS Server installation from a release archive.
# Keeps a timestamped copy of the database and configuration.
set -euo pipefail

ARCHIVE="${1:-}"
PREFIX=/usr/local/bin
DATA_DIR=/var/lib/komaros
BACKUP_DIR="$DATA_DIR/backups"

usage() {
  cat <<EOF
Usage: sudo ./upgrade.sh komaros-server-<version>-x86_64.tar.gz

The archive must contain komarosd and komaros at its root (or in ./dist/).
Before replacing the binaries, the database and configuration are copied to
$BACKUP_DIR/pre-upgrade-<timestamp>/. The service is stopped for the swap and
started again afterwards; a failed health check leaves the service stopped so
the operator can roll back.
EOF
}

if [[ -z "$ARCHIVE" || ! -f "$ARCHIVE" ]]; then usage; exit 2; fi
if [[ $EUID -ne 0 ]]; then echo "error: run as root" >&2; exit 1; fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
tar -xzf "$ARCHIVE" -C "$WORK"
find_binary() {
  local name="$1"
  find "$WORK" -maxdepth 2 -type f -name "$name" -perm -u+x | head -n1
}
NEW_DAEMON="$(find_binary komarosd)"
NEW_CLI="$(find_binary komaros)"
[[ -n "$NEW_DAEMON" && -n "$NEW_CLI" ]] || { echo "error: archive does not contain both binaries" >&2; exit 1; }

STAMP="$(date +%Y%m%d-%H%M%S)"
install -d -o komaros -g komaros -m 0750 "$BACKUP_DIR/pre-upgrade-$STAMP"
for file in komaros.toml komaros.db secrets.enc secrets.key; do
  if [[ -f "$DATA_DIR/$file" ]]; then
    cp -a "$DATA_DIR/$file" "$BACKUP_DIR/pre-upgrade-$STAMP/"
  fi
done
echo "backup written to $BACKUP_DIR/pre-upgrade-$STAMP"

systemctl stop komarosd || true
install -m 0755 "$NEW_DAEMON" "$PREFIX/komarosd.new"
install -m 0755 "$NEW_CLI" "$PREFIX/komaros.new"
mv "$PREFIX/komarosd.new" "$PREFIX/komarosd"
mv "$PREFIX/komaros.new" "$PREFIX/komaros"
systemctl start komarosd

for _ in $(seq 1 20); do
  if curl -fsS http://127.0.0.1:8080/healthz >/dev/null 2>&1; then
    echo "upgrade completed and health check passed"
    exit 0
  fi
  sleep 1
done

echo "error: komarosd did not answer /healthz after the upgrade" >&2
echo "roll back with the binaries and data in $BACKUP_DIR/pre-upgrade-$STAMP" >&2
systemctl status komarosd --no-pager --lines=20 || true
exit 1
