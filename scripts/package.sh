#!/usr/bin/env bash
# Build release binaries and a distributable tarball with checksums.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
VERSION="$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"version":"\([^"]*\)".*/\1/p' | head -n1)"
TARGET="$(rustc -vV | sed -n 's/^host: //p')"
NAME="komaros-$VERSION-$TARGET"
DIST="$ROOT/dist"
STAGE="$ROOT/target/package/$NAME"

cargo build --release --workspace

rm -rf "$STAGE"
mkdir -p "$STAGE" "$DIST"
install -m 0755 target/release/komarosd "$STAGE/"
install -m 0755 target/release/komaros "$STAGE/"
install -m 0755 target/release/komaros-installer "$STAGE/"
cp -a README.md LICENSE "$STAGE/"
cp -a packaging "$STAGE/"
cp -a docs "$STAGE/"
if [[ -d web ]]; then cp -a web "$STAGE/"; fi

tar -C "$ROOT/target/package" -czf "$DIST/$NAME.tar.gz" "$NAME"
( cd "$DIST" && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256" )

echo "release: $DIST/$NAME.tar.gz"
cat "$DIST/$NAME.tar.gz.sha256"
