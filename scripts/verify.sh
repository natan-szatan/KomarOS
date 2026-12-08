#!/usr/bin/env bash
# Run the checks that must pass before a release.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "== rustfmt =="
cargo fmt --all -- --check

echo "== tests =="
cargo test --workspace

echo "== clippy =="
if cargo clippy --version >/dev/null 2>&1; then
  cargo clippy --workspace --all-targets -- -D warnings || {
    echo "clippy reported issues (warnings treated as errors)" >&2
    exit 1
  }
else
  echo "clippy not installed; skipping"
fi

echo "== web javascript =="
if command -v node >/dev/null 2>&1; then
  for file in web/assets/*.js; do
    node --check "$file"
  done
else
  echo "node not installed; skipping JS syntax check"
fi

echo "== docs links (best effort) =="
missing=0
while IFS= read -r link; do
  target="${link#*](}"
  target="${target%)}"
  case "$target" in
    http*|"#"*|"") continue ;;
  esac
  if [[ ! -e "$target" && ! -e "docs/$target" ]]; then
    echo "missing: $target (referenced from $link)"
    missing=$((missing + 1))
  fi
done < <(grep -rhoE '\]\([^)]+\)' README.md docs/*.md 2>/dev/null || true)
if (( missing > 0 )); then
  echo "$missing missing link(s)" >&2
  exit 1
fi

echo "all checks passed"
