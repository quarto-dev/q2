#!/bin/bash
# run-demo.sh: check, prepare and run the git-epochs demo from this bundle (macOS, Apple Silicon).
#
# Bash on purpose: Node may not be installed when a colleague first runs this, and the macOS system bash is 3.2, so no
# bash 4 features (no associative arrays, no array-slurping builtins, no case-changing expansions, no append-redirect
# shorthand, no fractional read timeouts); the test harness greps for them.
# Under 3.2 an empty array expands as ${arr[@]+"${arr[@]}"}. A check_* function that finds something missing returns
# non-zero, so call it as `check_x || rc=$?`.
#
# Plan 3.1 of claude-notes/plans/2026-12-06-ge-demo-bundle-epic/ wrote the skeleton and --check; plan 3.2 added
# --bootstrap; plan 3.3 added the launcher (the default action, stories, play, --cleanup).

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
Usage: ./run-demo.sh [demo options...]
       ./run-demo.sh stories [demo options...]
       ./run-demo.sh play <preset> [--story] [demo options...]
       ./run-demo.sh --check | --bootstrap [--yes] | --cleanup | --help

  (no arguments)   Check the prerequisites, then play every story from this bundle, one after another.
  stories          The same, with demo options: --fast, --presets a,b, --keep-going, --dwell <ms>, --seed <n>,
                   --screen <n>, --display <WxH>. A leading option such as --fast is forwarded as if stories were typed.
  play <preset>    Start one preset for free play (the playground) instead of the scripted story. Presets:
                   hub-browser, hub-vscode-host, hub-vscode-clone, vscode-share.
  play <preset> --story
                   Play the preset's story first, then keep the windows for free play. Click the host terminal, then press
                   Ctrl-] to leave the story early and keep the windows as they are. Not with --fast.
  --check          Report each prerequisite, the display size and the command that fixes anything missing.
                   Changes nothing on this machine.
  --bootstrap      Install what is missing, asking before each step. Homebrew itself is never installed for you.
  --yes            With --bootstrap: do not ask before each install (required when stdin is not a terminal).
  --cleanup        List demo processes left running from this bundle and, after a yes, stop them.
  --help           Show this help.

State, caches and browsers stay inside this bundle (state/<preset>, cache/, browsers/). One run at a time.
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

# ---- bootstrap ----

RV_INSTALL_URL=https://a2-ai.github.io/rv-docs/install.sh

# Everything the demo downloads or caches lives inside the bundle (D8). The launcher exports the same variables at run time.
export_cache_env() {
  export PLAYWRIGHT_BROWSERS_PATH="$BROWSERS_DIR"
  export UV_CACHE_DIR="$BUNDLE_ROOT/cache/uv"
  export RV_CACHE_DIR="$BUNDLE_ROOT/cache/rv"
}

# Put the accepted Node (PATH or the keg-only formula) first, so npm, npx and the VS Code downloader find it.
use_node_path() {
  QUIET=1 check_node || true
  if [ -n "$NODE_BIN_DIR" ]; then
    PATH="$NODE_BIN_DIR:$PATH"
    export PATH
  fi
}

OFFERED=0
DECLINED=0
FAILED=0

# ask: prints the prompt and reads one answer. End-of-file (Ctrl-D) counts as no, and since the input has ended, as no
# for every later prompt too.
EOF_SEEN=0
ask() {
  local ans=n
  if [ "$EOF_SEEN" = 1 ]; then
    echo "Run it? [y/N] n (input ended)"
    return 1
  fi
  if [ "$ASSUME_YES" = 1 ]; then
    echo "Running it without asking (--yes)."
    return 0
  fi
  printf 'Run it? [y/N] '
  read -r ans || { echo; ans=n; EOF_SEEN=1; }
  case "$ans" in
    y | Y | yes | YES | Yes) return 0 ;;
  esac
  return 1
}

# offer <check function> <title> <network note> <command to show> <runner function>
offer() {
  local rc=0
  QUIET=1 "$1" || rc=$?
  [ "$rc" = 1 ] || return 0
  OFFERED=$((OFFERED + 1))
  echo
  echo "== $2"
  echo "   command: $4"
  echo "   network: $3"
  if ask; then
    if "$5"; then
      echo "   done"
    else
      FAILED=$((FAILED + 1))
      echo "   FAILED: $4" >&2
    fi
  else
    DECLINED=$((DECLINED + 1))
    echo "   skipped"
  fi
}

run_brew_node() {
  "$BREW_BIN" install "node@$NODE_MAJOR"
  use_node_path
}
run_brew_uv() { "$BREW_BIN" install uv; }
run_brew_r() { "$BREW_BIN" install --cask r; }
run_rv() { curl -sSL "$RV_INSTALL_URL" | /bin/bash; }
run_npm_ci() {
  use_node_path
  (cd "$REPO_DIR" && npm ci --no-audit --no-fund)
}
run_chromium() {
  use_node_path
  (cd "$REPO_DIR" && npx playwright install chromium)
}
# The demo's own downloader, so the cache path and version have one source of truth (plan 2.2's fetch-vscode.mjs).
run_vscode() {
  use_node_path
  (cd "$REPO_DIR" && QUARTO_HUB_E2E_VSCODE_VERSION="$VSCODE_VERSION" node "$EXT_DIR/demo/bundle/fetch-vscode.mjs")
}

do_bootstrap() {
  read_manifest
  setup_path
  export_cache_env
  if [ "$ASSUME_YES" != 1 ] && [ ! -t 0 ]; then
    echo "run-demo.sh: stdin is not a terminal, so --bootstrap cannot ask before installing." >&2
    echo "Falling back to --check; run --bootstrap in a terminal, or add --yes to install without asking." >&2
    echo
    check_brew >/dev/null 2>&1 || true
    do_check || true
    return 2
  fi

  check_brew >/dev/null 2>&1 || true
  if [ -z "$BREW_BIN" ]; then
    local need=0 fn
    for fn in check_node check_uv check_r; do
      QUIET=1 "$fn" || need=1
    done
    if [ "$need" = 1 ]; then
      echo "Homebrew is not installed, and Node, uv and R come from it. run-demo.sh never installs Homebrew."
      echo "Install it yourself, then run ./run-demo.sh --bootstrap again:"
      # shellcheck disable=SC2016  # the command is printed, not run
      echo '  /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"'
      echo "(see https://brew.sh)"
      return 1
    fi
  fi

  use_node_path
  echo "Nothing is installed without your yes. HTTPS_PROXY and HTTP_PROXY, if set, are passed to every step."
  echo "Downloads and caches stay inside $BUNDLE_ROOT; only the Homebrew installs and the rv script touch the rest of this Mac."

  offer check_node "Node $NODE_MAJOR (Homebrew)" "yes, about 60 MB" "brew install node@$NODE_MAJOR" run_brew_node
  offer check_uv "uv (Homebrew)" "yes, about 20 MB" "brew install uv" run_brew_uv
  offer check_r "R (Homebrew cask)" "yes, about 100 MB; the package installer may ask for an administrator password" \
    "brew install --cask r" run_brew_r
  offer check_rv "rv (installer script, piped to bash; installs into ~/.local/bin)" "yes, a few MB" \
    "curl -sSL $RV_INSTALL_URL | /bin/bash" run_rv
  offer check_npm_install "npm packages for the demo" "yes, a few hundred MB" "npm ci --no-audit --no-fund (in repo/)" run_npm_ci
  offer check_chromium "Chromium for the demo's browser" "yes, about 150 MB, into $BROWSERS_DIR" \
    "PLAYWRIGHT_BROWSERS_PATH=$BROWSERS_DIR npx playwright install chromium" run_chromium
  offer check_vscode "VS Code $VSCODE_VERSION for the demo" "yes, about 130 MB, into the bundle's .vscode-test cache" \
    "node demo/bundle/fetch-vscode.mjs (the demo's own downloader)" run_vscode

  echo
  if [ "$OFFERED" = 0 ]; then
    echo "Nothing to install."
  fi
  echo "Checking again:"
  echo
  do_check
}

# ---- launcher ----

STATE_DIR="$BUNDLE_ROOT/state"
LOCK_FILE="$STATE_DIR/.lock"
HAVE_LOCK=0

release_lock() {
  if [ "$HAVE_LOCK" = 1 ] && [ "$(cat "$LOCK_FILE" 2>/dev/null)" = "$$" ]; then
    rm -f "$LOCK_FILE"
  fi
  HAVE_LOCK=0
}

# One run at a time: two runs share the state directory and VS Code's state. The demo's ports are random, so the lock is
# a pid file rather than a listener check. A lock that names a dead pid is stale and is replaced.
acquire_lock() {
  local other
  mkdir -p "$STATE_DIR"
  if [ -f "$LOCK_FILE" ]; then
    other=$(cat "$LOCK_FILE" 2>/dev/null || true)
    case "$other" in
      '' | *[!0-9]*) ;;
      *)
        if kill -0 "$other" 2>/dev/null; then
          die "another run (pid $other) is already running from this bundle (lock: $LOCK_FILE). Stop it first, or run ./run-demo.sh --cleanup."
        fi
        ;;
    esac
  fi
  echo "$$" >"$LOCK_FILE"
  HAVE_LOCK=1
  trap release_lock EXIT
}

# Run the checks quietly; on a failure, show the full report and the way to fix it, and do not start the demo.
preflight() {
  read_manifest
  setup_path
  check_brew >/dev/null 2>&1 || true
  if ! QUIET=1 do_check >/dev/null; then
    do_check || true
    echo "Run ./run-demo.sh --bootstrap to install what is missing." >&2
    return 1
  fi
  use_node_path
}

# run_demo <npm script> <args...>: the demo child, under caffeinate (the VS Code window is always headed, and a locked
# screen or display sleep breaks every story). In bash a trap does not run while a foreground child runs, so the child
# starts in the background and the script waits; a signal is forwarded as itself so that the demo tears down its windows
# and processes (demo/launch.mjs).
run_demo() {
  local script=$1 pid rc=0
  shift
  export_cache_env
  export Q2_BINARY="$BUNDLE_ROOT/bin/q2"
  acquire_lock
  cd "$REPO_DIR"
  caffeinate -dimsu npm run "$script" -w quarto-hub-vscode -- "$@" &
  pid=$!
  trap 'kill -INT "$pid" 2>/dev/null' INT
  trap 'kill -TERM "$pid" 2>/dev/null' TERM
  trap 'kill -HUP "$pid" 2>/dev/null' HUP
  wait "$pid" || rc=$?
  trap - INT TERM HUP
  # The first wait returns early when a trap fired; this one collects the child once it has stopped.
  wait "$pid" 2>/dev/null || rc=$?
  local f
  for f in "$STATE_DIR"/*/logs/events.jsonl; do
    [ -f "$f" ] && echo "event log: $f"
  done
  return "$rc"
}

do_cleanup() {
  local lines pids="" line pid
  lines=$(pgrep -fl "$BUNDLE_ROOT" 2>/dev/null || true)
  while IFS= read -r line; do
    pid=${line%% *}
    case "$pid" in
      '' | *[!0-9]*) continue ;;
    esac
    # This script's own command line names the bundle too.
    [ "$pid" = "$$" ] && continue
    echo "  $line"
    pids="$pids $pid"
  done <<<"$lines"
  if [ -z "$pids" ]; then
    echo "No orphaned demo processes from $BUNDLE_ROOT."
    return 0
  fi
  echo "These processes run from $BUNDLE_ROOT."
  if ask; then
    # shellcheck disable=SC2086  # the pids are a word list on purpose
    env kill -TERM $pids || true
    echo "Sent TERM to:$pids"
  else
    echo "Left them running."
  fi
}

# ---- main ----

# Script flags come first. Any other leading option is a demo option and is forwarded as if `stories` had been typed.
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
      if [ -n "$ACTION" ]; then
        echo "run-demo.sh: unknown flag: $1" >&2
        usage >&2
        exit 2
      fi
      ACTION=stories
      break
      ;;
    stories | play)
      [ -z "$ACTION" ] || die "$1 cannot be combined with --$ACTION."
      ACTION=$1
      shift
      break
      ;;
    *) die "unknown command: $1 (see ./run-demo.sh --help)" ;;
  esac
  shift
done

case "${ACTION:-stories}" in
  check)
    read_manifest
    setup_path
    # check_node reads BREW_BIN, so Homebrew is looked up first; do_check runs it again for its report.
    check_brew >/dev/null 2>&1 || true
    do_check
    ;;
  bootstrap)
    rc=0
    do_bootstrap || rc=$?
    exit "$rc"
    ;;
  cleanup)
    do_cleanup
    ;;
  stories)
    preflight || exit 1
    rc=0
    run_demo demo:all --root "$STATE_DIR" "$@" || rc=$?
    exit "$rc"
    ;;
  play)
    [ $# -gt 0 ] && [ "${1#-}" = "$1" ] || die "play needs a preset: ./run-demo.sh play <preset> [demo options...]"
    PRESET=$1
    shift
    case "$PRESET" in */*) die "bad preset name: $PRESET" ;; esac
    # --story is the friendlier spelling of the launcher's --play (the story, then free play). --fast ends the run after
    # the story, so there is no free play to hand over to.
    story=0
    has_fast=0
    rest=()
    for a in "$@"; do
      case "$a" in
        --story) story=1 ;;
        *)
          [ "$a" = --fast ] && has_fast=1
          rest+=("$a")
          ;;
      esac
    done
    if [ "$story" = 1 ]; then
      [ "$has_fast" = 0 ] || die "--story and --fast cannot be combined: --fast ends the run after the story, so there is no free play to hand over to."
      set -- --play ${rest[@]+"${rest[@]}"}
    fi
    preflight || exit 1
    rc=0
    run_demo demo --preset "$PRESET" --root "$STATE_DIR/$PRESET" "$@" || rc=$?
    exit "$rc"
    ;;
esac
