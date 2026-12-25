#!/usr/bin/env bash
# The default-list identity job and the stale-blob guard. Usage:
#   scripts/ci/identity.sh [--q1-ref REF] [--q1 DIR] [--repo DIR]
# --q1-ref is the pin from PINS.toml unless given; the weekly dry run passes
# the import's --to commit and its kept worktree as --repo. The guard reads the
# blobs of the tree it runs from (the blobs are this repo's, not the worktree's).
set -uo pipefail
cd "$(dirname "$0")/../.."
guard=(python3 -I scripts/check-param-keys)
args=("$@")
for ((i = 0; i < ${#args[@]}; i++)); do
  if [[ ${args[i]} == --repo ]]; then guard+=(--root "${args[i + 1]}" --blobs scripts/ci --allowlist scripts/ci/q1-params-allowlist.txt); fi
done
status=0
"${guard[@]}" || status=1
python3 -I scripts/check-identity "$@" || status=1
exit $status
