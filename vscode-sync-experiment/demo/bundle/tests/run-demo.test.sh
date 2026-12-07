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
      ${HTTPS_PROXY:+HTTPS_PROXY="$HTTPS_PROXY"} ${HTTP_PROXY:+HTTP_PROXY="$HTTP_PROXY"} \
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
reset_knobs() { unset STUB_ARCH STUB_SYSCTL STUB_GIT_FAIL STUB_NODE_VER STUB_SCREENS QUARTO_HUB_E2E_VSCODE_VERSION HTTPS_PROXY HTTP_PROXY; }

# run_tty <answers> <script args...>: runs the script under a pseudo-terminal (`script`), so that `[ -t 0 ]` is true for
# real. <answers> is a printf format ('y\ny\n'; '\004' is Ctrl-D). The first answer is delayed by a second, because
# `script` loses input that arrives before the child has set up the terminal; a final delay keeps the feeder open until
# the script ends. The same watchdog as run_script guards against a surplus prompt.
run_tty() {
  local answers="$1" out="$T/out.txt" pid wd
  shift
  (
    cd "$T/bundle" || exit 99
    (
      sleep 1
      # shellcheck disable=SC2059  # the answers are a printf format on purpose (\n, \004)
      printf "$answers"
      sleep 2
    ) | env -i PATH="$T/stubs:/usr/bin:/bin:/usr/sbin:/sbin" HOME="$T/home" TMPDIR="${TMPDIR:-/tmp}" \
      GE_DEMO_BREW_DIRS="$T/brewdir" \
      ${STUB_SCREENS:+STUB_SCREENS="$STUB_SCREENS"} \
      ${QUARTO_HUB_E2E_VSCODE_VERSION:+QUARTO_HUB_E2E_VSCODE_VERSION="$QUARTO_HUB_E2E_VSCODE_VERSION"} \
      ${HTTPS_PROXY:+HTTPS_PROXY="$HTTPS_PROXY"} ${HTTP_PROXY:+HTTP_PROXY="$HTTP_PROXY"} \
      /usr/bin/script -q /dev/null /bin/bash "$T/bundle/run-demo.sh" "$@"
  ) >"$out" 2>&1 &
  pid=$!
  (
    sleep 60
    kill "$pid" 2>/dev/null
  ) &
  wd=$!
  wait "$pid"
  RC=$?
  kill "$wd" 2>/dev/null
  wait "$wd" 2>/dev/null
  OUT=$(tr -d '\r' <"$out")
}

# Stateful stubs for --bootstrap, one effect each, so that "a second run offers nothing" can pass. Every command logs
# its arguments to calls.log and the cache-relevant environment to env.log. Call after new_case.
bootstrap_stubs() {
  local envlog='printf "%s PW=%s UV=%s RV=%s HTTPS=%s HTTP=%s NODE=%s\n" "$(basename "$0")" "${PLAYWRIGHT_BROWSERS_PATH:-}" "${UV_CACHE_DIR:-}" "${RV_CACHE_DIR:-}" "${HTTPS_PROXY:-}" "${HTTP_PROXY:-}" "$(command -v node)" >>"'"$T"'/env.log"'
  : >"$T/env.log"
  rm -f "$T/stubs/node" "$T/stubs/uv" "$T/stubs/R" "$T/stubs/rv"
  rm -rf "$T/bundle/repo/node_modules" "$T/bundle/browsers" "$T/bundle/repo/vscode-sync-experiment/.vscode-test"
  # The node that `brew install node@24` creates: answers --version, and for the VS Code downloader creates the
  # Electron path that check_vscode accepts, for the version in QUARTO_HUB_E2E_VSCODE_VERSION.
  stub "$T" node-template 'case "${1:-}" in
  --version) echo v24.2.0 ;;
  *fetch-vscode.mjs)
    echo "node fetch-vscode.mjs" >>"'"$T"'/calls.log"
    echo "VSCODE=${QUARTO_HUB_E2E_VSCODE_VERSION:-}" >>"'"$T"'/env.log"
    d="'"$T"'/bundle/repo/vscode-sync-experiment/.vscode-test/vscode-darwin-arm64-${QUARTO_HUB_E2E_VSCODE_VERSION:-1.101.2}/Visual Studio Code.app/Contents/MacOS"
    mkdir -p "$d"; : >"$d/Electron"; chmod +x "$d/Electron"; echo "$d/Electron" ;;
esac'
  stub "$T/brewdir" brew 'if [ "${1:-}" = --prefix ]; then echo "'"$T"'/brewprefix"; exit 0; fi
echo "brew $*" >>"'"$T"'/calls.log"
'"$envlog"'
case "$*" in
  "install node@24") cp "'"$T"'/node-template" "'"$T"'/brewprefix/bin/node" ;;
  "install uv") printf "#!/bin/bash\necho uv 0.7.2\n" >"'"$T"'/stubs/uv"; chmod +x "'"$T"'/stubs/uv" ;;
  "install --cask r") printf "#!/bin/bash\necho R version 4.5.0\n" >"'"$T"'/stubs/R"; chmod +x "'"$T"'/stubs/R" ;;
esac'
  # The rv installer is piped to a shell; this one creates a fake rv in HOME/.local/bin.
  stub "$T/stubs" curl 'echo "curl $*" >>"'"$T"'/calls.log"
'"$envlog"'
echo "mkdir -p \"\$HOME/.local/bin\"; printf \"#!/bin/bash\\necho rv 0.12.0\\n\" >\"\$HOME/.local/bin/rv\"; chmod +x \"\$HOME/.local/bin/rv\""'
  stub "$T/stubs" npm 'echo "npm $*" >>"'"$T"'/calls.log"
'"$envlog"'
echo "$PWD" >"'"$T"'/npm.cwd"
mkdir -p node_modules && echo "{}" >node_modules/.package-lock.json'
  stub "$T/stubs" npx 'echo "npx $*" >>"'"$T"'/calls.log"
'"$envlog"'
d="$PLAYWRIGHT_BROWSERS_PATH/chromium-1234"
mkdir -p "$d/chrome-mac-arm64"; : >"$d/chrome-mac-arm64/Chromium"; : >"$d/INSTALLATION_COMPLETE"'
}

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

new_case "unknown flag after a script flag is an error"
run_script --check --frobnicate
expect_rc 2
expect_out 'unknown|Unknown'

new_case "help"
run_script --help
expect_rc 0
expect_out '--check'
expect_out '--bootstrap'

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

# ---- --bootstrap ----
FULL_CALLS='brew install node@24
brew install uv
brew install --cask r
curl -sSL https://a2-ha.invalid
npm ci --no-audit --no-fund
npx playwright install chromium
node fetch-vscode.mjs'
FULL_CALLS=$(printf '%s\n' "$FULL_CALLS" | sed 's|https://a2-ha.invalid|https://a2-ai.github.io/rv-docs/install.sh|')

new_case "bootstrap: n to every prompt"
bootstrap_stubs
run_tty 'n\nn\nn\nn\nn\nn\nn\n' --bootstrap
expect_rc 1
expect_true "no install command ran" "[ ! -s '$T/calls.log' ]"
expect_out '\[y/N\]'

new_case "bootstrap: y runs each documented command in order"
bootstrap_stubs
run_tty 'y\ny\ny\ny\ny\ny\ny\n' --bootstrap
expect_rc 0
expect_true "commands in order" "[ \"\$(cat '$T/calls.log')\" = \"\$FULL_CALLS\" ]"
expect_no_out 'MISSING'
expect_out 'brew install node@24'
expect_out 'administrator'
expect_out 'rv-docs/install\.sh'

new_case "bootstrap: --yes answers every prompt"
bootstrap_stubs
run_script --bootstrap --yes
expect_rc 0
expect_true "commands in order" "[ \"\$(cat '$T/calls.log')\" = \"\$FULL_CALLS\" ]"
expect_no_out '\[y/N\]'

new_case "bootstrap: end-of-file counts as no"
bootstrap_stubs
run_tty '\004' --bootstrap
expect_rc 1
expect_true "no install command ran" "[ ! -s '$T/calls.log' ]"

new_case "bootstrap: not a terminal refuses and falls back to --check"
bootstrap_stubs
run_script --bootstrap
expect_rc 2
expect_out '--check'
expect_out 'MISSING'
expect_true "no install command ran" "[ ! -s '$T/calls.log' ]"

new_case "bootstrap: missing Homebrew stops with instructions"
bootstrap_stubs
rm "$T/brewdir/brew"
run_script --bootstrap --yes
expect_rc 1
expect_out 'Homebrew'
expect_out 'install\.sh'
expect_true "nothing installed" "[ ! -s '$T/calls.log' ]"

new_case "bootstrap: nothing missing offers nothing"
run_tty '\004' --bootstrap
expect_rc 0
expect_no_out '\[y/N\]'
expect_out 'nothing to install|Nothing to install'

new_case "bootstrap: a second run offers nothing"
bootstrap_stubs
run_script --bootstrap --yes
expect_rc 0
: >"$T/calls.log"
run_tty '\004' --bootstrap
expect_rc 0
expect_no_out '\[y/N\]'
expect_true "no install command ran" "[ ! -s '$T/calls.log' ]"

new_case "bootstrap: keg-only node@24 is used by full path"
bootstrap_stubs
cp "$T/node-template" "$T/brewprefix/bin/node"
run_script --bootstrap --yes
expect_rc 0
expect_true "node was not reinstalled" "! grep -q 'node@24' '$T/calls.log'"
expect_true "npm saw the keg node" "grep -q '^npm .*NODE=$T/brewprefix/bin/node' '$T/env.log' || grep -q '^npm .*NODE=.*brewprefix/bin/node' '$T/env.log'"

new_case "bootstrap: caches live inside the bundle"
bootstrap_stubs
run_script --bootstrap --yes
BP=$(cd "$T/bundle" && pwd -P)
expect_true "chromium installed under bundle/browsers" "grep -q '^npx PW=$BP/browsers ' '$T/env.log'"
expect_true "UV_CACHE_DIR in bundle" "grep -q 'UV=$BP/cache/uv' '$T/env.log'"
expect_true "RV_CACHE_DIR in bundle" "grep -q 'RV=$BP/cache/rv' '$T/env.log'"
expect_true "npm ci ran in repo/" "[ \"\$(cat '$T/npm.cwd')\" = '$BP/repo' ]"

new_case "bootstrap: proxy variables reach every step"
bootstrap_stubs
export HTTPS_PROXY=http://proxy.invalid:3128 HTTP_PROXY=http://proxy.invalid:3128
run_script --bootstrap --yes
expect_true "every logged step saw the proxy" "[ \"\$(grep -c 'HTTPS=http://proxy.invalid:3128 HTTP=http://proxy.invalid:3128' '$T/env.log')\" -ge 6 ]"
expect_out 'HTTPS_PROXY'
reset_knobs

new_case "bootstrap: VS Code download uses the manifest version"
bootstrap_stubs
printf '{"vscodeVersion":"1.99.0","nodeMajor":24,"arch":"arm64"}\n' >"$T/bundle/MANIFEST.json"
run_script --bootstrap --yes
expect_rc 0
expect_true "downloader got 1.99.0" "grep -q '^VSCODE=1.99.0$' '$T/env.log'"

new_case "bootstrap: QUARTO_HUB_E2E_VSCODE_VERSION wins, as in --check"
bootstrap_stubs
export QUARTO_HUB_E2E_VSCODE_VERSION=9.9.9
run_script --bootstrap --yes
expect_rc 0
expect_true "downloader got 9.9.9" "grep -q '^VSCODE=9.9.9$' '$T/env.log'"
reset_knobs


# ---- the launcher (plan 3.3) ----
# Stubs for the demo child: npm logs its arguments and environment and writes an event log; caffeinate logs and then runs
# the command it wraps. $T/npm.rc is the exit status npm returns.
launch_stubs() {
  stub "$T/stubs" npm 'echo "npm $*" >>"'"$T"'/calls.log"
printf "Q2=%s PW=%s UV=%s RV=%s HTTPS=%s PATH1=%s CWD=%s LOCK=%s\n" "${Q2_BINARY:-}" "${PLAYWRIGHT_BROWSERS_PATH:-}" "${UV_CACHE_DIR:-}" "${RV_CACHE_DIR:-}" "${HTTPS_PROXY:-}" "${PATH%%:*}" "$PWD" "$([ -f "'"$T"'/bundle/state/.lock" ] && echo yes || echo no)" >>"'"$T"'/env.log"
mkdir -p "'"$T"'/bundle/state/hub-browser/logs"; echo "{}" >"'"$T"'/bundle/state/hub-browser/logs/events.jsonl"
echo "demo summary: 1 passed"
exit "$(cat "'"$T"'/npm.rc" 2>/dev/null || echo 0)"'
  stub "$T/stubs" caffeinate 'echo "caffeinate $*" >>"'"$T"'/calls.log"
shift
exec "$@"'
  : >"$T/env.log"
}

new_case "launch: no arguments runs every story from the bundle"
launch_stubs
run_script
BP=$(cd "$T/bundle" && pwd -P)
expect_rc 0
expect_true "npm ran demo:all with --root" "grep -qx 'npm run demo:all -w quarto-hub-vscode -- --root $BP/state' '$T/calls.log'"
expect_true "demo child runs under caffeinate -dimsu" "grep -qx 'caffeinate -dimsu npm run demo:all -w quarto-hub-vscode -- --root $BP/state' '$T/calls.log'"
expect_true "environment points into the bundle" "grep -q 'Q2=$BP/bin/q2 PW=$BP/browsers UV=$BP/cache/uv RV=$BP/cache/rv' '$T/env.log'"
expect_true "npm ran in the repo" "grep -q 'CWD=$BP/repo ' '$T/env.log'"
expect_no_out 'Homebrew'
expect_out 'demo summary: 1 passed'
expect_out 'state/hub-browser/logs/events.jsonl'
expect_true "lock was held during the run" "grep -q 'LOCK=yes' '$T/env.log'"
expect_true "lock is gone afterward" "[ ! -e '$T/bundle/state/.lock' ]"

new_case "launch: PATH leads with the keg-only node"
launch_stubs
rm "$T/stubs/node"
stub "$T/brewprefix/bin" node 'echo v24.2.0'
run_script
expect_rc 0
expect_true "PATH leads with NODE_BIN_DIR" "grep -q 'PATH1=$T/brewprefix/bin ' '$T/env.log'"

new_case "launch: stories forwards its options"
launch_stubs
run_script stories --fast --presets a,b
BP=$(cd "$T/bundle" && pwd -P)
expect_rc 0
expect_true "options forwarded after --root" "grep -qx 'npm run demo:all -w quarto-hub-vscode -- --root $BP/state --fast --presets a,b' '$T/calls.log'"

new_case "launch: a leading demo option is forwarded as if stories were typed"
launch_stubs
run_script --fast --presets a,b
BP=$(cd "$T/bundle" && pwd -P)
expect_rc 0
expect_true "options forwarded after --root" "grep -qx 'npm run demo:all -w quarto-hub-vscode -- --root $BP/state --fast --presets a,b' '$T/calls.log'"

new_case "launch: play runs one preset in the playground"
launch_stubs
run_script play hub-vscode-clone --seed 3
BP=$(cd "$T/bundle" && pwd -P)
expect_rc 0
expect_true "npm run demo without --play" "grep -qx 'npm run demo -w quarto-hub-vscode -- --preset hub-vscode-clone --root $BP/state/hub-vscode-clone --seed 3' '$T/calls.log'"
expect_true "no --play" "! grep -q -- '--play' '$T/calls.log'"

new_case "launch: play --story runs the story, then free play"
launch_stubs
run_script play hub-browser --story
BP=$(cd "$T/bundle" && pwd -P)
expect_rc 0
expect_true "story becomes --play, in front of the other options" "grep -qx 'npm run demo -w quarto-hub-vscode -- --preset hub-browser --root $BP/state/hub-browser --play' '$T/calls.log'"
expect_true "no --story, --exit or --fast" "! grep -qE -- '--(story|exit|fast)' '$T/calls.log'"

new_case "launch: play --story keeps the other options"
launch_stubs
run_script play hub-vscode-host --story --pace key --seed 3
BP=$(cd "$T/bundle" && pwd -P)
expect_rc 0
expect_true "options after --play" "grep -qx 'npm run demo -w quarto-hub-vscode -- --preset hub-vscode-host --root $BP/state/hub-vscode-host --play --pace key --seed 3' '$T/calls.log'"

new_case "launch: play --story --fast is rejected and starts nothing"
launch_stubs
run_script play hub-browser --story --fast
expect_rc 2
expect_out '--story and --fast'
expect_true "demo did not start" "! grep -q '^npm ' '$T/calls.log'"

new_case "launch: play --fast --story is rejected too"
launch_stubs
run_script play hub-browser --fast --story
expect_rc 2
expect_true "demo did not start" "! grep -q '^npm ' '$T/calls.log'"

new_case "launch: plain play with --fast is unchanged"
launch_stubs
run_script play hub-browser --fast
expect_rc 0
expect_true "--fast forwarded" "grep -q -- '--preset hub-browser .*--fast' '$T/calls.log'"

new_case "launch: stories does not treat --story specially"
launch_stubs
run_script stories --story
expect_rc 0
expect_true "forwarded as typed" "grep -q 'demo:all .*--story' '$T/calls.log'"

new_case "launch: play needs a preset"
launch_stubs
run_script play
expect_rc 2
expect_out 'preset'
expect_true "demo did not start" "! grep -q '^npm ' '$T/calls.log'"

new_case "launch: an unknown preset is passed through"
launch_stubs
run_script play nonsense
expect_rc 0
expect_true "preset forwarded" "grep -q -- '--preset nonsense' '$T/calls.log'"

new_case "launch: a failing check prints the bootstrap hint and does not start the demo"
launch_stubs
rm "$T/stubs/R"
run_script
expect_rc 1
expect_out 'MISSING'
expect_out '--bootstrap'
expect_true "demo did not start" "! grep -q '^npm ' '$T/calls.log'"
expect_true "no lock left" "[ ! -e '$T/bundle/state/.lock' ]"

new_case "launch: the demo's exit status is the script's"
launch_stubs
echo 7 >"$T/npm.rc"
run_script
expect_rc 7

new_case "launch: a lock naming a live pid refuses a second run"
launch_stubs
mkdir -p "$T/bundle/state"
sleep 60 &
LIVE=$!
echo "$LIVE" >"$T/bundle/state/.lock"
run_script
kill "$LIVE" 2>/dev/null
wait "$LIVE" 2>/dev/null
expect_rc 2
expect_out 'already running|lock'
expect_out "$LIVE"
expect_true "demo did not start" "! grep -q '^npm ' '$T/calls.log'"
expect_true "the other run's lock is untouched" "[ \"\$(cat '$T/bundle/state/.lock')\" = '$LIVE' ]"

new_case "launch: a lock naming a dead pid is replaced"
launch_stubs
mkdir -p "$T/bundle/state"
true &
DEAD=$!
wait "$DEAD" 2>/dev/null
echo "$DEAD" >"$T/bundle/state/.lock"
run_script
expect_rc 0
expect_true "demo ran" "grep -q '^npm run demo:all' '$T/calls.log'"
expect_true "lock removed on exit" "[ ! -e '$T/bundle/state/.lock' ]"

new_case "launch: HTTPS_PROXY reaches the child"
launch_stubs
export HTTPS_PROXY=http://proxy.invalid:3128
run_script
expect_rc 0
expect_true "child saw the proxy" "grep -q 'HTTPS=http://proxy.invalid:3128' '$T/env.log'"
reset_knobs

new_case "launch: --help prints the grammar and starts nothing"
launch_stubs
run_script --help
expect_rc 0
expect_out 'stories'
expect_out 'play <preset>'
expect_out 'play <preset> --story'
expect_out 'Ctrl-]'
expect_true "nothing ran" "[ ! -s '$T/calls.log' ]"

new_case "launch: SIGTERM reaches the demo child and removes the lock"
launch_stubs
cat >"$T/stubs/npm" <<EOF
#!/bin/bash
trap 'echo "got TERM" >>"$T/sig.log"; exit 143' TERM
echo started >>"$T/sig.log"
while :; do sleep 0.2; done
EOF
chmod +x "$T/stubs/npm"
: >"$T/sig.log"
(
  cd "$T/bundle" || exit 99
  exec env -i PATH="$T/stubs:/usr/bin:/bin:/usr/sbin:/sbin" HOME="$T/home" TMPDIR="${TMPDIR:-/tmp}" GE_DEMO_BREW_DIRS="$T/brewdir" \
    /bin/bash "$T/bundle/run-demo.sh" </dev/null
) >"$T/out.txt" 2>&1 &
SPID=$!
for _ in $(seq 1 50); do grep -q started "$T/sig.log" && break; sleep 0.2; done
kill -TERM "$SPID"
for _ in $(seq 1 50); do kill -0 "$SPID" 2>/dev/null || break; sleep 0.2; done
kill -0 "$SPID" 2>/dev/null && kill -KILL "$SPID" 2>/dev/null
wait "$SPID" 2>/dev/null
RC=$?
OUT=$(cat "$T/out.txt")
expect_true "child got TERM" "grep -q 'got TERM' '$T/sig.log'"
expect_true "lock removed" "[ ! -e '$T/bundle/state/.lock' ]"

new_case "cleanup: n kills nothing"
launch_stubs
stub "$T/stubs" pgrep 'printf "111 /x/bundle/bin/q2 preview\n222 Electron --user-data-dir=%s/chromium\n" "'"$T"'/bundle"'
stub "$T/stubs" kill 'echo "kill $*" >>"'"$T"'/kill.log"'
: >"$T/kill.log"
run_tty 'n\n' --cleanup
expect_out '111'
expect_out '222'
expect_true "nothing killed" "[ ! -s '$T/kill.log' ]"

new_case "cleanup: y kills both"
launch_stubs
stub "$T/stubs" pgrep 'printf "111 /x/bundle/bin/q2 preview\n222 Electron --user-data-dir=%s/chromium\n" "'"$T"'/bundle"'
stub "$T/stubs" kill 'echo "kill $*" >>"'"$T"'/kill.log"'
: >"$T/kill.log"
run_tty 'y\n' --cleanup
expect_rc 0
expect_true "both pids killed" "grep -q '111' '$T/kill.log' && grep -q '222' '$T/kill.log'"

new_case "cleanup: nothing orphaned"
launch_stubs
stub "$T/stubs" pgrep 'exit 1'
run_tty '\004' --cleanup
expect_rc 0
expect_out 'No orphaned|no orphaned|Nothing'


echo
echo "run-demo.test.sh: $PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
