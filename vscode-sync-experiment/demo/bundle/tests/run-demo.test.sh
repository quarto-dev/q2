#!/bin/bash
# Test harness for demo/bundle/run-demo.sh (plans 3.1 to 3.3 of the demo bundle epic).
#
# Plain bash, run on macOS (system bash 3.2). It runs the script as `/bin/bash run-demo.sh` against a fake bundle in a
# temporary directory, with a stub PATH (stub directory first), a temporary HOME and GE_DEMO_BREW_DIRS pointing at a stub
# directory. The seams are path overrides, not fake terminals. Not wired into CI or `cargo xtask verify` (macOS only);
# plan 4.3 runs it in its gate.
#
#   bash demo/bundle/tests/run-demo.test.sh

# shellcheck disable=SC2016  # the stub bodies are single-quoted on purpose: they expand when the stub runs
set -u
HERE=$(cd "$(dirname "$0")" && pwd -P)
SCRIPT_SRC=$(cd "$HERE/.." && pwd -P)/run-demo.sh
LAYOUT_TS=$(cd "$HERE/../.." && pwd -P)/src/layout.ts

PASS=0
FAIL=0
CASE=""
T=""
OUT=""
RC=0
ROOT=$(mktemp -d "${TMPDIR:-/tmp}/ge-run-demo-test.XXXXXX")
trap 'rm -rf "$ROOT"' EXIT

ok() { PASS=$((PASS + 1)); }
bad() {
  FAIL=$((FAIL + 1))
  echo "FAIL [$CASE] $1"
  if [ -n "$OUT" ]; then echo "---- output (rc=$RC) ----"; echo "$OUT"; echo "----"; fi
}
expect_rc() { if [ "$RC" = "$1" ]; then ok; else bad "expected exit $1, got $RC"; fi; }
expect_out() { if printf '%s\n' "$OUT" | grep -Eq -- "$1"; then ok; else bad "output lacks /$1/"; fi; }
expect_no_out() { if printf '%s\n' "$OUT" | grep -Eq -- "$1"; then bad "output has /$1/"; else ok; fi; }
expect_true() { if eval "$2"; then ok; else bad "$1"; fi; }

stub() { # stub <dir> <name> <body>
  printf '#!/bin/bash\n%s\n' "$3" >"$1/$2"
  chmod +x "$1/$2"
}

# A bundle that passes every check, with stubs for everything the script calls.
new_case() {
  CASE="$1"
  OUT=""
  RC=0
  T="$ROOT/$(echo "$1" | tr -c 'A-Za-z0-9\n' '_')"
  rm -rf "$T"
  mkdir -p "$T/stubs" "$T/brewdir" "$T/brewprefix/bin" "$T/home/.local/bin"
  : >"$T/calls.log"
  stub "$T/stubs" uname 'if [ "${1:-}" = -m ]; then echo "${STUB_ARCH:-arm64}"; else /usr/bin/uname "$@"; fi'
  stub "$T/stubs" sysctl 'if [ "${STUB_SYSCTL:-1}" = fail ]; then echo "sysctl: unknown oid '"'"'hw.optional.arm64'"'"'" >&2; exit 1; fi; echo "${STUB_SYSCTL:-1}"'
  stub "$T/stubs" git 'if [ "${STUB_GIT_FAIL:-0}" = 1 ]; then echo "xcode-select: error: no developer tools" >&2; exit 1; fi; echo "git version 2.39.5"'
  stub "$T/stubs" xcode-select 'echo /Library/Developer/CommandLineTools'
  stub "$T/stubs" node 'echo "v${STUB_NODE_VER:-24.1.0}"'
  stub "$T/stubs" R 'echo "R version 4.5.0 (2025-04-11)"'
  stub "$T/stubs" rv 'echo "rv 0.12.0"'
  stub "$T/stubs" uv 'echo "uv 0.7.2"'
  stub "$T/stubs" lsof 'exit 0'
  stub "$T/stubs" osascript 'if [ "${STUB_SCREENS:-}" = fail ]; then echo "osascript: no window server" >&2; exit 1; fi; echo "${STUB_SCREENS:-1 1440 900}"'
  # Install commands the check must never run: they log, so that the log can be asserted empty.
  for c in npm curl npx; do stub "$T/stubs" "$c" "echo \"$c \$*\" >>\"$T/calls.log\""; done
  stub "$T/brewdir" brew 'if [ "${1:-}" = --prefix ]; then echo "'"$T"'/brewprefix"; exit 0; fi; echo "brew $*" >>"'"$T"'/calls.log"'
  local b="$T/bundle"
  mkdir -p "$b/bin" "$b/repo/node_modules" "$b/repo/vscode-sync-experiment/.vscode-test"
  cp "$SCRIPT_SRC" "$b/run-demo.sh"
  printf '{"vscodeVersion":"1.101.2","nodeMajor":24,"arch":"arm64"}\n' >"$b/MANIFEST.json"
  printf '#!/bin/sh\nexit 0\n' >"$b/bin/q2"
  chmod +x "$b/bin/q2"
  printf '{"lockfileVersion":3}\n' >"$b/repo/package-lock.json"
  touch -t 202001010000 "$b/repo/package-lock.json"
  printf '{"lockfileVersion":3}\n' >"$b/repo/node_modules/.package-lock.json"
  local app="$b/repo/vscode-sync-experiment/.vscode-test/vscode-darwin-arm64-1.101.2/Visual Studio Code.app/Contents/MacOS"
  mkdir -p "$app"
  : >"$app/Electron"
  chmod +x "$app/Electron"
  mkdir -p "$b/browsers/chromium-1234/chrome-mac-arm64"
  : >"$b/browsers/chromium-1234/chrome-mac-arm64/Chromium"
  : >"$b/browsers/chromium-1234/INSTALLATION_COMPLETE"
}

# run_script <script args...>: runs the bundle's copy with a watchdog, so a script that waits for input cannot hang us.
run_script() {
  local out="$T/out.txt" pid wd
  (
    cd "$T/bundle" || exit 99
    env -i PATH="$T/stubs:/usr/bin:/bin:/usr/sbin:/sbin" HOME="$T/home" TMPDIR="${TMPDIR:-/tmp}" \
      GE_DEMO_BREW_DIRS="$T/brewdir" \
      ${STUB_ARCH:+STUB_ARCH="$STUB_ARCH"} ${STUB_SYSCTL:+STUB_SYSCTL="$STUB_SYSCTL"} \
      ${STUB_GIT_FAIL:+STUB_GIT_FAIL="$STUB_GIT_FAIL"} ${STUB_NODE_VER:+STUB_NODE_VER="$STUB_NODE_VER"} \
      ${STUB_SCREENS:+STUB_SCREENS="$STUB_SCREENS"} \
      ${QUARTO_HUB_E2E_VSCODE_VERSION:+QUARTO_HUB_E2E_VSCODE_VERSION="$QUARTO_HUB_E2E_VSCODE_VERSION"} \
      /bin/bash "$T/bundle/run-demo.sh" "$@" </dev/null
  ) >"$out" 2>&1 &
  pid=$!
  ( sleep 30; kill "$pid" 2>/dev/null ) &
  wd=$!
  wait "$pid"
  RC=$?
  kill "$wd" 2>/dev/null
  wait "$wd" 2>/dev/null
  OUT=$(cat "$out")
}

# Per-case knobs travel as exported variables; clear them between cases.
reset_knobs() { unset STUB_ARCH STUB_SYSCTL STUB_GIT_FAIL STUB_NODE_VER STUB_SCREENS QUARTO_HUB_E2E_VSCODE_VERSION; }

check_case() { # check_case <name> <expected rc> <fix-command regex or ''>; the caller has already broken the bundle
  run_script --check
  expect_rc "$2"
  if [ -n "$3" ]; then
    expect_out 'MISSING'
    expect_out "$3"
  fi
}

# ---- static checks on the script ----
CASE="static"
OUT=""
expect_true "script exists" "[ -f '$SCRIPT_SRC' ]"
expect_true "shebang is #!/bin/bash" "[ \"\$(head -n 1 '$SCRIPT_SRC')\" = '#!/bin/bash' ]"
expect_true "bash -n parses" "/bin/bash -n '$SCRIPT_SRC'"
expect_true "no bash 4 construct" "! grep -nE 'declare -A|mapfile|readarray|\\$\\{[A-Za-z_0-9]+(,,|\\^\\^)\\}|&>>|read -t [0-9]*\\.[0-9]' '$SCRIPT_SRC'"
expect_true "set -euo pipefail" "grep -q '^set -euo pipefail' '$SCRIPT_SRC'"
LAYOUT_FLOOR=$(sed -n 's/.*export const MIN_DISPLAY = { width: \([0-9]*\), height: \([0-9]*\) }.*/\1 \2/p' "$LAYOUT_TS")
SCRIPT_FLOOR="$(sed -n 's/^MIN_DISPLAY_WIDTH=\([0-9]*\)$/\1/p' "$SCRIPT_SRC") $(sed -n 's/^MIN_DISPLAY_HEIGHT=\([0-9]*\)$/\1/p' "$SCRIPT_SRC")"
expect_true "layout.ts MIN_DISPLAY is readable ($LAYOUT_FLOOR)" "[ -n '$LAYOUT_FLOOR' ]"
expect_true "script floor ($SCRIPT_FLOOR) equals MIN_DISPLAY ($LAYOUT_FLOOR)" "[ '$SCRIPT_FLOOR' = '$LAYOUT_FLOOR' ]"

# ---- the happy path and the grammar ----
reset_knobs
new_case "everything present"
run_script --check
expect_rc 0
expect_no_out 'MISSING'
expect_no_out 'warn'
expect_out 'ok.*Homebrew|Homebrew.*ok'

new_case "check runs no install command"
run_script --check
expect_true "calls.log is empty" "[ ! -s '$T/calls.log' ]"

new_case "unknown flag"
run_script --frobnicate
expect_rc 2
expect_out 'unknown|Unknown'

new_case "help"
run_script --help
expect_rc 0
expect_out '--check'
expect_out '--bootstrap'

new_case "default action not implemented"
run_script
expect_rc 2
expect_out 'not implemented'

# ---- one prerequisite missing at a time ----
new_case "homebrew missing"
rm "$T/brewdir/brew"
check_case "" 1 'install\.sh'

new_case "command line tools missing"
export STUB_GIT_FAIL=1
check_case "" 1 'xcode-select --install'
reset_knobs

new_case "node missing"
rm "$T/stubs/node"
check_case "" 1 'brew install node@24'

new_case "node wrong major"
export STUB_NODE_VER=22.3.0
check_case "" 1 'brew install node@24'
reset_knobs

new_case "node from the versioned keg"
rm "$T/stubs/node"
stub "$T/brewprefix/bin" node 'echo v24.2.0'
run_script --check
expect_rc 0
expect_no_out 'MISSING'

new_case "R missing"
rm "$T/stubs/R"
check_case "" 1 'brew install r'

new_case "rv missing"
rm "$T/stubs/rv"
check_case "" 1 'rv-docs/install\.sh'

new_case "rv found in HOME/.local/bin"
mv "$T/stubs/rv" "$T/home/.local/bin/rv"
run_script --check
expect_rc 0

new_case "uv missing"
rm "$T/stubs/uv"
check_case "" 1 'brew install uv'

new_case "q2 missing"
rm "$T/bundle/bin/q2"
check_case "" 1 'bin/q2'

new_case "q2 not executable"
chmod -x "$T/bundle/bin/q2"
check_case "" 1 'chmod \+x'

new_case "q2 quarantined"
xattr -w com.apple.quarantine '0081;00000000;Safari;' "$T/bundle/bin/q2"
check_case "" 1 'xattr -dr com\.apple\.quarantine'

new_case "node_modules missing"
rm -rf "$T/bundle/repo/node_modules"
check_case "" 1 '--bootstrap'

new_case "node_modules partial (hidden lockfile older than package-lock.json)"
touch -t 199901010000 "$T/bundle/repo/node_modules/.package-lock.json"
check_case "" 1 '--bootstrap'

new_case "node_modules partial (no hidden lockfile)"
rm "$T/bundle/repo/node_modules/.package-lock.json"
check_case "" 1 '--bootstrap'

new_case "vscode cache missing"
rm -rf "$T/bundle/repo/vscode-sync-experiment/.vscode-test"
check_case "" 1 '--bootstrap'

new_case "vscode cache without the executable"
rm "$T/bundle/repo/vscode-sync-experiment/.vscode-test/vscode-darwin-arm64-1.101.2/Visual Studio Code.app/Contents/MacOS/Electron"
check_case "" 1 '--bootstrap'

new_case "vscode cache for another version"
export QUARTO_HUB_E2E_VSCODE_VERSION=9.9.9
check_case "" 1 '--bootstrap'
reset_knobs

new_case "chromium missing"
rm -rf "$T/bundle/browsers"
check_case "" 1 '--bootstrap'

new_case "chromium without INSTALLATION_COMPLETE"
rm "$T/bundle/browsers/chromium-1234/INSTALLATION_COMPLETE"
check_case "" 1 '--bootstrap'

new_case "chromium without its app"
rm -rf "$T/bundle/browsers/chromium-1234/chrome-mac-arm64"
check_case "" 1 '--bootstrap'

# ---- display ----
new_case "small display warns"
export STUB_SCREENS="1 1280 720"
run_script --check
expect_rc 0
expect_out 'warn.*1280.*720'
expect_out '1440.*900'
expect_out '--screen'
reset_knobs

new_case "exact floor is quiet"
export STUB_SCREENS="2 1440 900"
run_script --check
expect_rc 0
expect_no_out 'warn'
reset_knobs

new_case "osascript failure is its own line"
export STUB_SCREENS=fail
run_script --check
expect_rc 0
expect_out 'osascript'
expect_no_out 'below'
reset_knobs

new_case "lsof missing"
rm "$T/stubs/lsof"
# /usr/sbin/lsof exists on a Mac, so the script must look it up on PATH; the test only needs the line to exist.
run_script --check
expect_out 'lsof'

# ---- architecture ----
new_case "intel mac is unsupported (sysctl prints 0)"
export STUB_ARCH=x86_64 STUB_SYSCTL=0
run_script --check
expect_rc 1
expect_out 'Intel|unsupported|not supported'
reset_knobs

new_case "intel mac is unsupported (sysctl key missing)"
export STUB_ARCH=x86_64 STUB_SYSCTL=fail
run_script --check
expect_rc 1
expect_out 'Intel|unsupported|not supported'
reset_knobs

new_case "terminal under Rosetta on Apple Silicon is fine"
export STUB_ARCH=x86_64 STUB_SYSCTL=1
run_script --check
expect_rc 0
expect_no_out 'Intel|unsupported|not supported'
reset_knobs

echo
echo "run-demo.test.sh: $PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
