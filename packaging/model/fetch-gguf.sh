#!/usr/bin/env bash
# Download the bundled small CPU model (Qwen3-0.6B-Instruct, Q4_K_M).
#
# Qwen3 is Apache-2.0 and understands Polish and English. The file is pinned by
# SHA-256 so a compromised or changed mirror cannot inject weights into the
# image. The quantization is published by bartowski; the license and weights
# are the upstream Qwen3-0.6B release.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="${1:-$ROOT/dist/model}"
NAME="qwen3-0.6b-instruct-q4_k_m.gguf"
URL="https://huggingface.co/bartowski/Qwen_Qwen3-0.6B-GGUF/resolve/main/Qwen_Qwen3-0.6B-Q4_K_M.gguf"
SHA256="9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14"

mkdir -p "$OUT"
FILE="$OUT/$NAME"

if [ -f "$FILE" ] && echo "$SHA256  $FILE" | sha256sum -c - >/dev/null 2>&1; then
    echo "model already present: $FILE"
    exit 0
fi

echo "downloading $NAME (~484 MB)"
curl -fL --retry 3 --progress-bar -o "$FILE.part" "$URL"
mv "$FILE.part" "$FILE"

if ! echo "$SHA256  $FILE" | sha256sum -c - >/dev/null 2>&1; then
    echo "error: model checksum mismatch; deleting $FILE" >&2
    rm -f "$FILE"
    exit 1
fi

echo "model verified: $FILE"
