#!/usr/bin/env bash
# Fetch the pinned Vulkan-enabled llama.cpp server for the KomarOS Server
# GPU engine. The official Ubuntu archive is built on an older glibc baseline
# (max GLIBC 2.34), compatible with Debian 13 (glibc 2.41).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="${1:-$ROOT/dist/model}"
TAG="${LLAMA_TAG:-b13171}"
ARCHIVE="llama-${TAG}-bin-ubuntu-vulkan-x64.tar.gz"
URL="https://github.com/ggml-org/llama.cpp/releases/download/${TAG}/${ARCHIVE}"
SHA256="40233e459624654c2d05cc4e43df51c3072be4ac255e3d83e69380fe1a2708b0"
DEST="$OUT/llama-vulkan"

if [ -x "$DEST/llama-server" ] && [ -e "$DEST/libggml-vulkan.so" ]; then
    echo "Vulkan llama-server already present: $DEST"
    exit 0
fi

command -v curl >/dev/null 2>&1 || { echo "error: curl is required" >&2; exit 1; }
command -v tar >/dev/null 2>&1 || { echo "error: tar is required" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "downloading $ARCHIVE"
curl -fL --retry 3 --progress-bar -o "$WORK/$ARCHIVE" "$URL"
if ! echo "$SHA256  $WORK/$ARCHIVE" | sha256sum -c - >/dev/null 2>&1; then
    echo "error: llama.cpp Vulkan archive checksum mismatch" >&2
    exit 1
fi

tar -xzf "$WORK/$ARCHIVE" -C "$WORK"
SRC="$(find "$WORK" -maxdepth 2 -type f -name llama-server -printf '%h\n' | head -n1)"
[ -n "$SRC" ] || { echo "error: llama-server not found in Vulkan archive" >&2; exit 1; }

rm -rf "$DEST"
mkdir -p "$DEST"
cp -a "$SRC"/. "$DEST"/
# Keep only llama-server and its shared libraries; CLI/benchmark binaries are
# not used by KomarOS and only inflate the ISO.
find "$DEST" -maxdepth 1 -type f -perm /111 ! -name 'llama-server' ! -name '*.so*' -delete
chmod 0755 "$DEST/llama-server"
echo "Vulkan llama-server ready: $DEST/llama-server"
