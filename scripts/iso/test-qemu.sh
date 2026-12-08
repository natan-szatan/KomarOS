#!/usr/bin/env bash
# QEMU tests for the KomarOS ISOs.
#
# Modes:
#   test-qemu.sh IMAGE --firmware uefi            boot the ISO, wait for the
#                                                 graphical target in the serial log
#   test-qemu.sh IMAGE --firmware bios --disk D   boot with a blank disk attached
#   test-qemu.sh IMAGE --gui --disk D             open a window/VNC for the
#                                                 manual Calamares install
#   test-qemu.sh --verify-installed D             boot the installed disk and
#                                                 wait for the panel /healthz
#
# Requires: qemu-system-x86_64, qemu-img, ovmf (UEFI), curl.
set -euo pipefail

FIRMWARE="uefi"
MODE="smoke"
ISO=""
DISK=""
MEMORY="${MEMORY:-4096}"
SMP="${SMP:-4}"
TIMEOUT="${TIMEOUT:-1800}"
SERIAL_PORT="${SERIAL_PORT:-4555}"
HTTP_PORT="${HTTP_PORT:-18080}"
LOG_DIR="${LOG_DIR:-${TMPDIR:-/tmp}/komaros-qemu}"
VNC_DISPLAY="${VNC_DISPLAY:-:1}"

usage() {
  cat <<EOF
Usage:
  $0 IMAGE.iso --firmware uefi|bios [--disk DISK.qcow2] [--timeout SECONDS]
  $0 IMAGE.iso --gui [--disk DISK.qcow2]
  $0 --verify-installed DISK.qcow2 [--timeout SECONDS]

Options:
  --firmware uefi|bios   firmware for the smoke test (default uefi)
  --disk FILE            attach a disk (created as 25 GiB qcow2 if missing)
  --gui                  run QEMU with a window/VNC for the manual install
  --verify-installed F   boot an installed disk and check http://127.0.0.1:$HTTP_PORT/healthz
  --memory MB, --smp N, --timeout S
  --serial-port PORT, --http-port PORT, --vnc :N
  --log-dir DIR          where serial logs are written ($LOG_DIR)
EOF
}

IMAGE=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --firmware) FIRMWARE="$2"; shift 2 ;;
    --disk) DISK="$2"; shift 2 ;;
    --gui) MODE="gui"; shift ;;
    --verify-installed) MODE="verify"; DISK="$2"; shift 2 ;;
    --memory) MEMORY="$2"; shift 2 ;;
    --smp) SMP="$2"; shift 2 ;;
    --timeout) TIMEOUT="$2"; shift 2 ;;
    --serial-port) SERIAL_PORT="$2"; shift 2 ;;
    --http-port) HTTP_PORT="$2"; shift 2 ;;
    --vnc) VNC_DISPLAY="$2"; shift 2 ;;
    --log-dir) LOG_DIR="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "unknown option $1" >&2; usage; exit 2 ;;
    *) IMAGE="$1"; shift ;;
  esac
done

command -v qemu-system-x86_64 >/dev/null || { echo "qemu-system-x86_64 missing" >&2; exit 1; }
mkdir -p "$LOG_DIR"

ACCEL="tcg"
if qemu-system-x86_64 -accel help 2>/dev/null | grep -qw kvm && [[ -w /dev/kvm ]]; then
  ACCEL="kvm"
fi

ovmf_paths() {
  for code in /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd \
              /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/edk2-ovmf/OVMF_CODE.fd; do
    [[ -f "$code" ]] || continue
    vars="${code/CODE/VARS}"
    [[ -f "$vars" ]] && { echo "$code $vars"; return 0; }
  done
  return 1
}

prepare_disk() {
  [[ -n "$DISK" ]] || return 0
  if [[ ! -f "$DISK" ]]; then
    echo "creating blank 25 GiB disk $DISK"
    qemu-img create -f qcow2 "$DISK" 25G >/dev/null
  fi
}

run_smoke() {
  [[ -n "$ISO" && -f "$ISO" ]] || { echo "missing ISO: $ISO" >&2; usage; exit 2; }
  prepare_disk
  local serial="$LOG_DIR/$(basename "${ISO%.iso}")-$FIRMWARE-serial.log"
  : > "$serial"
  local args=(-m "$MEMORY" -smp "$SMP" -accel "$ACCEL" -display none
              -device virtio-rng-pci
              -serial "file:$serial"
              -monitor none)

  if [[ "$FIRMWARE" == "uefi" ]]; then
    local pair code vars
    pair="$(ovmf_paths)" || { echo "OVMF firmware not found; install ovmf" >&2; exit 1; }
    code="${pair% *}"; vars="${pair#* }"
    cp "$vars" "$LOG_DIR/OVMF_VARS.fd"
    args+=(-machine q35
           -drive "if=pflash,format=raw,readonly=on,file=$code"
           -drive "if=pflash,format=raw,file=$LOG_DIR/OVMF_VARS.fd")
  else
    args+=(-machine pc)
  fi

  [[ -n "$DISK" ]] && args+=(-drive "file=$DISK,if=virtio,format=qcow2")
  args+=(-drive "file=$ISO,media=cdrom,readonly=on,format=raw"
         -netdev user,id=n1 -device virtio-net-pci,netdev=n1)

  echo "booting $ISO ($FIRMWARE, $ACCEL); serial log: $serial"
  qemu-system-x86_64 "${args[@]}" >"$LOG_DIR/qemu-$FIRMWARE.log" 2>&1 &
  local pid=$!
  trap 'kill "$pid" 2>/dev/null || true' EXIT

  local deadline=$((SECONDS + TIMEOUT))
  while (( SECONDS < deadline )); do
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "FAIL: QEMU exited before the graphical target" >&2
      tail -n 80 "$serial" >&2 || true
      exit 1
    fi
    if grep -qE "Reached target Graphical Interface|Startup finished in" "$serial" 2>/dev/null; then
      echo "PASS: $FIRMWARE boot reached the graphical target"
      grep -qE "komaros" "$serial" && echo "PASS: KomarOS units appear in the boot log"
      if [[ -n "$DISK" ]]; then
        echo "The disk was attached but nothing was written: booting a live ISO"
        echo "does not install anything. Use --gui for the Calamares install."
      fi
      kill "$pid" 2>/dev/null || true
      exit 0
    fi
    sleep 2
  done
  echo "FAIL: timeout after ${TIMEOUT}s; serial log follows" >&2
  tail -n 120 "$serial" >&2 || true
  exit 1
}

run_gui() {
  [[ -n "$ISO" && -f "$ISO" ]] || { echo "missing ISO: $ISO" >&2; usage; exit 2; }
  prepare_disk
  [[ -n "$DISK" ]] || { echo "--gui requires --disk (blank target)" >&2; exit 2; }
  local args=(-m "$MEMORY" -smp "$SMP" -accel "$ACCEL" -device virtio-rng-pci
              -drive "file=$DISK,if=virtio,format=qcow2"
              -drive "file=$ISO,media=cdrom,readonly=on,format=raw"
              -netdev user,id=n1,hostfwd=tcp:127.0.0.1:${HTTP_PORT}-:8080
              -device virtio-net-pci,netdev=n1
              -device qemu-xhci -device usb-tablet)

  if [[ -n "${DISPLAY:-}" && "$MODE" == "gui" && "${GUI:-gtk}" == "gtk" ]]; then
    args+=(-display gtk)
    echo "QEMU window opened. Target disk: $DISK"
  else
    args+=(-display none -vnc "$VNC_DISPLAY" -monitor none
           -serial "file:$LOG_DIR/install-serial.log")
    echo "VNC server on $VNC_DISPLAY (connect with: vncviewer 127.0.0.1${VNC_DISPLAY})"
    echo "Serial log: $LOG_DIR/install-serial.log"
  fi

  if [[ "$FIRMWARE" == "uefi" ]]; then
    local pair code vars
    pair="$(ovmf_paths)" || { echo "OVMF firmware not found; install ovmf" >&2; exit 1; }
    code="${pair% *}"; vars="${pair#* }"
    cp "$vars" "$LOG_DIR/OVMF_VARS.fd"
    args+=(-machine q35
           -drive "if=pflash,format=raw,readonly=on,file=$code"
           -drive "if=pflash,format=raw,file=$LOG_DIR/OVMF_VARS.fd")
  else
    args+=(-machine pc)
  fi

  cat <<EOF

Manual installation test (this is the real Calamares path):
  1. wait for the XFCE desktop; Calamares starts automatically
  2. choose language, keyboard, then the disk: $DISK is /dev/vda
  3. use "Erase disk" (the blank disk only), ext4, no swap, GPT + EFI
  4. create the user and wait for the summary, then install
  5. after the reboot, stop QEMU (Ctrl+C) and run:
       $0 --verify-installed $DISK
EOF
  qemu-system-x86_64 "${args[@]}"
}

run_verify() {
  [[ -f "$DISK" ]] || { echo "missing installed disk: $DISK" >&2; exit 2; }
  local serial="$LOG_DIR/installed-serial.log"
  : > "$serial"
  local args=(-m "$MEMORY" -smp "$SMP" -accel "$ACCEL" -display none
              -device virtio-rng-pci -serial "file:$serial" -monitor none
              -drive "file=$DISK,if=virtio,format=qcow2"
              -netdev user,id=n1,hostfwd=tcp:127.0.0.1:${HTTP_PORT}-:8080
              -device virtio-net-pci,netdev=n1)
  if [[ "$FIRMWARE" == "uefi" ]]; then
    local pair code vars
    pair="$(ovmf_paths)" || { echo "OVMF firmware not found; install ovmf" >&2; exit 1; }
    code="${pair% *}"; vars="${pair#* }"
    cp "$vars" "$LOG_DIR/OVMF_VARS-installed.fd"
    args+=(-machine q35
           -drive "if=pflash,format=raw,readonly=on,file=$code"
           -drive "if=pflash,format=raw,file=$LOG_DIR/OVMF_VARS-installed.fd")
  else
    args+=(-machine pc)
  fi

  echo "booting installed disk $DISK ($FIRMWARE, $ACCEL)"
  qemu-system-x86_64 "${args[@]}" >"$LOG_DIR/qemu-installed.log" 2>&1 &
  local pid=$!
  trap 'kill "$pid" 2>/dev/null || true' EXIT

  local deadline=$((SECONDS + TIMEOUT))
  while (( SECONDS < deadline )); do
    if curl -fsS --max-time 2 "http://127.0.0.1:${HTTP_PORT}/healthz" >/dev/null 2>&1; then
      echo "PASS: installed system booted and the KomarOS panel answers /healthz"
      echo "      http://127.0.0.1:${HTTP_PORT}/ (serial log: $serial)"
      kill "$pid" 2>/dev/null || true
      exit 0
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "FAIL: QEMU exited; serial log follows" >&2
      tail -n 120 "$serial" >&2 || true
      exit 1
    fi
    sleep 2
  done
  echo "FAIL: installed system did not answer /healthz within ${TIMEOUT}s" >&2
  tail -n 120 "$serial" >&2 || true
  exit 1
}

case "$MODE" in
  smoke) run_smoke ;;
  gui) run_gui ;;
  verify) run_verify ;;
esac
