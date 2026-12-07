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
# Background stubs (x11vnc, websockify) log from their own processes, possibly after the entrypoint has exited: retry briefly.
expect_call() {
  local i=0
  while ! grep -Eq -- "$1" "$T/calls.log" && [ $i -lt 20 ]; do sleep 0.1; i=$((i + 1)); done
  if grep -Eq -- "$1" "$T/calls.log"; then ok; else bad "calls lack /$1/"; fi
}
expect_no_call() { if grep -Eq -- "$1" "$T/calls.log"; then bad "calls have /$1/"; else ok; fi; }
expect_true() { if eval "$2"; then ok; else bad "$1"; fi; }

stub() { # stub <dir> <name> <body>
  printf '#!/bin/bash\n%s\n' "$3" >"$1/$2"
  chmod +x "$1/$2"
}

new_case() {
  [ -n "${TRACE_CASES:-}" ] && echo "case: $1" >&2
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
  # The viewer: x11vnc and websockify log their arguments and stay up; ss reports one established connection on the VNC
  # port while the file $T/viewer exists (the real command prints one row per connection, with -H and no header).
  stub "$T/stubs" x11vnc 'echo "x11vnc $*" >>"'"$T"'/calls.log"; echo $$ >"'"$T"'/x11vnc.pid"; exec sleep 30'
  stub "$T/stubs" websockify 'echo "websockify $*" >>"'"$T"'/calls.log"; echo $$ >"'"$T"'/websockify.pid"; exec sleep 30'
  stub "$T/stubs" ss 'echo "ss $*" >>"'"$T"'/calls.log"; [ -f "'"$T"'/viewer" ] && echo "ESTAB 0 0 127.0.0.1:5900 127.0.0.1:41234"; exit 0'
  # The launcher stub: logs its command line, DISPLAY and Q2_BINARY, then behaves per STUB_NPM.
  # It first waits (up to 3 s) for the openbox and viewer stubs to have logged, because the entrypoint kills them as
  # soon as it exits (on a fast Linux machine the entrypoint can finish before a stub's bash has started: plan 6.3).
  stub "$T/stubs" npm 'i=0; while [ $i -lt 30 ] && { ! grep -q "^openbox" "'"$T"'/calls.log" || ! grep -q "^x11vnc" "'"$T"'/calls.log" || ! grep -q "^websockify" "'"$T"'/calls.log"; }; do sleep 0.1; i=$((i + 1)); done
echo "npm $*" >>"'"$T"'/calls.log"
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

# The `shell` command's zsh: it waits (up to 3 s) for the openbox stub to have logged before it logs and exits, because
# the entrypoint kills its children as soon as zsh returns (plan 6.3: on a fast Linux machine that beat the stub).
stub_zsh() {
  stub "$T/stubs" zsh 'i=0; while [ $i -lt 30 ] && ! grep -q "^openbox" "'"$T"'/calls.log"; do sleep 0.1; i=$((i + 1)); done
echo "zsh $*" >>"'"$T"'/calls.log"'
}

# The viewer wait is off by default (WAIT_ENV=0) so the older cases need no viewer; the viewer cases set WAIT_ENV.
run_ep() { # run_ep <args...>
  OUT=$(PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/out" \
    GE_DEMO_XVFB_WAIT=5 GE_DEMO_WAIT="${WAIT_ENV-0}" GE_DEMO_VIEWER_TIMEOUT="${TIMEOUT_ENV-300}" GE_DEMO_COUNTDOWN="${COUNTDOWN_ENV-0}" \
    GE_DEMO_POLL=0.1 /bin/bash "$SCRIPT_SRC" "$@" 2>&1)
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

new_case "play --story maps to the story with free play after it"
run_ep play hub-browser --story
expect_rc 0
expect_call 'npm run demo -w quarto-hub-vscode -- --preset hub-browser --root '"$T"'/home/state/hub-browser --display 1920x1200 --play$'
expect_no_call '--story'
expect_no_call '--exit'
expect_no_call '--fast'

new_case "play --story keeps other forwarded options in order"
run_ep play hub-vscode-host --story --pace key
expect_rc 0
expect_call '--display 1920x1200 --play --pace key$'

new_case "play --story --fast is rejected before anything starts"
run_ep play hub-browser --story --fast
expect_rc 2
expect_out '--story and --fast'
expect_no_call '^Xvfb'
expect_no_call '^npm'

new_case "play --fast --story is rejected too"
run_ep play hub-browser --fast --story
expect_rc 2
expect_no_call '^Xvfb'

new_case "play without --story is unchanged"
run_ep play hub-browser --pace key
expect_rc 0
expect_call 'npm run demo -w quarto-hub-vscode -- --preset hub-browser --root '"$T"'/home/state/hub-browser --display 1920x1200 --pace key$'
expect_no_call '--play'

new_case "stories does not treat --story specially"
run_ep stories --story
expect_rc 0
expect_call 'demo:all .* --story$'

new_case "help mentions play --story and the handoff key"
run_ep --help
expect_out 'play <preset> .*--story|--story'
expect_out 'Ctrl-]'

new_case "play needs a preset"
run_ep play
expect_rc 2
expect_out 'play needs a preset'
expect_no_call '^Xvfb'

new_case "play rejects a path-like preset"
run_ep play ../x
expect_rc 2

new_case "shell runs zsh after the display is up"
stub_zsh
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

# ---- viewer (plan 5.4) ----

new_case "x11vnc shares the display on loopback only, with no password"
run_ep stories --fast
expect_rc 0
expect_call '^x11vnc -display :99 -rfbport 5900 -localhost -shared -forever -nopw'
expect_no_call '^x11vnc .*-listen'

new_case "websockify serves noVNC on 6080 toward x11vnc"
run_ep stories --fast
expect_call '^websockify .*--web /usr/share/novnc .*0\.0\.0\.0:6080 127\.0\.0\.1:5900'

new_case "NOVNC_PORT overrides the web port and the printed URL"
NOVNC_PORT=7000 run_ep stories --fast
expect_call '^websockify .*0\.0\.0\.0:7000 127\.0\.0\.1:5900'
expect_out 'http://127\.0\.0\.1:7000/vnc\.html\?autoconnect=true&resize=scale&reconnect=true'

new_case "the exact viewer URL is printed before the demo starts"
run_ep stories --fast
expect_out 'http://127\.0\.0\.1:6080/vnc\.html\?autoconnect=true&resize=scale&reconnect=true'
expect_out 'use Control, not Command'

new_case "the viewer URL is printed for play and shell too"
stub_zsh
run_ep shell
expect_out 'vnc\.html'

new_case "a paced stories run waits for a viewer, then counts down and starts"
touch "$T/pending"
( sleep 1; touch "$T/viewer" ) &
WAIT_ENV=1 COUNTDOWN_ENV=2 run_ep stories
wait
expect_rc 0
expect_out 'waiting for a viewer at http://127\.0\.0\.1:6080/vnc\.html'
expect_out 'starting in 2'
expect_out 'starting in 1'
expect_call '^ss -Htn state established'
expect_call 'sport = :5900'
expect_call '^npm run demo:all'

new_case "the wait ends the moment a viewer is already connected"
touch "$T/viewer"
WAIT_ENV=1 run_ep stories
expect_rc 0
expect_call '^npm run demo:all'

new_case "no viewer in time: the demo does not start, exit is non-zero"
WAIT_ENV=1 TIMEOUT_ENV=1 run_ep stories
expect_true "exit is non-zero (got $RC)" '[ "$RC" -ne 0 ]'
expect_out 'no viewer connected'
expect_no_call '^npm'

new_case "stories --fast does not wait"
WAIT_ENV=1 TIMEOUT_ENV=1 run_ep stories --fast
expect_rc 0
expect_call '^npm run demo:all'
expect_no_call '^ss '

new_case "play --story waits for a viewer, then counts down and starts"
touch "$T/pending"
( sleep 1; touch "$T/viewer" ) &
WAIT_ENV=1 COUNTDOWN_ENV=2 run_ep play hub-browser --story
wait
expect_rc 0
expect_out 'waiting for a viewer at http://127\.0\.0\.1:6080/vnc\.html'
expect_out 'starting in 2'
expect_call '^ss -Htn state established'
expect_call '^npm run demo -w quarto-hub-vscode .* --play$'

new_case "play --story with no viewer in time does not start"
WAIT_ENV=1 TIMEOUT_ENV=1 run_ep play hub-browser --story
expect_true "exit is non-zero (got $RC)" '[ "$RC" -ne 0 ]'
expect_out 'no viewer connected'
expect_no_call '^npm'

new_case "play --story with GE_DEMO_WAIT=0 does not wait"
WAIT_ENV=0 TIMEOUT_ENV=1 run_ep play hub-browser --story
expect_rc 0
expect_no_call '^ss '

new_case "play does not wait"
WAIT_ENV=1 TIMEOUT_ENV=1 run_ep play hub-browser
expect_rc 0
expect_no_call '^ss '

new_case "GE_DEMO_WAIT=0 does not wait"
WAIT_ENV=0 TIMEOUT_ENV=1 run_ep stories
expect_rc 0
expect_no_call '^ss '

new_case "the viewer processes stop with the demo"
run_ep stories --fast
sleep 0.3
expect_true "x11vnc stopped" '! kill -0 "$(cat "$T/x11vnc.pid")" 2>/dev/null'
expect_true "websockify stopped" '! kill -0 "$(cat "$T/websockify.pid")" 2>/dev/null'

# ---- environment and order ----

new_case "environment and start order"
run_ep stories --fast
expect_call 'env DISPLAY=:99 Q2_BINARY='"$T"'/home/bin/q2 SHELL=/bin/zsh'
order=$(grep -nE '^(Xvfb|openbox|x11vnc|websockify|npm) ' "$T/calls.log" | sed -E 's/^[0-9]+:([A-Za-z0-9]+) .*/\1/' | tr '\n' ' ')
# The stubs log from separate processes, so only the first line is ordered: Xvfb comes up before anything else starts.
case "$order" in
  "Xvfb "*) ok ;;
  *) bad "order was: $order" ;;
esac
for name in openbox x11vnc websockify npm; do expect_call "^$name "; done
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
OUT=$(PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/nonexistent" GE_DEMO_WAIT=0 GE_DEMO_XVFB_WAIT=5 /bin/bash "$SCRIPT_SRC" stories 2>&1)
RC=$?
expect_rc 0

new_case "Xvfb that never makes its socket stops with a message"
stub "$T/stubs" Xvfb 'echo "Xvfb $*" >>"'"$T"'/calls.log"; exec sleep 30'
OUT=$(PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/out" GE_DEMO_WAIT=0 GE_DEMO_XVFB_WAIT=1 /bin/bash "$SCRIPT_SRC" stories 2>&1)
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
    PATH="$T/stubs:$PATH" X11_SOCKET_DIR="$T/x11" GE_DEMO_HOME="$T/home" OUT_DIR="$T/out" GE_DEMO_XVFB_WAIT=5 GE_DEMO_WAIT=0 STUB_NPM=hang \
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
