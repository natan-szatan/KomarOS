#!/usr/bin/env bash
# Collect the build results, checksums, logs and host facts into one archive so
# the whole test run can be sent back for review.
#
# Usage: scripts/debian/collect-report.sh [--with-iso]
#   --with-iso  also include the ISO files (large)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
WITH_ISO=0
[[ "${1:-}" == "--with-iso" ]] && WITH_ISO=1

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT="$ROOT/dist/reports/komaros-build-report-$STAMP"
mkdir -p "$OUT"

# Small text/metadata files.
for dir in dist/iso dist/linux; do
  [[ -d "$dir" ]] || continue
  mkdir -p "$OUT/$dir"
  for f in "$dir"/SHA256SUMS "$dir"/manifest.json "$dir"/*.sha256; do
    [[ -f "$f" ]] && cp "$f" "$OUT/$dir/"
  done
  ( cd "$dir" && ls -l > "$OUT/$dir/listing.txt" )
done

# ISO hashes and sizes even if the images are not included.
{
  echo "ISO files:"
  ls -l dist/iso/*.iso 2>/dev/null || echo "none"
  echo
  sha256sum dist/iso/*.iso 2>/dev/null || true
} > "$OUT/iso-sums.txt"

if [[ "$WITH_ISO" -eq 1 ]]; then
  mkdir -p "$OUT/isos"
  cp dist/iso/*.iso "$OUT/isos/" 2>/dev/null || true
fi

# Build and test logs.
for src in build/iso/logs build/deb "${TMPDIR:-/tmp}/komaros-qemu"; do
  [[ -d "$src" ]] || continue
  name="$(echo "$src" | tr '/\\' '__')"
  mkdir -p "$OUT/logs/$name"
  find "$src" -maxdepth 2 -type f -size -20M -exec cp {} "$OUT/logs/$name/" \; 2>/dev/null || true
done

# Host and tool versions.
{
  echo "date: $(date -u +%FT%TZ)"
  echo "hostname: $(hostname)"
  echo "kernel: $(uname -a)"
  echo
  cat /etc/os-release 2>/dev/null || true
  echo
  echo "cpu: $(nproc) threads"
  free -h 2>/dev/null || true
  df -h / 2>/dev/null || true
  echo
  for tool in lb debootstrap mksquashfs xorriso qemu-system-x86_64 qemu-img dpkg-deb cargo rustc; do
    printf '%s: ' "$tool"
    command -v "$tool" >/dev/null 2>&1 || { echo "not found"; continue; }
    case "$tool" in
      cargo|rustc) "$tool" --version ;;
      lb) lb --version 2>/dev/null | head -n1 ;;
      *) "$tool" --version 2>&1 | head -n1 ;;
    esac
  done
} > "$OUT/host.txt" 2>&1

dpkg-query -W -f='${Package}\t${Version}\n' \
  calamares live-build live-boot live-config plymouth grub2-common 2>/dev/null \
  > "$OUT/versions.txt" || true

# Validation output for any ISO that exists.
: > "$OUT/validation.txt"
for iso in dist/iso/*.iso; do
  [[ -f "$iso" ]] || continue
  echo "=== $iso ===" >> "$OUT/validation.txt"
  scripts/iso/validate-iso.sh "$iso" >> "$OUT/validation.txt" 2>&1 || \
    echo "validation failed (see above)" >> "$OUT/validation.txt"
done

tar -C "$(dirname "$OUT")" -czf "$OUT.tar.gz" "$(basename "$OUT")"
sha256sum "$OUT.tar.gz"
echo "report: $OUT.tar.gz"
