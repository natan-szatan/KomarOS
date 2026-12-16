#!/bin/bash
# KomarOS Server Edition first boot: real hardware audit, API initialization,
# model readiness check and status report. Never blocks boot if the GPU is
# unsupported; CPU Chat remains available.
set -u

MARKER="/var/lib/komaros/.server-firstboot-done"
REPORT_DIR="/var/lib/komaros"
REPORT="$REPORT_DIR/server-firstboot-report.txt"
HW_JSON="$REPORT_DIR/server-hardware.json"
CREDENTIALS="/root/komaros-credentials.txt"
TOKEN_FILE="/root/komaros-api-token.txt"
API="http://127.0.0.1:8080"

[ -f "$MARKER" ] && exit 0
mkdir -p "$REPORT_DIR"
chmod 0750 "$REPORT_DIR" 2>/dev/null || true

exec > >(tee -a "$REPORT") 2>&1
echo "=== KomarOS Server first boot $(date -Is) ==="
echo "hostname: $(hostname)"
echo "kernel:   $(uname -a)"

section() {
    echo
    echo "--- $1 ---"
}

section "lspci -nnk"
lspci -nnk 2>&1 || echo "(lspci unavailable)"
section "lshw"
if command -v lshw >/dev/null 2>&1; then lshw -short 2>&1 || true; else echo "(lshw not installed)"; fi
section "dmidecode"
if command -v dmidecode >/dev/null 2>&1; then dmidecode -t system -t battery -t memory 2>&1 | head -n 160 || true; else echo "(dmidecode unavailable)"; fi
section "sensors"
if command -v sensors >/dev/null 2>&1; then sensors 2>&1 || true; else echo "(lm-sensors not installed)"; fi
section "lsblk"
lsblk -o NAME,SIZE,TYPE,FSTYPE,MOUNTPOINT,MODEL 2>&1 || true
section "free"
free -h 2>&1 || true
section "power_supply"
for f in /sys/class/power_supply/*; do
    [ -e "$f" ] || continue
    echo "[$(basename "$f")]"
    for k in type online capacity status voltage_now current_now power_now energy_now energy_full energy_full_design charge_now charge_full charge_full_design temp cycle_count; do
        [ -r "$f/$k" ] && echo "  $k=$(cat "$f/$k")"
    done
done
section "GPU drivers"
for d in /sys/class/drm/card*/device/driver; do
    [ -e "$d" ] || continue
    echo "$d -> $(readlink -f "$d")"
done
for d in /sys/class/drm/card*; do
    [ -e "$d/device/vendor" ] || continue
    echo "$(basename "$d"): vendor=$(cat "$d/device/vendor" 2>/dev/null) device=$(cat "$d/device/device" 2>/dev/null)"
done
section "Vulkan"
if command -v vulkaninfo >/dev/null 2>&1; then
    vulkaninfo --summary 2>&1 | head -n 80 || true
else
    echo "(vulkaninfo unavailable)"
fi
section "OpenCL"
if command -v clinfo >/dev/null 2>&1; then clinfo 2>&1 | head -n 60 || true; else echo "(clinfo unavailable)"; fi

# Machine-readable hardware report.
python3 - "$HW_JSON" <<'PY' || true
import json, os, re, subprocess, sys, datetime
out = {"timestamp": datetime.datetime.now(datetime.timezone.utc).isoformat(), "hostname": os.uname().nodename}
def run(*cmd):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=15).stdout
    except Exception:
        return ""
out["lspci"] = run("lspci", "-nnk")
out["lsblk"] = run("lsblk", "-J")
out["uname"] = run("uname", "-a")
out["meminfo"] = open("/proc/meminfo").read() if os.path.exists("/proc/meminfo") else ""
out["cpuinfo"] = open("/proc/cpuinfo").read()[:20000] if os.path.exists("/proc/cpuinfo") else ""
out["vulkan"] = run("vulkaninfo", "--summary")
out["clinfo"] = run("clinfo")
batteries = []
base = "/sys/class/power_supply"
if os.path.isdir(base):
    for name in sorted(os.listdir(base)):
        path = os.path.join(base, name)
        item = {"name": name}
        for key in os.listdir(path):
            if key in ("type","online","capacity","status","voltage_now","current_now","power_now","energy_now","energy_full","energy_full_design","charge_now","charge_full","charge_full_design","temp","cycle_count"):
                try:
                    item[key] = open(os.path.join(path, key)).read().strip()
                except Exception:
                    pass
        batteries.append(item)
out["power_supply"] = batteries
gpus = []
for root, dirs, files in os.walk("/sys/class/drm"):
    if "vendor" in files and "device" in files:
        gpus.append({
            "card": os.path.basename(root),
            "vendor": open(os.path.join(root, "vendor")).read().strip(),
            "device": open(os.path.join(root, "device")).read().strip(),
            "driver": os.path.basename(os.readlink(os.path.join(root, "driver"))) if os.path.islink(os.path.join(root, "driver")) else "",
        })
out["drm"] = gpus
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    json.dump(out, fh, indent=2)
PY

# Wait for the API and create the first administrator account if needed.
section "API initialization"
for _ in $(seq 1 90); do
    curl -fsS --max-time 2 "$API/healthz" >/dev/null 2>&1 && break
    sleep 2
done

STATUS_JSON="$(curl -fsS --max-time 5 "$API/api/auth/status" 2>/dev/null || true)"
SETUP_REQUIRED="$(printf '%s' "$STATUS_JSON" | python3 -c 'import json,sys; print("yes" if json.load(sys.stdin).get("setup_required") else "no")' 2>/dev/null || echo no)"
SESSION_TOKEN=""
if [ "$SETUP_REQUIRED" = "yes" ]; then
    ADMIN_PASSWORD="${KOMAROS_ADMIN_PASSWORD:-$(openssl rand -base64 24 | tr -d '/+=' | head -c 24)}"
    RESP="$(curl -fsS --max-time 15 -X POST "$API/api/auth/setup" -H 'Content-Type: application/json' \
        -d "{\"username\":\"admin\",\"password\":\"$ADMIN_PASSWORD\"}" 2>/dev/null || true)"
    SESSION_TOKEN="$(printf '%s' "$RESP" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("token",""))' 2>/dev/null || true)"
    if [ -n "$SESSION_TOKEN" ]; then
        umask 077
        printf 'KomarOS Server panel/API administrator\nusername: admin\npassword: %s\nURL: http://%s:8080/\n' "$ADMIN_PASSWORD" "$(hostname -I 2>/dev/null | awk '{print $1}')" > "$CREDENTIALS"
        chmod 0600 "$CREDENTIALS"
        echo "Administrator created; credentials: $CREDENTIALS"
    else
        echo "WARNING: first-run setup request failed; see journalctl -u komaros-api"
    fi
else
    echo "Administrator already exists; first-run setup skipped."
    if [ -f "$CREDENTIALS" ]; then
        ADMIN_PASSWORD="$(sed -n 's/^password: //p' "$CREDENTIALS")"
        RESP="$(curl -fsS --max-time 15 -X POST "$API/api/auth/login" -H 'Content-Type: application/json' \
            -d "{\"username\":\"admin\",\"password\":\"$ADMIN_PASSWORD\"}" 2>/dev/null || true)"
        SESSION_TOKEN="$(printf '%s' "$RESP" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("token",""))' 2>/dev/null || true)"
    fi
fi

if [ -n "$SESSION_TOKEN" ]; then
    TOKEN_RESP="$(curl -fsS --max-time 15 -X POST "$API/api/tokens" -H "Authorization: Bearer $SESSION_TOKEN" \
        -H 'Content-Type: application/json' -d '{"label":"server-firstboot","role":"admin"}' 2>/dev/null || true)"
    API_TOKEN="$(printf '%s' "$TOKEN_RESP" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("token",""))' 2>/dev/null || true)"
    if [ -n "$API_TOKEN" ]; then
        umask 077
        printf '%s\n' "$API_TOKEN" > "$TOKEN_FILE"
        chmod 0600 "$TOKEN_FILE"
        echo "API token written to $TOKEN_FILE"
    fi
fi

section "Model readiness"
for _ in $(seq 1 90); do
    curl -fsS --max-time 2 http://127.0.0.1:8082/v1/models >/dev/null 2>&1 && break
    sleep 2
done
if curl -fsS --max-time 5 http://127.0.0.1:8082/v1/models >/dev/null 2>&1; then
    echo "CPU engine ready on 127.0.0.1:8082"
else
    echo "WARNING: CPU engine not ready yet; komaros-ai-cpu.service will keep retrying"
fi
if curl -fsS --max-time 3 http://127.0.0.1:8081/v1/models >/dev/null 2>&1; then
    echo "GPU engine endpoint ready on 127.0.0.1:8081 ($(python3 -c 'import json; d=json.load(open("/run/komaros/ai-gpu-state.json")); print(d.get("acceleration"), d.get("device") or "-")' 2>/dev/null || echo unknown))"
else
    echo "GPU engine not ready on 127.0.0.1:8081; CPU Chat remains available"
fi

section "Services"
for unit in komaros-api.service komaros-battery-manager.service komaros-ai-cpu.service komaros-ai-gpu.service komaros-agent-cpu.service komaros-agent-gpu.service komaros-hardware-monitor.service komaros-display.service komaros-code-runner.service komaros-tools.service; do
    printf '%-42s %s\n' "$unit" "$(systemctl is-active "$unit" 2>/dev/null || true)"
done

section "API token usage"
echo "curl -H 'Authorization: Bearer <token from $TOKEN_FILE>' http://$(hostname -I 2>/dev/null | awk '{print $1}'):8080/api/v1/system"

touch "$MARKER"
chmod 0600 "$MARKER" 2>/dev/null || true
echo "=== first boot finished $(date -Is) ==="
