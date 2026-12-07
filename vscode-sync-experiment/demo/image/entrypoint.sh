#!/bin/bash
# entrypoint.sh: start a virtual display and a window manager, then run the git-epochs demo inside the container
# (plan 5.3 of the demo bundle epic). Run the container with --init (it supplies PID 1) and --shm-size=2g.
#
# The child is started in the background and waited for, because a bash trap does not fire while a foreground child
# runs. The demo's launcher turns only SIGINT into teardown, so SIGTERM (docker stop) is forwarded as INT.
#
# Test seams: GE_DEMO_HOME (default /opt/ge-demo), X11_SOCKET_DIR (default /tmp/.X11-unix), OUT_DIR (default /out) and
# GE_DEMO_XVFB_WAIT (seconds to wait for the X socket, default 30).

set -u

HOME_DIR=${GE_DEMO_HOME:-/opt/ge-demo}
SOCKET_DIR=${X11_SOCKET_DIR:-/tmp/.X11-unix}
OUT_DIR=${OUT_DIR:-/out}
XVFB_WAIT=${GE_DEMO_XVFB_WAIT:-30}
DISPLAY_NUM=99
REPO_DIR="$HOME_DIR/repo"
STATE_DIR="$HOME_DIR/state"
SIZE=${DISPLAY_SIZE-1920x1200}

usage() {
  cat <<'USAGE'
Usage: docker run --rm --init --shm-size=2g [-v "$PWD/out:/out"] <image> <command> [options]

  stories [options]   Play the stories one after another (the default). Options: --fast, --presets a,b, --keep-going,
                      --dwell <ms>, --seed <n>. A leading option such as --fast is forwarded as if stories were typed.
  play <preset> [options]
                      Start one preset for free play instead of the scripted story. Presets: hub-browser,
                      hub-vscode-host, hub-vscode-clone, vscode-share. It holds until the container stops.
  shell               Start the display and the window manager, then a zsh shell.
  --help              Show this help.

Environment: DISPLAY_SIZE (WxH, both at least 800; default 1920x1200) sets the virtual display and is passed to the demo
as --display. If /out is a mounted directory, each state/*/logs is copied there when the demo ends.
USAGE
}

die() {
  echo "entrypoint.sh: $*" >&2
  exit 2
}

# The command is parsed before anything starts, so a typo costs no display.
CMD=stories
case "${1:-}" in
  --help | -h)
    usage
    exit 0
    ;;
  stories)
    shift
    ;;
  play)
    shift
    [ $# -gt 0 ] && [ "${1#-}" = "$1" ] || die "play needs a preset: play <preset> [options]"
    PRESET=$1
    shift
    case "$PRESET" in */* | .*) die "bad preset name: $PRESET" ;; esac
    CMD=play
    ;;
  shell)
    shift
    CMD=shell
    ;;
  -*) ;;
  "") ;;
  *) die "unknown command: $1 (see --help)" ;;
esac

if ! printf '%s' "$SIZE" | grep -Eq '^[0-9]+x[0-9]+$'; then
  die "DISPLAY_SIZE must look like 1920x1200 (got '$SIZE')"
fi
W=${SIZE%x*}
H=${SIZE#*x}
if [ "$W" -lt 800 ] || [ "$H" -lt 800 ]; then
  die "DISPLAY_SIZE must be at least 800x800 (got '$SIZE')"
fi

if [ -f "$HOME_DIR/MANIFEST.json" ]; then
  commit=$(sed -nE 's/.*"commit": *"([0-9a-f]+)".*/\1/p' "$HOME_DIR/MANIFEST.json" | head -n 1)
  echo "ge-demo image: commit ${commit:0:12}"
fi

XVFB_PID=""
OPENBOX_PID=""
CHILD_PID=""

copy_logs() {
  [ -d "$OUT_DIR" ] || return 0
  local d name
  for d in "$STATE_DIR"/*/; do
    [ -d "${d}logs" ] || continue
    name=$(basename "$d")
    mkdir -p "$OUT_DIR/$name"
    cp -R "${d}logs" "$OUT_DIR/$name/" 2>/dev/null || true
  done
}

cleanup() {
  [ -n "$OPENBOX_PID" ] && kill "$OPENBOX_PID" 2>/dev/null
  [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null
  return 0
}

Xvfb ":$DISPLAY_NUM" -screen 0 "${SIZE}x24" -ac -nolisten tcp &
XVFB_PID=$!
waited=0
while [ ! -e "$SOCKET_DIR/X$DISPLAY_NUM" ]; do
  if ! kill -0 "$XVFB_PID" 2>/dev/null || [ "$waited" -ge $((XVFB_WAIT * 10)) ]; then
    echo "entrypoint.sh: Xvfb did not come up (no $SOCKET_DIR/X$DISPLAY_NUM after ${XVFB_WAIT}s)" >&2
    cleanup
    exit 1
  fi
  sleep 0.1
  waited=$((waited + 1))
done
export DISPLAY=":$DISPLAY_NUM"
openbox &
OPENBOX_PID=$!

export Q2_BINARY="$HOME_DIR/bin/q2"
export SHELL=/bin/zsh
cd "$REPO_DIR" 2>/dev/null || cd "$HOME_DIR" || exit 1

# Job control: a background child of a non-interactive shell starts with SIGINT ignored, which would defeat the INT that
# on_term sends. With it, each child also gets its own process group, so a terminal Ctrl-C reaches only this script.
set -m

# shellcheck disable=SC2329  # invoked through the trap
on_term() {
  # Teardown happens in the launcher on SIGINT only.
  [ -n "$CHILD_PID" ] && kill -INT "$CHILD_PID" 2>/dev/null
}
trap on_term TERM INT

case "$CMD" in
  stories)
    npm run demo:all -w quarto-hub-vscode -- --root "$STATE_DIR" --display "$SIZE" "$@" &
    ;;
  play)
    npm run demo -w quarto-hub-vscode -- --preset "$PRESET" --root "$STATE_DIR/$PRESET" --display "$SIZE" "$@" &
    ;;
  shell)
    zsh &
    ;;
esac
CHILD_PID=$!
rc=0
wait "$CHILD_PID" || rc=$?
# The first wait returns early when a trap fired; this one collects the child once it has stopped.
wait "$CHILD_PID" 2>/dev/null || rc=$?
trap - TERM INT
set +m
copy_logs
cleanup
exit "$rc"
