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

# Windows release binaries get the official icon and version resources before
# they are copied into the archive.
if [[ "$(uname -s)" == MINGW* || "$(uname -s)" == MSYS* ]]; then
  if command -v powershell >/dev/null 2>&1; then
    powershell -NoProfile -ExecutionPolicy Bypass \
      -File "$ROOT/scripts/branding/apply-windows-icons.ps1" \
      -BinDir "$ROOT/target/release" \
      -Icon "$ROOT/assets/branding/icons/app/komaros.ico" \
      -Version "$VERSION" || echo "warning: could not apply Windows icons" >&2
  fi
fi

rm -rf "$STAGE"
mkdir -p "$STAGE" "$DIST"
install -m 0755 target/release/komarosd "$STAGE/"
install -m 0755 target/release/komaros "$STAGE/"
install -m 0755 target/release/komaros-installer "$STAGE/"
cp -a README.md LICENSE "$STAGE/"
cp -a packaging "$STAGE/"
cp -a docs "$STAGE/"
cp -a assets "$STAGE/"
cp -a sdk "$STAGE/"
cp -a scripts "$STAGE/"
if [[ -d web ]]; then cp -a web "$STAGE/"; fi

cat > "$STAGE/MANIFEST.txt" <<EOF
KomarOS $VERSION ($TARGET)
Built: $(date -u +%Y-%m-%dT%H:%M:%SZ)
Contents: daemon, CLI, installer, web sources, branding assets, packaging, docs, SDKs.
Linux packages and ISOs are built on Debian:
  packaging/debian/build-deb.sh
  packaging/iso/build-iso.sh
EOF

tar -C "$ROOT/target/package" -czf "$DIST/$NAME.tar.gz" "$NAME"
( cd "$DIST" && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256" )

echo "release: $DIST/$NAME.tar.gz"
cat "$DIST/$NAME.tar.gz.sha256"
