#!/usr/bin/env bash
# Build a small local TeX Live repository (a tlnet subset) that `tlmgr` can install from,
# so the package-mutating TeX tests never download from a mirror.
#
# Usage: build-local-repo.sh <packages-file> <dest-dir> <mirror-url>...
#   `tlmgr` must be on PATH. The mirrors are tried in order; the first that serves a complete,
#   self-consistent set wins, and every file comes from that one mirror, because mirrors sync
#   at different times and a database from one with archives from another can disagree.
#
# The result is <dest>/tlpkg/texlive.tlpdb{,.xz,.sha512,.sha512.asc} plus <dest>/archive/*.tar.xz.
# The signature file is what lets tlmgr accept the repository as verified; without it tlmgr
# refuses with "main database ... is not signed". Point tlmgr at the directory with a plain
# path (`tlmgr option repository /abs/dest`): the file:/// URL form does not find the archives.
set -uo pipefail

list="${1:?usage: build-local-repo.sh <packages-file> <dest-dir> <mirror-url>...}"
dest="${2:?missing dest-dir}"
shift 2
mirrors=("$@")
if [ "${#mirrors[@]}" -eq 0 ]; then
  echo "::error::no mirrors given"
  exit 2
fi

names=()
while IFS= read -r line || [ -n "$line" ]; do
  line="${line//[[:space:]]/}"
  case "$line" in '' | '#'*) continue ;; esac
  names+=("$line")
done < "$list"
[ "${#names[@]}" -gt 0 ] || { echo "::error::no packages listed in $list"; exit 2; }

# curl with retries; a bad certificate or a 404 is not retried into success, it moves to the
# next mirror. Never `-k`: a mirror with a wrong certificate is a mirror we skip.
fetch() { curl -fsSL --retry 4 --retry-delay 3 --retry-connrefused --connect-timeout 20 --max-time 180 -o "$2" "$1"; }

try_mirror() {
  local m="$1" tmp="$dest.partial"
  rm -rf "$tmp"; mkdir -p "$tmp/tlpkg" "$tmp/archive"
  echo "build-local-repo: trying $m"
  for f in texlive.tlpdb.xz texlive.tlpdb.sha512 texlive.tlpdb.sha512.asc; do
    fetch "$m/tlpkg/$f" "$tmp/tlpkg/$f" || { echo "  could not get tlpkg/$f"; return 1; }
  done
  xz -dk "$tmp/tlpkg/texlive.tlpdb.xz" || return 1
  # The mirror's own checksum of the database it serves; tlmgr then verifies the signature
  # over this checksum file, so a corrupt or mixed set fails here or at install time.
  local want got
  want="$(cut -d' ' -f1 "$tmp/tlpkg/texlive.tlpdb.sha512")"
  got="$(openssl dgst -sha512 -r "$tmp/tlpkg/texlive.tlpdb" | cut -d' ' -f1)"
  if [ "$want" != "$got" ]; then echo "  database checksum mismatch"; return 1; fi

  # Everything tlmgr would install for these names into the pristine tree, including
  # dependencies and this platform's binary packages. A dry run reads the database only.
  local plan
  plan="$(tlmgr --repository "$tmp" install --dry-run "${names[@]}" 2>&1)" || true
  local pkgs
  pkgs="$(printf '%s\n' "$plan" | sed -nE 's/^\[[0-9]+\/[0-9]+.*\] install: ([^ ]+).*/\1/p')"
  if [ -z "$pkgs" ]; then
    echo "  tlmgr planned no installs; output was:"; printf '%s\n' "$plan" | sed 's/^/    /'
    return 1
  fi
  local p
  for p in $pkgs; do
    fetch "$m/archive/$p.tar.xz" "$tmp/archive/$p.tar.xz" || { echo "  could not get archive/$p.tar.xz"; return 1; }
  done
  rm -rf "$dest"; mv "$tmp" "$dest"
  echo "build-local-repo: built $dest from $m: $(echo $pkgs | wc -w | tr -d ' ') packages, $(du -sh "$dest" | cut -f1)"
  echo "$m" > "$dest/SOURCE_MIRROR"
}

for m in "${mirrors[@]}"; do
  if try_mirror "$m"; then exit 0; fi
done
echo "::error::no mirror could supply the local TeX repository"
exit 1
