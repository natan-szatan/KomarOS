#!/usr/bin/env bash
# Build a CPU-only llama-server for the KomarOS image.
#
# The binary is statically linked against llama.cpp's libraries so the ISO only
# needs one executable. GPU backends are intentionally disabled: the bundled
# model is CPU-sized and must work on machines without a supported GPU.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="${1:-$ROOT/dist/model}"
WORK="${WORK:-$ROOT/build/llama.cpp}"
# Pinned commit: reproducible builds, no silent upstream API changes.
COMMIT="${LLAMA_COMMIT:-3118aeab4c604f6a9bb958e0230b377101ae1357}"

command -v cmake >/dev/null 2>&1 || { echo "error: cmake is required" >&2; exit 1; }
command -v git >/dev/null 2>&1 || { echo "error: git is required" >&2; exit 1; }

mkdir -p "$OUT"
if [ -x "$OUT/llama-server" ]; then
    echo "llama-server already built: $OUT/llama-server"
    exit 0
fi

if [ ! -d "$WORK/.git" ]; then
    rm -rf "$WORK"
    mkdir -p "$(dirname "$WORK")"
    git clone https://github.com/ggml-org/llama.cpp "$WORK"
fi
git -C "$WORK" fetch --depth 1 origin "$COMMIT"
git -C "$WORK" checkout -q --detach "$COMMIT"

cmake -S "$WORK" -B "$WORK/build-cpu" \
    -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF \
    -DGGML_NATIVE=OFF \
    -DGGML_OPENMP=ON \
    -DLLAMA_CURL=OFF \
    -DLLAMA_BUILD_TESTS=OFF \
    -DLLAMA_BUILD_EXAMPLES=OFF \
    -DLLAMA_BUILD_SERVER=ON
cmake --build "$WORK/build-cpu" --target llama-server -j"$(nproc)"

install -m 0755 "$WORK/build-cpu/bin/llama-server" "$OUT/llama-server"
echo "built $OUT/llama-server"
"$OUT/llama-server" --version 2>/dev/null | head -n1 || true
