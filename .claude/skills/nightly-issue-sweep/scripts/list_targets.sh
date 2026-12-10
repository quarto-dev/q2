#!/usr/bin/env bash
# Lists the reclaimable target/ dirs for housekeeping's --report-others:
# <root>/target and <root>/.worktrees/*/target, excluding the autofix worktree's.
# Prints a JSON array of {"path": <relative to root>, "gb": <int>}, largest first.
# Usage: list_targets.sh <root> <autofix worktree>
set -euo pipefail
ROOT=$1 WT=$2
size_gb() { du -sk "$1" 2>/dev/null | awk '{printf "%d", $1/1048576}'; }

{ echo "$ROOT/target"; ls -d "$ROOT"/.worktrees/*/target 2>/dev/null || true; } |
  grep -v "^$WT/" |
  while IFS= read -r t; do
    # Not `[ -d ] && printf`: when the last path has no target/ (a fresh clone),
    # that leaves the loop's status at 1, and pipefail + set -e abort the sweep.
    if [ -d "$t" ]; then
      printf '{"path":"%s","gb":%s}\n' "${t#$ROOT/}" "$(size_gb "$t")"
    fi
  done | jq -s 'sort_by(-.gb)'
