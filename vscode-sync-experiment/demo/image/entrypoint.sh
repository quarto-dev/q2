#!/bin/bash
# entrypoint.sh: start a virtual display and a window manager, then run the git-epochs demo inside the container
# (plan 5.3 of the demo bundle epic). Run the container with --init (it supplies PID 1) and --shm-size=2g.
#
# The child is started in the background and waited for, because a bash trap does not fire while a foreground child
# runs. The demo's launcher turns only SIGINT into teardown, so SIGTERM (docker stop) is forwarded as INT.
#
# Test seams: GE_DEMO_HOME (default /opt/ge-demo), X11_SOCKET_DIR (default /tmp/.X11-unix), OUT_DIR (default /out) and
# GE_DEMO_XVFB_WAIT (seconds to wait for the X socket, default 30), and for the viewer (plan 5.4) NOVNC_PORT (default 6080),
# VNC_PORT (default 5900), NOVNC_WEB (default /usr/share/novnc), GE_DEMO_WAIT (0 skips the wait for a viewer),
# GE_DEMO_VIEWER_TIMEOUT (seconds, default 300), GE_DEMO_COUNTDOWN (seconds, default 5) and GE_DEMO_POLL (default 1).

set -u

HOME_DIR=${GE_DEMO_HOME:-/opt/ge-demo}
SOCKET_DIR=${X11_SOCKET_DIR:-/tmp/.X11-unix}
OUT_DIR=${OUT_DIR:-/out}
XVFB_WAIT=${GE_DEMO_XVFB_WAIT:-30}
DISPLAY_NUM=99
REPO_DIR="$HOME_DIR/repo"
STATE_DIR="$HOME_DIR/state"
SIZE=${DISPLAY_SIZE-1920x1200}
NOVNC_PORT=${NOVNC_PORT:-6080}
VNC_PORT=${VNC_PORT:-5900}
NOVNC_WEB=${NOVNC_WEB:-/usr/share/novnc}
WAIT_FOR_VIEWER=${GE_DEMO_WAIT:-1}
VIEWER_TIMEOUT=${GE_DEMO_VIEWER_TIMEOUT:-300}
COUNTDOWN=${GE_DEMO_COUNTDOWN:-5}
POLL=${GE_DEMO_POLL:-1}
VIEWER_URL="http://127.0.0.1:$NOVNC_PORT/vnc.html?autoconnect=true&resize=scale&reconnect=true"

usage() {
  cat <<'USAGE'
Usage: docker run --rm --init --shm-size=2g [-v "$PWD/out:/out"] <image> <command> [options]

  stories [options]   Play the stories one after another (the default). Options: --fast, --presets a,b, --keep-going,
                      --dwell <ms>, --seed <n>. A leading option such as --fast is forwarded as if stories were typed.
  play <preset> [options]
                      Start one preset for free play instead of the scripted story. Presets: hub-browser,
                      hub-vscode-host, hub-vscode-clone, vscode-share. It holds until the container stops.
  play <preset> --story [options]
                      Play the preset's story first, then keep the windows for free play. Click the host terminal, then press
                      Ctrl-] to leave the story early and keep the windows as they are. --story cannot be combined
                      with --fast. Other options (--pace key, --dwell <ms>, --seed <n>) are forwarded.
  shell               Start the display and the window manager, then a zsh shell.
  --help              Show this help.

Open the printed viewer address in a browser to watch and use the desktop. Publish the viewer port to localhost only:
  docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 <image> ...
The desktop is Linux: press Control, not Command, for copy, paste and the editors' shortcuts. A paced stories run, and play --story,
wait up to 300 seconds for a viewer; --fast and GE_DEMO_WAIT=0 do not wait.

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
STORY=0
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
    # --story is the friendlier spelling of the launcher's --play (the story, then free play): take it out of the
    # arguments and put --play in front of the rest. --fast ends the run after the story, so there is nothing to hold.
    has_fast=0
    rest=()
    for a in "$@"; do
      case "$a" in
        --story) STORY=1 ;;
        *)
          [ "$a" = --fast ] && has_fast=1
          rest+=("$a")
          ;;
      esac
    done
    if [ "$STORY" = 1 ]; then
      [ "$has_fast" = 0 ] || die "--story and --fast cannot be combined: --fast ends the run after the story, so there is no free play to hand over to"
      set -- --play ${rest[@]+"${rest[@]}"}
    fi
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
X11VNC_PID=""
WEBSOCKIFY_PID=""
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
  [ -n "$WEBSOCKIFY_PID" ] && kill "$WEBSOCKIFY_PID" 2>/dev/null
  [ -n "$X11VNC_PID" ] && kill "$X11VNC_PID" 2>/dev/null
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

# The viewer (plan 5.4): x11vnc shares the X screen on the container's loopback only (-localhost), with no password; the
# desktop has a terminal, so the port must never leave localhost: publish it as -p 127.0.0.1:6080:6080. websockify serves
# noVNC's web client on all container interfaces (the host's publish rule decides who can reach it) and relays to x11vnc.
x11vnc -display ":$DISPLAY_NUM" -rfbport "$VNC_PORT" -localhost -shared -forever -nopw -quiet &
X11VNC_PID=$!
websockify --web "$NOVNC_WEB" "0.0.0.0:$NOVNC_PORT" "127.0.0.1:$VNC_PORT" >/dev/null 2>&1 &
WEBSOCKIFY_PID=$!
echo "viewer: $VIEWER_URL"
echo "        (the desktop is Linux: use Control, not Command, for copy, paste and shortcuts)"

# A paced story run (stories, or play --story) that starts before anyone watches is missed, so wait for a connection on the VNC port. websockify
# connects to x11vnc only when a browser's WebSocket opens, so an HTTP request for vnc.html does not count.
paced=0
if { [ "$CMD" = stories ] || [ "$STORY" = 1 ]; } && [ "$WAIT_FOR_VIEWER" != 0 ]; then
  paced=1
  for a in "$@"; do [ "$a" = --fast ] && paced=0; done
fi
if [ "$paced" = 1 ]; then
  echo "waiting for a viewer at $VIEWER_URL ..."
  waited=0
  limit=$((VIEWER_TIMEOUT * 10))
  until [ -n "$(ss -Htn state established "( sport = :$VNC_PORT )" 2>/dev/null)" ]; do
    if [ "$waited" -ge "$limit" ]; then
      echo "entrypoint.sh: no viewer connected within ${VIEWER_TIMEOUT}s; not starting the demo (use --fast or GE_DEMO_WAIT=0 to run without one)" >&2
      cleanup
      exit 1
    fi
    sleep "$POLL"
    # POLL may be fractional; count in tenths of a second.
    waited=$((waited + $(awk -v p="$POLL" 'BEGIN { printf "%d", p * 10 + 0.5 }')))
  done
  n=$COUNTDOWN
  while [ "$n" -gt 0 ]; do
    echo "viewer connected; starting in $n ..."
    sleep 1
    n=$((n - 1))
  done
fi

export Q2_BINARY="$HOME_DIR/bin/q2"
export SHELL=/bin/zsh
cd "$REPO_DIR" 2>/dev/null || cd "$HOME_DIR" || exit 1

# Job control: a background child of a non-interactive shell starts with SIGINT ignored, which would defeat the INT that
# on_term sends. With it, each child also gets its own process group, so a terminal Ctrl-C reaches only this script.
set -m

# shellcheck disable=SC2329  # invoked through the trap
on_term() {
  # Teardown happens in the launcher on SIGINT only. Signal the child's whole process group (set -m made it the group
  # leader), as a terminal Ctrl-C does: npm and sh -c forward a signal to their direct child only, so INT sent to npm
  # alone never reached the launcher (docker stop took the full 10 s and exited 137).
  [ -n "$CHILD_PID" ] && { kill -INT -- "-$CHILD_PID" 2>/dev/null || kill -INT "$CHILD_PID" 2>/dev/null; }
}
trap on_term TERM INT

rc=0
case "$CMD" in
  stories)
    npm run demo:all -w quarto-hub-vscode -- --root "$STATE_DIR" --display "$SIZE" "$@" &
    CHILD_PID=$!
    ;;
  play)
    npm run demo -w quarto-hub-vscode -- --preset "$PRESET" --root "$STATE_DIR/$PRESET" --display "$SIZE" "$@" &
    CHILD_PID=$!
    ;;
  shell)
    # In the foreground: a background shell on a terminal is stopped by SIGTTIN/SIGTTOU (exit 149 or 150) under set -m.
    zsh || rc=$?
    ;;
esac
if [ -n "$CHILD_PID" ]; then
  wait "$CHILD_PID" || rc=$?
  # The first wait returns early when a trap fired; this one collects the child once it has stopped.
  wait "$CHILD_PID" 2>/dev/null || rc=$?
fi
trap - TERM INT
set +m
copy_logs
cleanup
exit "$rc"
