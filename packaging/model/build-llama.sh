#!/usr/bin/env bash
# Fetch the pinned CPU-only llama.cpp server for the KomarOS image.
#
# The upstream release binary is built on an older Ubuntu than the Debian 12
# target, so its maximum GLIBC symbol is 2.34 (bookworm ships 2.36). Building on
# the Ubuntu 24.04 CI runner would risk requiring GLIBC 2.38 and failing on the
# live image, so we use the verified official artifact instead.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="${1:-$ROOT/dist/model}"
TAG="${LLAMA_TAG:-b13171}"
ARCHIVE="llama-${TAG}-bin-ubuntu-x64.tar.gz"
URL="https://github.com/ggml-org/llama.cpp/releases/download/${TAG}/${ARCHIVE}"
SHA256="9dfd06783e12d2d03db426fa77497f380acea847b8b3ce1c24b9d6b11b401e9b"
DEST="$OUT/llama"

if [ -x "$DEST/llama-server" ] && [ -e "$DEST/libllama.so.1" ]; then
    echo "llama-server already present: $DEST"
    exit 0
fi

command -v curl >/dev/null 2>&1 || { echo "error: curl is required" >&2; exit 1; }
command -v tar >/dev/null 2>&1 || { echo "error: tar is required" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "downloading $ARCHIVE"
curl -fL --retry 3 --progress-bar -o "$WORK/$ARCHIVE" "$URL"
if ! echo "$SHA256  $WORK/$ARCHIVE" | sha256sum -c - >/dev/null 2>&1; then
    echo "error: llama.cpp archive checksum mismatch" >&2
    exit 1
fi

tar -xzf "$WORK/$ARCHIVE" -C "$WORK"
SRC="$(find "$WORK" -maxdepth 2 -type f -name llama-server -printf '%h\n' | head -n1)"
[ -n "$SRC" ] || { echo "error: llama-server not found in archive" >&2; exit 1; }

rm -rf "$DEST"
mkdir -p "$DEST"
cp -a "$SRC"/. "$DEST"/
# Keep only llama-server and its shared libraries; CLI/benchmark binaries are
# not used by KomarOS and only inflate the ISO.
find "$DEST" -maxdepth 1 -type f -perm /111 ! -name 'llama-server' ! -name '*.so*' -delete
# Keep the flat path used by the package and ISO staging scripts.
install -m 0755 "$DEST/llama-server" "$OUT/llama-server"
echo "llama-server ready: $OUT/llama-server (libraries in $DEST)"
