#!/usr/bin/env bash
# Install the TeX package list from the primary repository, and from the fallback when that fails.
# Usage: install-packages.sh <packages-file> <primary> <fallback> <budget-seconds>
# (`tlmgr` must be on PATH; the budget applies to each attempt, and 0 means no limit).
#
# One attempt sets the repository, updates tlmgr itself, installs the list, and checks the tree
# with verify-packages.sh. tlmgr bounds each download (setup-tex sets TL_DOWNLOAD_*), but it moves
# on to the next package after a failed one, so a primary that serves its index and then stalls on
# every archive could hold the attempt for hours (bd-eo2yetnp). Each attempt therefore runs in
# its own process group under a wall-clock budget; when the budget runs out the whole group,
# tlmgr and its downloader included, is killed, and the fallback runs or the install fails. Job control (`set -m`) rather than GNU `timeout`, which macOS lacks; a budget of 0 skips
# it, for Windows, where Git Bash process groups do not reach tlmgr.bat's native children.
# The tree's repository always ends on the primary: the tests install on demand from it.
# The tests are in crates/xtask/src/setup_tex_install.rs.
set -uo pipefail

list="${1:?usage: install-packages.sh <packages-file> <primary> <fallback> <budget-seconds>}"
primary="${2:?missing primary repository}"
fallback="${3:?missing fallback repository}"
budget="${4:?missing budget in seconds}"
here="$(cd "$(dirname "$0")" && pwd)"

# One attempt from one repository. Each command is checked explicitly.
attempt() {
  echo "::group::Install the TeX packages from $1"
  tlmgr option repository "$1" || { echo "::endgroup::"; return 1; }
  # The pinned bundle's tlmgr can be older than the repository's, and then every
  # `tlmgr install` refuses with "tlmgr itself needs to be updated" (the first CI
  # run failed this way on every leg). Update tlmgr itself before installing.
  tlmgr update --self || { echo "::endgroup::"; return 1; }
  # `tlmgr install` exits 0 on a corrupt download (nothing installed) and can fail
  # on a network blip, so its status does not say whether the tree is complete.
  # verify-packages.sh checks every name, retries the missing ones once, and fails
  # if any is still missing; the cache is saved only after this step passes.
  grep -v '^[[:space:]]*#' "$list" | grep -v '^[[:space:]]*$' | xargs tlmgr install \
    || echo "::warning::tlmgr install exited non-zero; verifying the packages"
  bash "$here/verify-packages.sh" "$list" || { echo "::endgroup::"; return 1; }
  echo "::endgroup::"
}

# Run `attempt "$1"` with a wall-clock limit of `$budget` seconds. Returns its status, or 124
# when the budget ran out and the attempt's process group was killed.
attempt_within_budget() {
  if [ "$budget" -le 0 ]; then
    attempt "$1"
    return
  fi
  local marker pid i rc
  marker="$(mktemp)"
  rm -f "$marker"
  set -m
  ( attempt "$1" ) &
  pid=$!
  set +m
  (
    i=0
    while kill -0 "$pid" 2>/dev/null; do
      if [ "$i" -ge "$budget" ]; then
        : > "$marker"
        kill -TERM -- "-$pid" 2>/dev/null
        # Ten seconds to exit on TERM, then KILL.
        i=0
        while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 10 ]; do
          sleep 1
          i=$((i + 1))
        done
        kill -KILL -- "-$pid" 2>/dev/null
        exit 0
      fi
      sleep 1
      i=$((i + 1))
    done
  ) &
  wait "$pid"
  rc=$?
  wait
  if [ -e "$marker" ]; then
    rm -f "$marker"
    echo "::endgroup::"
    echo "::warning::installing from $1 took longer than ${budget} s; stopped it"
    return 124
  fi
  return "$rc"
}

if attempt_within_budget "$primary"; then
  exit 0
fi
echo "::warning::installing from $primary failed; retrying from $fallback"
if ! attempt_within_budget "$fallback"; then
  echo "::error::installing the TeX packages failed from both $primary and $fallback"
  exit 1
fi
# The tests install on demand from the tree's repository: keep that the primary.
tlmgr option repository "$primary" || {
  echo "::error::could not point the tree back at $primary"
  exit 1
}
