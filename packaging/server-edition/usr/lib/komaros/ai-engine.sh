#!/bin/bash
# Start one independent KomarOS AI engine (cpu or gpu).
#
# The GPU engine only uses the Vulkan llama-server when a non-software Vulkan
# device is actually visible. Otherwise it starts the CPU binary and writes
# acceleration="cpu_fallback" so the API never claims GPU acceleration it does
# not have.
set -euo pipefail

MODE="${1:?usage: ai-engine.sh cpu|gpu}"
CONFIG="/etc/komaros/ai-${MODE}.toml"
RUN_DIR="${KOMAROS_RUN_DIR:-/run/komaros}"
STATE="$RUN_DIR/ai-${MODE}-state.json"
MODEL_DIR="/var/lib/komaros/models"
OPT_MODEL_DIR="/opt/komaros/models"
mkdir -p "$RUN_DIR" 2>/dev/null || true
mkdir -p "$MODEL_DIR" 2>/dev/null || true

cfg() {
    python3 - "$CONFIG" "$1" <<'PY'
import sys, tomllib
try:
    with open(sys.argv[1], "rb") as fh:
        data = tomllib.load(fh)
    value = data.get("engine", {}).get(sys.argv[2], "")
    if isinstance(value, bool):
        print("true" if value else "false")
    else:
        print(value)
except Exception:
    print("")
PY
}

write_state() {
    python3 - "$STATE" "$MODE" "$1" "$2" "$3" "$4" "$5" <<'PY'
import json, sys, datetime
path, mode, accel, device, model, reason, port = sys.argv[1:8]
data = {
    "engine": mode,
    "acceleration": accel,
    "device": device or None,
    "model": model,
    "reason": reason or None,
    "port": int(port) if port.isdigit() else None,
    "service_pid": __import__("os").getpid(),
    "updated_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
}
tmp = path + ".tmp"
with open(tmp, "w", encoding="utf-8") as fh:
    json.dump(data, fh, indent=2)
__import__("os").replace(tmp, path)
PY
}

HOST="$(cfg host)"; HOST="${HOST:-127.0.0.1}"
PORT="$(cfg port)"; [ -n "$PORT" ] || { [ "$MODE" = "gpu" ] && PORT=8081 || PORT=8082; }
MODEL_NAME="$(cfg model_name)"; MODEL_NAME="${MODEL_NAME:-qwen3-1.7b-instruct}"
MODEL="$(cfg model)"; MODEL="${MODEL:-$MODEL_DIR/${MODEL_NAME}-q4_k_m.gguf}"
MODEL_URL="$(cfg model_url)"
MODEL_SHA="$(cfg model_sha256)"
FALLBACK_MODEL="$(cfg fallback_model)"
FALLBACK_MODEL_NAME="$(cfg fallback_model_name)"
MODEL_SOURCE_NOTE=""
CTX="$(cfg context)"; CTX="${CTX:-4096}"
THREADS="$(cfg threads)"; THREADS="${THREADS:-4}"
PARALLEL="$(cfg parallel)"; PARALLEL="${PARALLEL:-1}"
REASONING="$(cfg reasoning)"; REASONING="${REASONING:-off}"
FALLBACK_BIN="$(cfg binary)"
if [ "$MODE" = "gpu" ]; then
    CPU_BIN="$(cfg fallback_binary)"
else
    CPU_BIN="$FALLBACK_BIN"
fi
CPU_BIN="${CPU_BIN:-/opt/komaros/llama/llama-server}"

# Locate or download the model. A checksum is mandatory for downloads.
if [ ! -f "$MODEL" ] && [ -f "$MODEL_DIR/$(basename "$MODEL")" ]; then
    MODEL="$MODEL_DIR/$(basename "$MODEL")"
fi
if [ ! -f "$MODEL" ] && [ -f "$OPT_MODEL_DIR/$(basename "$MODEL")" ]; then
    MODEL="$OPT_MODEL_DIR/$(basename "$MODEL")"
fi
if [ ! -f "$MODEL" ] && [ -n "$MODEL_URL" ] && [ -n "$MODEL_SHA" ]; then
    TARGET="$MODEL_DIR/$(basename "$MODEL")"
    if [ -f "$TARGET" ]; then
        MODEL="$TARGET"
    else
        write_state "loading" "" "$MODEL_NAME" "downloading model $(basename "$TARGET") from Hugging Face" "$PORT"
        echo "KomarOS $MODE engine: downloading model $(basename "$MODEL")"
        mkdir -p "$MODEL_DIR" 2>/dev/null || true
        LOCKED=0
        LOCK_FILE="$RUN_DIR/model-$(basename "$TARGET").lock"
        if command -v flock >/dev/null 2>&1; then
            if exec 9>"$LOCK_FILE" 2>/dev/null; then
                flock 9 || true
                LOCKED=1
            fi
        fi
        # The other engine may have finished the download while we waited.
        if [ ! -f "$TARGET" ]; then
            # Finish a previous run if the complete partial file is already here.
            if [ -f "$TARGET.part" ] && echo "$MODEL_SHA  $TARGET.part" | sha256sum -c - >/dev/null 2>&1; then
                mv "$TARGET.part" "$TARGET"
            fi
        fi
        if [ ! -f "$TARGET" ]; then
            # -C - resumes a partial download after a reboot or network drop.
            if curl -fL --retry 5 --retry-delay 3 --connect-timeout 20 -C - \
                --no-progress-meter -o "$TARGET.part" "$MODEL_URL"; then
                if echo "$MODEL_SHA  $TARGET.part" | sha256sum -c - >/dev/null 2>&1; then
                    mv "$TARGET.part" "$TARGET"
                else
                    rm -f "$TARGET.part"
                    echo "KomarOS $MODE engine: model checksum mismatch" >&2
                fi
            else
                if [ -f "$TARGET.part" ] && echo "$MODEL_SHA  $TARGET.part" | sha256sum -c - >/dev/null 2>&1; then
                    mv "$TARGET.part" "$TARGET"
                else
                    echo "KomarOS $MODE engine: download failed; partial file kept for resume" >&2
                fi
            fi
        fi
        if [ "$LOCKED" -eq 1 ]; then
            flock -u 9 || true
            exec 9>&- || true
        fi
        if [ -f "$TARGET" ]; then
            MODEL="$TARGET"
        fi
    fi
fi

# Keep the small model bundled in the ISO as an offline fallback. The state
# file records this so the API never claims the primary model is active.
if [ ! -f "$MODEL" ] && [ -n "$FALLBACK_MODEL" ] && [ -f "$FALLBACK_MODEL" ]; then
    MODEL="$FALLBACK_MODEL"
    if [ -n "$FALLBACK_MODEL_NAME" ]; then
        MODEL_NAME="$FALLBACK_MODEL_NAME"
    fi
    MODEL_SOURCE_NOTE="; bundled fallback model (primary download failed)"
    echo "KomarOS $MODE engine: using bundled fallback $MODEL_NAME" >&2
fi
if [ ! -f "$MODEL" ]; then
    echo "KomarOS $MODE engine: model not found at $MODEL" >&2
    write_state "error" "" "$MODEL_NAME" "model file missing or download failed" "$PORT"
    exit 1
fi

if [ ! -x "$CPU_BIN" ]; then
    echo "KomarOS $MODE engine: llama-server missing at $CPU_BIN" >&2
    write_state "error" "" "$MODEL_NAME" "llama-server binary missing" "$PORT"
    exit 1
fi

USE_VULKAN=0
DEVICE=""
FALLBACK_REASON=""
if [ "$MODE" = "gpu" ]; then
    VULKAN_DEVICES=""
    if command -v vulkaninfo >/dev/null 2>&1; then
        VULKAN_DEVICES="$(vulkaninfo --summary 2>/dev/null | python3 -c '
import sys, re
text = sys.stdin.read()
index = "0"
for line in text.splitlines():
    m = re.match(r"\s*GPU(\d+):", line)
    if m:
        index = m.group(1)
    m = re.match(r"\s*deviceName\s*=\s*(.+)", line)
    if m:
        name = m.group(1).strip()
        if "llvmpipe" not in name.lower() and "swiftshader" not in name.lower():
            print(f"{index}|{name}")
            break
' || true)"
    fi
    if [ -n "$VULKAN_DEVICES" ] && [ -x "$FALLBACK_BIN" ] && [ "$FALLBACK_BIN" != "$CPU_BIN" ]; then
        USE_VULKAN=1
        VULKAN_INDEX="${VULKAN_DEVICES%%|*}"
        DEVICE="${VULKAN_DEVICES#*|}"
    else
        if [ -z "$VULKAN_DEVICES" ]; then
            FALLBACK_REASON="no usable Vulkan device (vulkaninfo missing or software-only)"
        else
            FALLBACK_REASON="Vulkan llama-server not installed at $FALLBACK_BIN"
        fi
    fi
fi

if [ "$MODE" = "gpu" ] && [ "$USE_VULKAN" -eq 1 ]; then
    BIN="$FALLBACK_BIN"
    ACCEL="vulkan"
    write_state "$ACCEL" "$DEVICE" "$MODEL_NAME" "vulkan backend selected${MODEL_SOURCE_NOTE}" "$PORT"
    echo "KomarOS GPU engine: Vulkan device $DEVICE"
    ARGS=(--model "$MODEL" --alias "$MODEL_NAME" --host "$HOST" --port "$PORT" --ctx-size "$CTX" --reasoning "$REASONING" --jinja --threads "$THREADS" --parallel "$PARALLEL")
    # Let llama.cpp choose the visible Vulkan device; do not pretend that an
    # untested ROCm path exists.
    exec env GGML_VK_VISIBLE_DEVICES="${VULKAN_INDEX:-0}" "$BIN" "${ARGS[@]}"
else
    BIN="$CPU_BIN"
    if [ "$MODE" = "gpu" ]; then
        ACCEL="cpu_fallback"
        write_state "$ACCEL" "" "$MODEL_NAME" "${FALLBACK_REASON}${MODEL_SOURCE_NOTE}" "$PORT"
        echo "KomarOS GPU engine: CPU fallback ($FALLBACK_REASON)"
    else
        ACCEL="cpu"
        write_state "$ACCEL" "" "$MODEL_NAME" "CPU engine${MODEL_SOURCE_NOTE}" "$PORT"
        echo "KomarOS CPU engine: $MODEL_NAME on $THREADS threads"
    fi
    exec "$BIN" --model "$MODEL" --alias "$MODEL_NAME" --host "$HOST" --port "$PORT" \
        --ctx-size "$CTX" --threads "$THREADS" --parallel "$PARALLEL" --reasoning "$REASONING" --jinja
fi
