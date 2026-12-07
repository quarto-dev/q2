#!/bin/bash
# run-demo.sh: check, prepare and run the git-epochs demo from this bundle (macOS, Apple Silicon).
#
# Bash on purpose: Node may not be installed when a colleague first runs this, and the macOS system bash is 3.2, so no
# bash 4 features (no associative arrays, no array-slurping builtins, no case-changing expansions, no append-redirect
# shorthand, no fractional read timeouts); the test harness greps for them.
# Under 3.2 an empty array expands as ${arr[@]+"${arr[@]}"}. A check_* function that finds something missing returns
# non-zero, so call it as `check_x || rc=$?`.
#
# Plan 3.1 of claude-notes/plans/2026-12-06-ge-demo-bundle-epic/ wrote the skeleton and --check; plan 3.2 adds
# --bootstrap and plan 3.3 the launcher.

# shellcheck disable=SC2034  # NODE_BIN_DIR and ASSUME_YES are read by the --bootstrap and launcher plans (3.2, 3.3)
set -euo pipefail

# The floor below which the demo warns that the display is small. Equal to MIN_DISPLAY in demo/src/layout.ts
# (a test in tests/run-demo.test.sh keeps the two the same). Keep each on one line.
MIN_DISPLAY_WIDTH=1440
MIN_DISPLAY_HEIGHT=900

BUNDLE_ROOT=$(cd "$(dirname "$0")" && pwd -P)
REPO_DIR="$BUNDLE_ROOT/repo"
EXT_DIR="$REPO_DIR/vscode-sync-experiment"
BROWSERS_DIR="$BUNDLE_ROOT/browsers"
MANIFEST="$BUNDLE_ROOT/MANIFEST.json"

# Test-only seam: the directories searched for `brew` (a colon-separated list).
BREW_DIRS=${GE_DEMO_BREW_DIRS:-/opt/homebrew/bin:/usr/local/bin}

QUIET=${QUIET:-0}
ASSUME_YES=0
NODE_BIN_DIR=""
BREW_BIN=""

usage() {
  cat <<'USAGE'
Usage: ./run-demo.sh [--check | --bootstrap [--yes] | --cleanup | --help]

  --check       Report each prerequisite, the display size and the command that fixes anything missing.
                Changes nothing on this machine.
  --bootstrap   Install what is missing (plan 3.2).
  --yes         With --bootstrap: do not ask before each install.
  --cleanup     Remove the demo's temporary state (plan 3.3).
  --help        Show this help.
USAGE
}

die() {
  echo "run-demo.sh: $*" >&2
  exit 2
}

# ---- reporting ----

# say <status> <label> <detail> [fix]: one line per check, silent when QUIET=1.
say() {
  [ "$QUIET" = 1 ] && return 0
  if [ -n "${4:-}" ]; then
    printf '%-8s %-16s %s\n         fix: %s\n' "$1" "$2" "$3" "$4"
  else
    printf '%-8s %-16s %s\n' "$1" "$2" "$3"
  fi
}

manifest_value() { plutil -extract "$1" raw -o - "$MANIFEST" 2>/dev/null; }

read_manifest() {
  [ -f "$MANIFEST" ] || die "MANIFEST.json is missing from $BUNDLE_ROOT; extract the bundle again."
  NODE_MAJOR=$(manifest_value nodeMajor) || die "MANIFEST.json has no nodeMajor."
  VSCODE_VERSION=${QUARTO_HUB_E2E_VSCODE_VERSION:-$(manifest_value vscodeVersion)} || die "MANIFEST.json has no vscodeVersion."
}

# Homebrew's directories, the rv installer's directory and the versioned Node keg are not always on PATH.
setup_path() {
  local d new="" IFS=:
  for d in $BREW_DIRS; do
    [ -n "$d" ] && new="$new$d:"
  done
  PATH="$new$HOME/.local/bin:$PATH"
  export PATH
}

# ---- checks: 0 ok, 1 MISSING, 2 warn ----

check_arch() {
  local arch native
  arch=$(uname -m)
  if [ "$arch" = arm64 ]; then
    say ok "Apple Silicon" "arm64"
    return 0
  fi
  # A Terminal running under Rosetta on Apple Silicon reports x86_64 but the hardware key says 1.
  native=$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)
  if [ "$native" = 1 ]; then
    say ok "Apple Silicon" "Terminal runs under Rosetta; the hardware is arm64"
    return 0
  fi
  say MISSING "Apple Silicon" "this Intel Mac is unsupported; the bundle is darwin-arm64 only"
  return 1
}

check_brew() {
  local d IFS=:
  BREW_BIN=""
  for d in $BREW_DIRS; do
    if [ -n "$d" ] && [ -x "$d/brew" ]; then
      BREW_BIN="$d/brew"
      break
    fi
  done
  if [ -z "$BREW_BIN" ] && command -v brew >/dev/null 2>&1; then
    BREW_BIN=$(command -v brew)
  fi
  if [ -z "$BREW_BIN" ]; then
    # shellcheck disable=SC2016  # the command is printed, not run
    say MISSING Homebrew "not found" '/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"'
    return 1
  fi
  say ok Homebrew "$BREW_BIN"
}

# `git --version` as well as xcode-select: /usr/bin/git exists without the tools and fails when run.
check_clt() {
  if xcode-select -p >/dev/null 2>&1 && git --version >/dev/null 2>&1; then
    say ok "Command Line Tools" "$(xcode-select -p 2>/dev/null)"
    return 0
  fi
  say MISSING "Command Line Tools" "not installed" "xcode-select --install"
  return 1
}

node_major_of() { # node_major_of <node binary>
  local v
  v=$("$1" --version 2>/dev/null) || return 1
  v=${v#v}
  echo "${v%%.*}"
}

# Accepts the pinned major from PATH or from the keg-only versioned formula, and sets NODE_BIN_DIR.
check_node() {
  local want=${NODE_MAJOR} cand major found="" seen=""
  NODE_BIN_DIR=""
  if cand=$(command -v node 2>/dev/null); then
    major=$(node_major_of "$cand" || true)
    seen="node $major at $cand"
    if [ "$major" = "$want" ]; then
      NODE_BIN_DIR=$(dirname "$cand")
      found="$cand"
    fi
  fi
  if [ -z "$found" ] && [ -n "$BREW_BIN" ]; then
    local prefix
    prefix=$("$BREW_BIN" --prefix "node@$want" 2>/dev/null || true)
    if [ -n "$prefix" ] && [ -x "$prefix/bin/node" ]; then
      major=$(node_major_of "$prefix/bin/node" || true)
      if [ "$major" = "$want" ]; then
        NODE_BIN_DIR="$prefix/bin"
        found="$prefix/bin/node"
      fi
    fi
  fi
  if [ -n "$found" ]; then
    say ok "Node $want" "$("$found" --version) at $found"
    return 0
  fi
  say MISSING "Node $want" "${seen:-not found}" "brew install node@$want"
  return 1
}

check_r() {
  if command -v R >/dev/null 2>&1; then
    say ok R "$(R --version 2>/dev/null | sed -n 1p)"
    return 0
  fi
  say MISSING R "not found" "brew install r"
  return 1
}

check_rv() {
  if command -v rv >/dev/null 2>&1; then
    say ok rv "$(rv --version 2>/dev/null | sed -n 1p)"
    return 0
  fi
  say MISSING rv "not found" "curl -sSL https://a2-ai.github.io/rv-docs/install.sh | bash"
  return 1
}

check_uv() {
  if command -v uv >/dev/null 2>&1; then
    say ok uv "$(uv --version 2>/dev/null | sed -n 1p)"
    return 0
  fi
  say MISSING uv "not found" "brew install uv"
  return 1
}

check_q2() {
  local q2="$BUNDLE_ROOT/bin/q2"
  if [ ! -f "$q2" ]; then
    say MISSING q2 "$q2 does not exist" "extract the bundle again"
    return 1
  fi
  if [ ! -x "$q2" ]; then
    say MISSING q2 "$q2 is not executable" "chmod +x $q2"
    return 1
  fi
  if xattr -p com.apple.quarantine "$q2" >/dev/null 2>&1; then
    say MISSING q2 "$q2 carries com.apple.quarantine" "xattr -dr com.apple.quarantine $BUNDLE_ROOT"
    return 1
  fi
  say ok q2 "$q2"
}

# npm writes node_modules/.package-lock.json last, so a missing or older one means an interrupted or stale install.
check_npm_install() {
  local hidden="$REPO_DIR/node_modules/.package-lock.json" lock="$REPO_DIR/package-lock.json"
  if [ -s "$hidden" ] && [ "$hidden" -nt "$lock" ]; then
    say ok "npm packages" "$REPO_DIR/node_modules"
    return 0
  fi
  say MISSING "npm packages" "repo/node_modules is missing or incomplete" "./run-demo.sh --bootstrap"
  return 1
}

check_vscode() {
  local dir="$EXT_DIR/.vscode-test/vscode-darwin-arm64-$VSCODE_VERSION" f
  for f in "$dir"/*.app/Contents/MacOS/*; do
    if [ -f "$f" ]; then
      say ok "VS Code" "$VSCODE_VERSION"
      return 0
    fi
  done
  say MISSING "VS Code" "version $VSCODE_VERSION is not downloaded" "./run-demo.sh --bootstrap"
  return 1
}

check_chromium() {
  local d
  for d in "$BROWSERS_DIR"/chromium-*; do
    if [ -f "$d/INSTALLATION_COMPLETE" ] && [ -d "$d/chrome-mac-arm64" ]; then
      say ok Chromium "$d"
      return 0
    fi
  done
  say MISSING Chromium "not installed in $BROWSERS_DIR" "./run-demo.sh --bootstrap"
  return 1
}

# The full display size (NSScreen.frame, not visibleFrame), as "<screen count> <width> <height>".
check_display() {
  local out n w h
  if ! out=$(osascript -l JavaScript -e 'ObjC.import("AppKit"); var s = $.NSScreen.screens; var f = s.objectAtIndex(0).frame; s.count + " " + f.size.width + " " + f.size.height' 2>/dev/null); then
    say warn Display "osascript could not read the display (no GUI session? over ssh?); the size was not checked"
    return 2
  fi
  read -r n w h <<<"$out"
  case "$n$w$h" in
    '' | *[!0-9]*)
      say warn Display "osascript printed '$out'; the size was not checked"
      return 2
      ;;
  esac
  if [ "$w" -lt "$MIN_DISPLAY_WIDTH" ] || [ "$h" -lt "$MIN_DISPLAY_HEIGHT" ]; then
    say warn Display "${w}x${h} is below the ${MIN_DISPLAY_WIDTH}x${MIN_DISPLAY_HEIGHT} the demo is designed for; windows will be small ($n screen(s); pass --screen N to use another)"
    return 2
  fi
  say ok Display "${w}x${h} ($n screen(s); pass --screen N to use another)"
}

check_lsof() {
  if command -v lsof >/dev/null 2>&1; then
    say ok lsof "$(command -v lsof)"
    return 0
  fi
  say MISSING lsof "not found; the demo's teardown needs it" "restore /usr/sbin/lsof (it ships with macOS)"
  return 1
}

# ---- actions ----

do_check() {
  local missing=0 warns=0 rc fn
  for fn in check_arch check_brew check_clt check_node check_r check_rv check_uv check_q2 check_npm_install \
    check_vscode check_chromium check_display check_lsof; do
    rc=0
    "$fn" || rc=$?
    case "$rc" in
      1) missing=$((missing + 1)) ;;
      2) warns=$((warns + 1)) ;;
    esac
  done
  echo
  if [ "$missing" -gt 0 ]; then
    echo "$missing missing; the demo cannot run yet. Run ./run-demo.sh --bootstrap, or the fix commands above."
    return 1
  fi
  if [ "$warns" -gt 0 ]; then
    echo "all prerequisites present; $warns warning(s)"
  else
    echo "all prerequisites present"
  fi
}

# ---- main ----

ACTION=""
while [ $# -gt 0 ]; do
  case "$1" in
    --check) ACTION=check ;;
    --bootstrap) ACTION=bootstrap ;;
    --cleanup) ACTION=cleanup ;;
    --yes) ASSUME_YES=1 ;;
    --help | -h)
      usage
      exit 0
      ;;
    -*)
      echo "run-demo.sh: unknown flag: $1" >&2
      usage >&2
      exit 2
      ;;
    *) break ;;
  esac
  shift
done

case "$ACTION" in
  check)
    read_manifest
    setup_path
    # check_node reads BREW_BIN, so Homebrew is looked up first; do_check runs it again for its report.
    check_brew >/dev/null 2>&1 || true
    do_check
    ;;
  *)
    echo "run-demo.sh: ${ACTION:-running the demo} is not implemented yet." >&2
    exit 2
    ;;
esac
