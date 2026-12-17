#!/usr/bin/env bash
# Verify that every package in a list is installed, retrying the install of the missing ones
# once. Usage: verify-packages.sh <packages-file>   (`tlmgr` must be on PATH).
#
# `tlmgr install` exits 0 when a download is corrupt (a `checksums differ` warning, nothing
# installed), so the exit status cannot tell a complete tree from an incomplete one. This asks
# `tlmgr info --list --only-installed --data name <names>`, which prints one stdout line per
# installed name and a `not locally!` line on stderr (exit 1) for each missing one, and treats a
# name as present only when it appears on stdout as a whole line. The tests are in
# crates/xtask/src/setup_tex_verify.rs.
set -uo pipefail

list="${1:?usage: verify-packages.sh <packages-file>}"
if [ ! -f "$list" ]; then
  echo "::error::package list not found: $list"
  exit 2
fi

# One name per line; `#` starts a comment; blank lines are ignored.
names=()
while IFS= read -r line || [ -n "$line" ]; do
  line="${line//[[:space:]]/}"
  case "$line" in '' | '#'*) continue ;; esac
  names+=("$line")
done < "$list"

if [ "${#names[@]}" -eq 0 ]; then
  echo "verify-packages: no packages listed in $list"
  exit 0
fi

# The names that are not installed, one per line.
missing_names() {
  local installed n
  installed="$(tlmgr info --list --only-installed --data name "${names[@]}" 2>/dev/null || true)"
  for n in "${names[@]}"; do
    printf '%s\n' "$installed" | grep -qxF -- "$n" || printf '%s\n' "$n"
  done
}

missing="$(missing_names)"
if [ -z "$missing" ]; then
  echo "verify-packages: all ${#names[@]} packages are installed"
  exit 0
fi

echo "::warning::missing after install, retrying once: ${missing//$'\n'/ }"
# shellcheck disable=SC2086 # names hold no whitespace; one argument per name is the point
tlmgr install $missing || echo "::warning::tlmgr install exited non-zero on the retry"

missing="$(missing_names)"
if [ -n "$missing" ]; then
  echo "::error::still missing after the retry: ${missing//$'\n'/ }"
  exit 1
fi
echo "verify-packages: all ${#names[@]} packages are installed (after one retry)"
