#!/usr/bin/env bash
# QEMU smoke tests for the KomarOS ISOs.
#
# Requires a Linux host with qemu-system-x86_64, OVMF (for UEFI), expect,
# netcat-openbsd and qemu-img. On a host without KVM the run is slow; the
# script falls back to TCG and says so.
#
# Usage:
#   ./test-qemu.sh dist/iso/KomarOS-Live-x86_64.iso --firmware uefi
#   ./test-qemu.sh dist/iso/KomarOS-Installer-x86_64.iso --install /tmp/disk.qcow2
set -euo pipefail

ISO="${1:-}"
shift || true
FIRMWARE="uefi"
INSTALL_DISK=""
MEMORY="4096"
SMP="4"
TIMEOUT="600"
SERIAL_PORT="4555"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --firmware) FIRMWARE="$2"; shift 2 ;;
    --install) INSTALL_DISK="$2"; shift 2 ;;
    --memory) MEMORY="$2"; shift 2 ;;
    --smp) SMP="$2"; shift 2 ;;
    --timeout) TIMEOUT="$2"; shift 2 ;;
    -h|--help) echo "usage: $0 IMAGE [--firmware uefi|bios] [--install DISK] [--memory MB]"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[[ -f "$ISO" ]] || { echo "missing ISO: $ISO" >&2; exit 2; }
command -v qemu-system-x86_64 >/dev/null || { echo "qemu-system-x86_64 missing" >&2; exit 1; }
LOG="${LOG:-$(mktemp -d)/serial.log}"
mkdir -p "$(dirname "$LOG")"

ACCEL="tcg"
if qemu-system-x86_64 -accel help 2>/dev/null | grep -q kvm && [[ -w /dev/kvm ]]; then
  ACCEL="kvm"
fi

COMMON=(-m "$MEMORY" -smp "$SMP" -accel "$ACCEL" -display none
        -serial "tcp:127.0.0.1:${SERIAL_PORT},server=on,wait=off"
        -monitor none -no-reboot)

if [[ "$FIRMWARE" == "uefi" ]]; then
  OVMF=""
  for candidate in /usr/share/OVMF/OVMF_CODE.fd /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/edk2/ovmf/OVMF_CODE.fd; do
    [[ -f "$candidate" ]] && { OVMF="$candidate"; break; }
  done
  [[ -n "$OVMF" ]] || { echo "OVMF firmware not found; install ovmf" >&2; exit 1; }
  COMMON+=(-drive "if=pflash,format=raw,readonly=on,file=$OVMF")
else
  COMMON+=(-machine pc)
fi

echo "booting $ISO with $FIRMWARE ($ACCEL), serial log $LOG"
if [[ -n "$INSTALL_DISK" ]]; then
  qemu-img create -f qcow2 "$INSTALL_DISK" 25G >/dev/null
  COMMON+=(-drive "file=$INSTALL_DISK,if=virtio,format=qcow2")
fi
qemu-system-x86_64 "${COMMON[@]}" \
  -drive "file=$ISO,media=cdrom,readonly=on,format=raw" \
  -netdev user,id=n1 -device virtio-net-pci,netdev=n1 >"$LOG.qemu" 2>&1 &
QEMU_PID=$!
trap 'kill "$QEMU_PID" 2>/dev/null || true' EXIT

echo "waiting for the live session (timeout ${TIMEOUT}s)"
for _ in $(seq 1 "$TIMEOUT"); do
  if grep -qE "login:|KomarOS" "$LOG" 2>/dev/null; then break; fi
  sleep 1
done
if ! grep -qE "KomarOS|login:" "$LOG"; then
  echo "FAIL: no live session text in the serial log" >&2
  tail -n 60 "$LOG" >&2 || true
  exit 1
fi
echo "ok: live session reached"

if [[ -z "$INSTALL_DISK" ]]; then
  kill "$QEMU_PID" 2>/dev/null || true
  echo "smoke test passed (no installation requested)"
  exit 0
fi

command -v expect >/dev/null || { echo "expect is required for the installation test" >&2; exit 1; }
command -v nc >/dev/null || { echo "netcat is required for the serial session" >&2; exit 1; }

# The test ISO must be built with KOMAROS_TEST_ISO=1 so the kernel cmdline
# contains komaros.test=1; that opens a root serial console.
cat > /tmp/komaros-install.expect <<'EXPECT'
set timeout 1800
log_user 1
spawn nc 127.0.0.1 4555
expect "~#"
send "komaros-installer plan --disk /dev/vdb --mode server --firmware uefi --user operator --hostname komaros --out /tmp/plan.json\r"
expect "Confirmation token:"
expect "~#"
send "komaros-installer install --plan /tmp/plan.json --confirm WIPE-vdb --dry-run\r"
expect "dry run"
expect "~#"
send "komaros-installer install --plan /tmp/plan.json --confirm WIPE-vdb\r"
expect {
  "installation completed" { send "echo INSTALL_OK\r" }
  timeout { puts "INSTALL_TIMEOUT"; exit 1 }
}
expect "INSTALL_OK"
send "sync; poweroff -f\r"
expect eof
EXPECT
expect /tmp/komaros-install.expect || { echo "FAIL: installation automation failed" >&2; exit 1; }
kill "$QEMU_PID" 2>/dev/null || true

echo "ok: installer reported completion; booting the installed disk"
qemu-system-x86_64 "${COMMON[@]}" -drive "file=$INSTALL_DISK,if=virtio,format=qcow2" \
  -netdev user,id=n1,hostfwd=tcp::18080-:8080 -device virtio-net-pci,netdev=n1 \
  >"$LOG.installed" 2>&1 &
QEMU_PID=$!
for _ in $(seq 1 180); do
  if curl -fsS --max-time 2 http://127.0.0.1:18080/healthz >/dev/null 2>&1; then
    echo "ok: installed system booted and the panel answers /healthz"
    kill "$QEMU_PID" 2>/dev/null || true
    exit 0
  fi
  sleep 2
done
echo "FAIL: installed system did not answer /healthz" >&2
tail -n 80 "$LOG" >&2 || true
exit 1
