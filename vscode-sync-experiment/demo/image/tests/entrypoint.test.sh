#!/bin/bash
# Test harness for demo/image/entrypoint.sh (plan 5.3 of the demo bundle epic).
#
# Plain bash (runs under bash 3.2 on macOS and bash 5 on Linux). It runs the entrypoint as `/bin/bash entrypoint.sh`
# against a fake GE_DEMO_HOME in a temporary directory, with stub `Xvfb`, `openbox`, `node` and `npm` first on PATH.
# The seams are X11_SOCKET_DIR (so a stub Xvfb never touches /tmp/.X11-unix), GE_DEMO_HOME and OUT_DIR. What the stubs
# cannot check (tini as PID 1, real Xvfb readiness, openbox's effect on window bounds, real hub teardown) is checked by
# the plan's end-to-end gate.
#
#   bash demo/image/tests/entrypoint.test.sh

# shellcheck disable=SC2016  # the stub bodies are single-quoted on purpose: they expand when the stub runs
set -u
HERE=$(cd "$(dirname "$0")" && pwd -P)
SCRIPT_SRC=$(cd "$HERE/.." && pwd -P)/entrypoint.sh

PASS=0
FAIL=0
CASE=""
T=""
OUT=""
RC=0
ROOT=$(mktemp -d "${TMPDIR:-/tmp}/ge-entrypoint-test.XXXXXX")
trap 'rm -rf "$ROOT"' EXIT

ok() { PASS=$((PASS + 1)); }
bad() {
  FAIL=$((FAIL + 1))
  echo "FAIL [$CASE] $1"
  if [ -n "$OUT" ]; then echo "---- output (rc=$RC) ----"; echo "$OUT"; echo "----"; fi
  if [ -f "$T/calls.log" ]; then echo "---- calls ----"; cat "$T/calls.log"; echo "----"; fi
}
expect_rc() { if [ "$RC" = "$1" ]; then ok; else bad "expected exit $1, got $RC"; fi; }
expect_out() { if printf '%s\n' "$OUT" | grep -Eq -- "$1"; then ok; else bad "output lacks /$1/"; fi; }
expect_call() { if grep -Eq -- "$1" "$T/calls.log"; then ok; else bad "calls lack /$1/"; fi; }
expect_no_call() { if grep -Eq -- "$1" "$T/calls.log"; then bad "calls have /$1/"; else ok; fi; }
expect_true() { if eval "$2"; then ok; else bad "$1"; fi; }

stub() { # stub <dir> <name> <body>
  printf '#!/bin/bash\n%s\n' "$3" >"$1/$2"
  chmod +x "$1/$2"
}

new_case() {
  CASE="$1"
  OUT=""
  RC=0
  T="$ROOT/$(echo "$1" | tr -c 'A-Za-z0-9\n' '_')"
  rm -rf "$T"
  mkdir -p "$T/stubs" "$T/x11" "$T/home/repo/vscode-sync-experiment" "$T/home/state" "$T/out"
  : >"$T/calls.log"
  printf '{"commit":"0123456789abcdef0123456789abcdef01234567","dirty":false,"platform":"linux-arm64"}\n' >"$T/home/MANIFEST.json"
  # Xvfb logs its arguments, creates the socket for the display it is given, and stays up.
  stub "$T/stubs" Xvfb 'echo "Xvfb $*" >>"'"$T"'/calls.log"; : >"'"$T"'/x11/X${1#:}"; exec sleep 30'
  stub "$T/stubs" openbox 'echo "openbox DISPLAY=${DISPLAY:-unset}" >>"'"$T"'/calls.log"; exec sleep 30'
  stub "$T/stubs" node 'echo "node $*" >>"'"$T"'/calls.log"'
  # The launcher stub: logs its command line, DISPLAY and Q2_BINARY, then behaves per STUB_NPM.
  stub "$T/stubs" npm 'echo "npm $*" >>"'"$T"'/calls.log"
echo "env DISPLAY=${DISPLAY:-unset} Q2_BINARY=${Q2_BINARY:-unset} SHELL=${SHELL:-unset}" >>"'"$T"'/calls.log"
case "${STUB_NPM:-exit0}" in
  exit0) exit 0 ;;
  exit3) exit 3 ;;
  hang)
    trap '"'"'echo "npm got INT" >>"'"$T"'/calls.log"; exit 7'"'"' INT
    trap '"'"'echo "npm got TERM" >>"'"$T"'/calls.log"; exit 9'"'"' TERM
    mkdir -p "'"$T"'/home/state/hub-browser/logs"; echo log >"'"$T"'/home/state/hub-browser/logs/events.jsonl"
    : >"'"$T"'/hung"
    while :; do sleep 0.2; done ;;
esac'
}

run_ep() { # run_ep <args...>
  OUT=$(PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/out" \
    GE_DEMO_XVFB_WAIT=5 /bin/bash "$SCRIPT_SRC" "$@" 2>&1)
  RC=$?
}

# ---- subcommand mapping ----

new_case "stories forwards options"
run_ep stories --fast --presets hub-browser
expect_rc 0
expect_call 'npm run demo:all -w quarto-hub-vscode -- --root '"$T"'/home/state --display 1920x1200 --fast --presets hub-browser'

new_case "no arguments means stories"
run_ep
expect_rc 0
expect_call 'npm run demo:all -w quarto-hub-vscode -- --root '"$T"'/home/state --display 1920x1200'

new_case "a leading option is forwarded as stories"
run_ep --fast
expect_rc 0
expect_call 'demo:all .* --fast'

new_case "play maps to demo --preset without --play"
run_ep play hub-vscode-host
expect_rc 0
expect_call 'npm run demo -w quarto-hub-vscode -- --preset hub-vscode-host --root '"$T"'/home/state/hub-vscode-host --display 1920x1200'
expect_no_call '--play'

new_case "play needs a preset"
run_ep play
expect_rc 2
expect_out 'play needs a preset'
expect_no_call '^Xvfb'

new_case "play rejects a path-like preset"
run_ep play ../x
expect_rc 2

new_case "shell runs zsh after the display is up"
stub "$T/stubs" zsh 'echo "zsh $*" >>"'"$T"'/calls.log"'
run_ep shell
expect_rc 0
expect_call '^zsh'
expect_call '^openbox DISPLAY=:99'

new_case "help prints usage and starts nothing"
run_ep --help
expect_rc 0
expect_out 'Usage:'
expect_out 'DISPLAY_SIZE'
expect_no_call '^Xvfb'

new_case "unknown subcommand"
run_ep frobnicate
expect_rc 2
expect_no_call '^Xvfb'

# ---- display size ----

new_case "DISPLAY_SIZE is passed to Xvfb and to the demo"
DISPLAY_SIZE=1440x900 run_ep stories --fast
expect_rc 0
expect_call '^Xvfb :99 -screen 0 1440x900x24'
expect_call '--display 1440x900'

new_case "default DISPLAY_SIZE is 1920x1200"
run_ep stories
expect_call '^Xvfb :99 -screen 0 1920x1200x24'

for bad_size in 1920 axb 799x900 1000x799 1920x1200x24 ' 1920x1200' 1920X1200; do
  new_case "invalid DISPLAY_SIZE [$bad_size]"
  DISPLAY_SIZE="$bad_size" run_ep stories
  expect_rc 2
  expect_out 'DISPLAY_SIZE'
  expect_no_call '^Xvfb'
done

# ---- environment and order ----

new_case "environment and start order"
run_ep stories --fast
expect_call 'env DISPLAY=:99 Q2_BINARY='"$T"'/home/bin/q2 SHELL=/bin/zsh'
order=$(grep -nE '^(Xvfb|openbox|npm) ' "$T/calls.log" | sed -E 's/^[0-9]+:([A-Za-z]+) .*/\1/' | tr '\n' ' ')
expect_true "order was: $order" '[ "$order" = "Xvfb openbox npm " ]'
expect_out 'commit 0123456789ab'

new_case "the demo's exit code is the container's"
STUB_NPM=exit3 run_ep stories
expect_rc 3

new_case "logs are copied to /out when it is a directory"
mkdir -p "$T/home/state/hub-browser/logs"
echo evt >"$T/home/state/hub-browser/logs/events.jsonl"
run_ep stories --fast
expect_true "events.jsonl copied" '[ -f "$T/out/hub-browser/logs/events.jsonl" ]'

new_case "no /out directory is fine"
OUT=$(PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/nonexistent" GE_DEMO_XVFB_WAIT=5 /bin/bash "$SCRIPT_SRC" stories 2>&1)
RC=$?
expect_rc 0

new_case "Xvfb that never makes its socket stops with a message"
stub "$T/stubs" Xvfb 'echo "Xvfb $*" >>"'"$T"'/calls.log"; exec sleep 30'
OUT=$(PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/out" GE_DEMO_XVFB_WAIT=1 /bin/bash "$SCRIPT_SRC" stories 2>&1)
RC=$?
expect_rc 1
expect_out 'Xvfb'
expect_no_call '^npm'

# ---- SIGTERM ----

# The container runs the entrypoint under bash 5 (Ubuntu). Bash 3.2 (macOS /bin/bash) does not deliver INT to a background
# stub the way bash 4+ does, so this case needs bash 4+ (run the harness with Homebrew's bash on a Mac).
if [ "${BASH_VERSINFO[0]}" -lt 4 ]; then
  echo "skipped: the SIGTERM case needs bash 4+ (this is bash $BASH_VERSION)"
else
  new_case "SIGTERM sends INT to the launcher, copies logs and exits with its code"
  (
    # Job control, so that the background entrypoint does not start with SIGINT ignored (a plain `&` ignores it).
    set -m
    PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/out" GE_DEMO_XVFB_WAIT=5 STUB_NPM=hang \
      /bin/bash "$SCRIPT_SRC" stories >"$T/ep.out" 2>&1 &
    echo $! >"$T/ep.pid"
    wait $!
    echo $? >"$T/ep.rc"
  ) &
  waiter=$!
  i=0
  while [ ! -f "$T/hung" ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
  kill -TERM "$(cat "$T/ep.pid")"
  wait "$waiter"
  RC=$(cat "$T/ep.rc")
  OUT=$(cat "$T/ep.out")
  expect_call 'npm got INT'
  expect_no_call 'npm got TERM'
  expect_rc 7
  expect_true "logs copied after the signal" '[ -f "$T/out/hub-browser/logs/events.jsonl" ]'

fi

echo "$PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
