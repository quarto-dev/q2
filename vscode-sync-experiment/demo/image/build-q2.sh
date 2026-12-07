#!/bin/bash
# Build a release q2 (with the hub-client editor embed) for linux-arm64 or linux-x64 inside a builder container
# (plan 5.1 of the demo bundle epic; --arch is plan 6.3). Output: target/linux-<arch>/q2 and
# target/linux-<arch>/q2.build-info.json.
#
# Usage: demo/image/build-q2.sh [--arch arm64|x64] [--help]
#
# Environment: DOCKER_HOST and DOCKER_CONFIG are passed through to docker (on a Mac with colima, set DOCKER_HOST to
# the colima socket).
set -euo pipefail

USAGE_TEXT='Usage: build-q2.sh [--arch arm64|x64] [--help]

Builds a release q2 for linux-arm64 or linux-x64 in a builder container and copies it to target/linux-<arch>/q2, with
target/linux-<arch>/q2.build-info.json beside it. --arch defaults to the architecture of the machine that runs this
script. The Docker server must be that architecture, natively (arm64 is aarch64, x64 is x86_64), with at least 6 CPUs
and 10 GiB of memory. The source is mounted read-only; the cargo registry and the target directories are named volumes,
so a rebuild is incremental.'

ARCH_FLAG=""
while [ $# -gt 0 ]; do
  case "$1" in
    --help | -h)
      echo "$USAGE_TEXT"
      exit 0
      ;;
    --arch)
      [ $# -ge 2 ] || { echo "error: --arch needs a value: arm64 or x64" >&2; exit 2; }
      ARCH_FLAG="$2"
      shift 2
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      echo "$USAGE_TEXT" >&2
      exit 2
      ;;
  esac
done

if [ -z "$ARCH_FLAG" ]; then
  # The default is the host that runs the script. macOS prints arm64, Linux aarch64.
  case "$(uname -m)" in
    arm64 | aarch64) ARCH_FLAG=arm64 ;;
    x86_64 | amd64) ARCH_FLAG=x64 ;;
    *)
      echo "error: cannot pick an architecture for host $(uname -m); pass --arch arm64 or --arch x64" >&2
      exit 2
      ;;
  esac
fi
case "$ARCH_FLAG" in
  arm64) WANT=aarch64 DIR=linux-arm64 ;;
  x64) WANT=x86_64 DIR=linux-x64 ;;
  *)
    echo "error: --arch must be arm64 or x64, not $ARCH_FLAG" >&2
    exit 2
    ;;
esac

HERE=$(cd "$(dirname "$0")" && pwd -P)
ROOT=$(git -C "$HERE" rev-parse --show-toplevel)
OUT="$ROOT/target/$DIR"
IMAGE=ge-demo-q2-builder

RESIZE='colima stop && colima start --cpu 6 --memory 12 --disk 80'
read -r NCPU MEM ARCH < <(docker info --format '{{.NCPU}} {{.MemTotal}} {{.Architecture}}')
if [ "$ARCH" != "$WANT" ]; then
  echo "error: --arch $ARCH_FLAG needs a Docker server of $WANT, but the server is $ARCH. This build must run natively:" >&2
  echo "emulation is far too slow for a Rust build. Use a $WANT machine or VM (macOS: colima's default VM is arm64;" >&2
  echo "Windows: Docker Engine in WSL2), or pass --arch for the server you have." >&2
  exit 1
fi
if [ "$NCPU" -lt 6 ] || [ "$MEM" -lt $((10 * 1024 * 1024 * 1024)) ]; then
  echo "error: the Docker VM has $NCPU CPUs and $((MEM / 1024 / 1024 / 1024)) GiB; the build needs at least 6 CPUs and 10 GiB. Resize it:" >&2
  echo "  $RESIZE" >&2
  echo "  (WSL2: set processors=6 and memory=12GB under [wsl2] in %UserProfile%\\.wslconfig, then run wsl --shutdown.)" >&2
  exit 1
fi

# Versions come from the repository, not from copies here.
RUST_CHANNEL=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' "$ROOT/rust-toolchain.toml" | head -n 1)
NODE_MAJOR=$(tr -d 'v \n' <"$ROOT/.nvmrc" 2>/dev/null | cut -d. -f1 || true)
WASM_BINDGEN_VERSION=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/[version = "]/, ""); print; exit }' \
  "$ROOT/crates/wasm-quarto-hub-client/Cargo.lock" 2>/dev/null || true)

docker build -t "$IMAGE" -f "$HERE/q2-builder.Dockerfile" \
  --build-arg "RUST_CHANNEL=${RUST_CHANNEL:-nightly}" \
  --build-arg "NODE_MAJOR=${NODE_MAJOR:-24}" \
  --build-arg "WASM_BINDGEN_VERSION=${WASM_BINDGEN_VERSION:-0}" \
  "$HERE"

mkdir -p "$OUT"
rm -f "$OUT/q2" "$OUT/rustc-version.txt"

# The build runs on a copy of the sources in a named volume (the build writes into the tree). target/ and the WASM
# crate's own target/ are separate named volumes, never bind mounts: virtiofs is slow for them. The build needs
# network, because hub-client's build scripts run npm install.
# Cargo jobs are capped: the WASM leg compiles tree-sitter's parser.c with clang, and six parallel jobs in a 12 GiB VM
# got clang OOM-killed (SIGKILL). GE_DEMO_CARGO_JOBS overrides the cap (default 2; 3 was OOM-killed once).
# shellcheck disable=SC2016  # the chain is a script for the container's shell
CHAIN='set -euo pipefail
export CARGO_BUILD_JOBS='"${GE_DEMO_CARGO_JOBS:-2}"'
rsync -a --delete \
  --exclude=/target --exclude=node_modules --exclude=/crates/wasm-quarto-hub-client/target \
  --exclude=/.git --exclude=/.worktrees --exclude=/external-sources \
  /src/ /work/
cd /work
npm ci
(cd hub-client && npm run build:wasm)
(cd trace-viewer && npm run build)
(cd q2-preview-spa && npm run build)
cargo xtask build-hub-client-embed
cargo build --release --bin q2 --features vendored-openssl
cp target/release/q2 /out/q2
rustc --version >/out/rustc-version.txt'

docker run --rm \
  -v "$ROOT:/src:ro" \
  -v ge-demo-q2-work:/work \
  -v ge-demo-q2-cargo:/usr/local/cargo/registry \
  -v ge-demo-q2-target:/work/target \
  -v ge-demo-q2-wasm-target:/work/crates/wasm-quarto-hub-client/target \
  -v "$OUT:/out" \
  "$IMAGE" bash -c "$CHAIN"

COMMIT=$(git -C "$ROOT" rev-parse HEAD)
if [ -n "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ]; then DIRTY=true; else DIRTY=false; fi
RUSTC=$(cat "$OUT/rustc-version.txt")
IMAGE_ID=$(docker image inspect --format '{{.Id}}' "$IMAGE")
rm -f "$OUT/rustc-version.txt"
cat >"$OUT/q2.build-info.json" <<JSON
{
  "commit": "$COMMIT",
  "dirty": $DIRTY,
  "rustc": "$RUSTC",
  "built": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "builderImage": "$IMAGE_ID"
}
JSON
echo "built $OUT/q2 ($COMMIT, dirty=$DIRTY)"
