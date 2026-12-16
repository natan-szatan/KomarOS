#!/bin/bash
# Optional REA (https://github.com/morluto/rea) adapter.
# Never downloads or runs anything in --check mode. Reports the exact reason
# when REA/Node 22.23+ is not installed, so KomarOS does not claim integration.
set -euo pipefail

MODE="${1:---check}"
NODE_MIN="22.23.4"

node_version() {
    command -v node >/dev/null 2>&1 || { echo ""; return; }
    node -v 2>/dev/null | sed 's/^v//'
}

version_ok() {
    local v="$1"
    [ -n "$v" ] || return 1
    python3 - "$v" <<'PY'
import sys
v = tuple(int(x) for x in sys.argv[1].split('.')[:3])
ok = (v >= (22, 23, 4) and v < (23, 0, 0)) or (v >= (24, 22, 1) and v < (25, 0, 0)) or v >= (26, 12, 1)
sys.exit(0 if ok else 1)
PY
}

REA_BIN="$(command -v rea || true)"
REA_NPM=""
if [ -z "$REA_BIN" ] && command -v npm >/dev/null 2>&1; then
    if npm list -g --depth=0 rea-agents 2>/dev/null | grep -q 'rea-agents@'; then
        REA_NPM="$(npm root -g 2>/dev/null)/rea-agents/scripts/rea.mjs"
    fi
fi
NODE_V="$(node_version)"
AVAILABLE=0
REASON=""
if [ -z "$NODE_V" ]; then
    REASON="Node.js is not installed (REA requires >= $NODE_MIN or 24.22+/26.12+)"
elif ! version_ok "$NODE_V"; then
    REASON="Node.js $NODE_V is too old (REA requires >= $NODE_MIN or 24.22+/26.12+; Debian 13 nodejs is older)"
elif [ -z "$REA_BIN" ] && [ -z "$REA_NPM" ]; then
    REASON="rea-agents is not installed; install Node 22+ and: npm install -g rea-agents@7.1.0"
else
    AVAILABLE=1
fi

if [ "$MODE" = "--check" ]; then
    python3 - "$AVAILABLE" "$NODE_V" "$REA_BIN" "$REA_NPM" "$REASON" <<'PY'
import json, sys
available, node, rea_bin, rea_npm, reason = sys.argv[1:6]
print(json.dumps({
    "tool": "rea",
    "license": "MIT",
    "available": available == "1",
    "node_version": node or None,
    "rea_binary": rea_bin or None,
    "rea_npm_entry": rea_npm or None,
    "reason": reason or None,
    "note": "Optional integration; heavy native bridges (Hopper/Ghidra/IDA) are not bundled.",
}, indent=2))
PY
    exit 0
fi

if [ "$AVAILABLE" != "1" ]; then
    echo "REA unavailable: $REASON" >&2
    exit 1
fi
if [ "$MODE" = "--mcp" ]; then
    if [ -n "$REA_BIN" ]; then
        exec "$REA_BIN" mcp
    fi
    exec npx --yes rea-agents@7.1.0 mcp
fi
if [ -n "$REA_BIN" ]; then
    exec "$REA_BIN" "$@"
fi
exec npx --yes rea-agents@7.1.0 "$@"
