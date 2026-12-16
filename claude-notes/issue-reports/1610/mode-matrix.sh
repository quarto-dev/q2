#!/usr/bin/env bash
# Render repro/ once per `categories:` value and count sidebar markup.
# Usage: mode-matrix.sh [path-to-q2]   (default: q2 on PATH)
set -euo pipefail
Q2="${1:-q2}"
HERE="$(cd "$(dirname "$0")" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "${WORK:?}"' EXIT
for mode in true false numbered unnumbered cloud default bogus; do
  cp -R "$HERE/repro" "$WORK/$mode"
  rm -rf "$WORK/$mode/_site"
  sed -i.bak "s/categories: numbered/categories: $mode/" "$WORK/$mode/index.qmd"
  (cd "$WORK/$mode" && "$Q2" render >/dev/null 2>"$WORK/$mode.log")
  n=$(grep -c 'quarto-listing-category' "$WORK/$mode/_site/index.html" || true)
  w=$(grep -c 'Q-12' "$WORK/$mode.log" || true)
  printf '%-11s sidebar-lines=%s q12-diags=%s\n' "$mode" "$n" "$w"
done
