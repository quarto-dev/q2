#!/bin/bash
# Test harness for demo/image/build-q2.sh (plan 5.1 of the demo bundle epic).
#
# Plain bash, runs under macOS's system bash 3.2 (no mapfile, no associative arrays). It runs the script against a
# real temporary git repository (so the dirty flag is real) with a stub `docker` first on PATH that logs its calls and
# reports a VM shape from STUB_NCPU / STUB_MEM / STUB_ARCH. The real build is checked end to end by plan 5.1's gate.
#
#   bash demo/image/tests/build-q2.test.sh

# shellcheck disable=SC2016,SC2034  # SC2016: the stub bodies are single-quoted on purpose, they expand when the stub runs.
# SC2034: INFO and COMMIT are read inside the eval'd strings of expect_true, which shellcheck cannot see.
set -u
HERE=$(cd "$(dirname "$0")" && pwd -P)
IMAGE_DIR=$(cd "$HERE/.." && pwd -P)

PASS=0
FAIL=0
CASE=""
T=""
OUT=""
RC=0
ROOT=$(mktemp -d "${TMPDIR:-/tmp}/ge-build-q2-test.XXXXXX")
trap 'rm -rf "$ROOT"' EXIT

ok() { PASS=$((PASS + 1)); }
bad() {
  FAIL=$((FAIL + 1))
  echo "FAIL [$CASE] $1"
  if [ -n "$OUT" ]; then echo "---- output (rc=$RC) ----"; echo "$OUT"; echo "----"; fi
}
expect_rc() { if [ "$RC" = "$1" ]; then ok; else bad "expected exit $1, got $RC"; fi; }
expect_out() { if printf '%s\n' "$OUT" | grep -Eq -- "$1"; then ok; else bad "output lacks /$1/"; fi; }
expect_true() { if eval "$2"; then ok; else bad "$1"; fi; }
calls_have() { grep -Eq -- "$1" "$T/calls.log"; }

stub() { # stub <dir> <name> <body>
  printf '#!/bin/bash\n%s\n' "$3" >"$1/$2"
  chmod +x "$1/$2"
}

# A git repository holding the script under test at vscode-sync-experiment/demo/image/, plus a stub docker.
new_case() {
  CASE="$1"
  OUT=""
  RC=0
  T="$ROOT/$(echo "$1" | tr -c 'A-Za-z0-9\n' '_')"
  rm -rf "$T"
  mkdir -p "$T/stubs" "$T/repo/vscode-sync-experiment/demo/image"
  : >"$T/calls.log"
  cp "$IMAGE_DIR/build-q2.sh" "$T/repo/vscode-sync-experiment/demo/image/build-q2.sh" 2>/dev/null
  cp "$IMAGE_DIR/q2-builder.Dockerfile" "$T/repo/vscode-sync-experiment/demo/image/" 2>/dev/null
  printf 'nightly\n' >"$T/repo/rust-toolchain.toml"
  (
    cd "$T/repo" || exit 99
    git init -q
    git config user.email t@example.com
    git config user.name t
    git add -A
    git commit -q -m init --allow-empty
  )
  # docker: `info` reports the VM; `build` and `image inspect` are logged; `run` creates the copy-out file in the
  # directory bind-mounted at /out, as the real build would.
  stub "$T/stubs" docker '
echo "docker $*" >>"'"$T"'/calls.log"
case "${1:-}" in
  info) echo "${STUB_NCPU:-6} ${STUB_MEM:-12514783232} ${STUB_ARCH:-aarch64}" ;;
  image) echo "sha256:feedbeef" ;;
  run)
    out=""
    prev=""
    for a in "$@"; do
      case "$prev:$a" in -v:*:/out) out="${a%%:/out}" ;; esac
      prev="$a"
    done
    if [ -n "$out" ]; then
      printf "ELF" >"$out/q2"
      printf "rustc 1.99.0-nightly (stub)\n" >"$out/rustc-version.txt"
    fi
    ;;
esac
exit 0'
  # uname: the host the script runs on (the default for --arch). macOS prints arm64, Linux aarch64.
  stub "$T/stubs" uname 'echo "${STUB_HOST:-arm64}"'
}

run_script() { # run_script [args...]
  RC=0
  OUT=$(cd "$T/repo" && PATH="$T/stubs:$PATH" /bin/bash vscode-sync-experiment/demo/image/build-q2.sh "$@" 2>&1) || RC=$?
}

# (e) --help
new_case "help"
run_script --help
expect_rc 0
expect_out 'Usage'
expect_true "no docker call" '! calls_have "docker"'

# (a) VM too small: CPUs, then memory
new_case "too few cpus"
STUB_NCPU=2 run_script
expect_rc 1
expect_out 'colima stop && colima start --cpu 6 --memory 12 --disk 80'
expect_true "no build ran" '! calls_have "docker (build|run)"'

new_case "too little memory"
STUB_MEM=2147483648 run_script
expect_rc 1
expect_out 'colima start --cpu 6 --memory 12 --disk 80'

new_case "memory floor is 10 GiB, not 12"
STUB_MEM=12514783232 run_script
expect_true "an 11.7 GiB VM passes" '[ "$RC" = 0 ]'

# (b) not arm64
new_case "x86 server"
STUB_ARCH=x86_64 run_script
expect_rc 1
expect_out 'arm64|aarch64'
expect_out 'emulat|native'
expect_true "no build ran" '! calls_have "docker (build|run)"'

# (c) mounts
new_case "mounts"
run_script
expect_rc 0
expect_true "source mounted read-only" 'calls_have "docker run .*-v [^ ]+:/src:ro"'
expect_true "target is a named volume" 'calls_have "ge-demo-q2-target:"'
expect_true "cargo registry is a named volume" 'calls_have "ge-demo-q2-cargo:"'
expect_true "wasm target is a named volume" 'calls_have "ge-demo-q2-wasm-target:.*/crates/wasm-quarto-hub-client/target"'
expect_true "no bind-mounted target/" '! calls_have "-v [^ ]*/target:"'

# (d) build info
new_case "build info clean"
run_script
expect_rc 0
INFO="$T/repo/target/linux-arm64/q2.build-info.json"
expect_true "binary copied out" '[ -f "$T/repo/target/linux-arm64/q2" ]'
expect_true "build info written" '[ -f "$INFO" ]'
COMMIT=$(git -C "$T/repo" rev-parse HEAD)
expect_true "build info has the commit" 'grep -q "\"commit\": \"$COMMIT\"" "$INFO"'
expect_true "clean tree is not dirty" 'grep -q "\"dirty\": false" "$INFO"'
expect_true "build info has rustc" 'grep -q "rustc 1.99.0-nightly" "$INFO"'
expect_true "build info has the image id" 'grep -q "sha256:feedbeef" "$INFO"'
expect_true "build info has a build time" 'grep -q "\"built\": \"[0-9T:Z-]*\"" "$INFO"'

new_case "build info dirty"
echo change >"$T/repo/rust-toolchain.toml"
run_script
expect_rc 0
expect_true "modified tracked file is dirty" 'grep -q "\"dirty\": true" "$T/repo/target/linux-arm64/q2.build-info.json"'

# ---- plan 6.3: --arch ----

new_case "help names the flag"
run_script --help
expect_rc 0
expect_out '--arch'
expect_out 'x64'

new_case "x64 on an x86_64 server"
STUB_ARCH=x86_64 run_script --arch x64
expect_rc 0
expect_true "binary copied to target/linux-x64" '[ -f "$T/repo/target/linux-x64/q2" ]'
expect_true "build info beside it" '[ -f "$T/repo/target/linux-x64/q2.build-info.json" ]'
expect_true "nothing written under linux-arm64" '[ ! -e "$T/repo/target/linux-arm64" ]'
expect_true "the build ran" 'calls_have "docker build"'
expect_true "the builder ran" 'calls_have "docker run"'
COMMIT=$(git -C "$T/repo" rev-parse HEAD)
expect_true "x64 build info has the commit" 'grep -q "\"commit\": \"$COMMIT\"" "$T/repo/target/linux-x64/q2.build-info.json"'

new_case "x64 on an arm64 server is a mismatch naming both"
STUB_ARCH=aarch64 run_script --arch x64
expect_rc 1
expect_out 'x86_64'
expect_out 'aarch64'
expect_out 'emulat|native'
expect_true "no build ran" '! calls_have "docker (build|run)"'

new_case "arm64 on an x86_64 server is a mismatch naming both"
STUB_ARCH=x86_64 run_script --arch arm64
expect_rc 1
expect_out 'x86_64'
expect_out 'aarch64'
expect_out 'emulat|native'
expect_true "no build ran" '! calls_have "docker (build|run)"'

new_case "explicit arm64 on an arm64 server still writes linux-arm64"
run_script --arch arm64
expect_rc 0
expect_true "binary copied to target/linux-arm64" '[ -f "$T/repo/target/linux-arm64/q2" ]'

new_case "the default is the host: an x86_64 host and server build x64"
STUB_HOST=x86_64 STUB_ARCH=x86_64 run_script
expect_rc 0
expect_true "binary copied to target/linux-x64" '[ -f "$T/repo/target/linux-x64/q2" ]'

new_case "the default is the host: a Linux arm64 host reports aarch64"
STUB_HOST=aarch64 run_script
expect_rc 0
expect_true "binary copied to target/linux-arm64" '[ -f "$T/repo/target/linux-arm64/q2" ]'

new_case "the default is the host: an x86_64 host with an arm64 server is a mismatch"
STUB_HOST=x86_64 STUB_ARCH=aarch64 run_script
expect_rc 1
expect_out 'x86_64'
expect_true "no build ran" '! calls_have "docker (build|run)"'

new_case "an unknown --arch value"
run_script --arch amd64
expect_rc 2
expect_out 'arm64'
expect_out 'x64'
expect_true "no docker call" '! calls_have "docker"'

new_case "a small VM gets the WSL2 hint as well as the colima one"
STUB_NCPU=2 STUB_ARCH=x86_64 run_script --arch x64
expect_rc 1
expect_out '\.wslconfig'
expect_out 'colima start --cpu 6 --memory 12 --disk 80'

echo "build-q2.test.sh: $PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
