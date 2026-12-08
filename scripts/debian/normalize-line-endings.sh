#!/usr/bin/env bash
# Convert CRLF to LF for every text file that ends up inside the packages or the
# live image. A Windows checkout/tarball has CRLF line endings; a shell script
# starting with "#!/bin/sh\r" fails with "bad interpreter", and systemd units
# with CRLF are rejected.
#
# Run this once after copying the repository/tarball to Linux:
#   scripts/debian/normalize-line-endings.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

changed=0
while IFS= read -r -d '' file; do
  # Strip a UTF-8 BOM (PowerShell writes one) and CRLF line endings.
  python3 - "$file" <<'PY'
import sys
path = sys.argv[1]
data = open(path, "rb").read()
if data.startswith(b"\xef\xbb\xbf"):
    data = data[3:]
if b"\r\n" in data:
    data = data.replace(b"\r\n", b"\n")
open(path, "wb").write(data)
PY
  changed=$((changed + 1))
done < <(find packaging scripts docs -type f \( \
      -name '*.sh' -o -name '*.hook.chroot' -o -name '*.service' \
      -o -name '*.timer' -o -name '*.target' -o -name '*.socket' \
      -o -name '*.conf' -o -name '*.desc' -o -name '*.qss' -o -name '*.script' \
      -o -name '*.plymouth' -o -name '*.desktop' -o -name '*.list.chroot' \
      -o -name '*.toml' -o -name '*.txt' -o -name '*.md' -o -name '*.sources' \
      -o -name '*.install' -o -name '*.postinst' -o -name '*.prerm' \
      -o -name '*.sysusers' -o -name '*.tmpfiles' \
    \) -print0 2>/dev/null)

# Scripts and hooks must stay executable in the git tree.
chmod 0755 scripts/debian/*.sh scripts/iso/*.sh scripts/branding/*.py 2>/dev/null || true
chmod 0755 packaging/debian/*.sh packaging/iso/*.sh packaging/linux/install.sh \
  packaging/server/*.sh packaging/desktop/build-desktop.sh 2>/dev/null || true
chmod 0755 packaging/live/common/hooks/live/*.hook.chroot 2>/dev/null || true
chmod 0755 packaging/calamares/scripts/*.sh 2>/dev/null || true

echo "normalized $changed file(s) to LF"
echo "checking for remaining CRLF in executable scripts:"
if grep -rlU $'\r' packaging scripts 2>/dev/null | grep -vE '\.(png|ico|jpg|jpeg)$' | head -n 10 | grep -q .; then
  echo "warning: some files still contain CR (see above)" >&2
else
  echo "ok"
fi
