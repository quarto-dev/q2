# The git-epochs demo image (plan 5.3 of the demo bundle epic): linux/arm64 or linux/amd64, every prerequisite baked in,
# so a container needs no package downloads. Build it with `cargo xtask build-ge-demo-image [--arch arm64|x64]`, which
# stages the build context (the same pruned tree as the macOS bundle, `bin/q2` and `MANIFEST.json`); do not run
# `docker build` on the repository.
#
# Every download that differs by architecture derives its name from `dpkg --print-architecture` (arm64 or amd64) inside
# its own RUN. It never uses TARGETARCH: the legacy builder does not set it (plan 5.3). The xtask tests lint this file.
#
#   docker run --rm --init --shm-size=2g -v "$PWD/out:/out" ge-demo:<commit> stories --fast
#
# Layers go from the ones that change rarely (apt, Node, uv, rv, the journal's R and Python packages) to the ones that
# change per commit (the staged tree, then q2), so a rebuild after a demo change repeats only the last few.
FROM ubuntu:24.04

# Links a GHCR package to the repository (its permissions and README).
LABEL org.opencontainers.image.source="https://github.com/quarto-dev/q2"

ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8

# Display and window manager (D18), the shell and tools the demo calls, the native build of node-pty (its install script
# compiles it when no prebuild fits), R with the rmarkdown the journal's rproject.toml does not list (5.2 note), iproute2 for 5.4's `ss`, and 5.4's viewer (x11vnc, noVNC, websockify; xterm for the smoke test), and the
# libraries of VS Code's Electron. Chromium's own libraries come from `playwright install-deps` below.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      xvfb xauth openbox x11vnc novnc websockify xterm \
      zsh lsof procps git curl ca-certificates iproute2 xz-utils \
      python3 make g++ \
      r-base-core r-cran-rmarkdown \
      libgtk-3-0t64 libnss3 libasound2t64 libxss1 libxkbfile1 libsecret-1-0 libgbm1 libxshmfence1 \
 && rm -rf /var/lib/apt/lists/*

# Node: the major pinned in .nvmrc, latest patch release, first on PATH (5.4's novnc pulls apt's Node 18 as /usr/bin/node).
COPY repo/.nvmrc /tmp/.nvmrc
RUN set -eu; \
    case "$(dpkg --print-architecture)" in \
      arm64) node_arch=arm64 ;; \
      amd64) node_arch=x64 ;; \
      *) echo "unsupported architecture: $(dpkg --print-architecture)" >&2; exit 1 ;; \
    esac; \
    major=$(tr -d 'v \n' </tmp/.nvmrc | cut -d. -f1); \
    base="https://nodejs.org/dist/latest-v${major}.x"; \
    file=$(curl -fsSL "$base/SHASUMS256.txt" | awk -v suffix="linux-${node_arch}.tar.xz" '$2 ~ suffix "$" { print $2 }'); \
    test -n "$file"; \
    curl -fsSL "$base/$file" | tar -xJ -C /opt; \
    mv "/opt/${file%.tar.xz}" /opt/node; \
    rm /tmp/.nvmrc
ENV PATH=/opt/node/bin:$PATH

# uv and rv, pinned (the versions the 5.2 spike ran).
RUN set -eu; \
    case "$(dpkg --print-architecture)" in \
      arm64) rv_arch=aarch64 ;; \
      amd64) rv_arch=x86_64 ;; \
      *) echo "unsupported architecture: $(dpkg --print-architecture)" >&2; exit 1 ;; \
    esac; \
    curl -LsSf https://astral.sh/uv/0.13.13/install.sh | UV_INSTALL_DIR=/usr/local/bin UV_NO_MODIFY_PATH=1 sh; \
    curl -fsSL "https://github.com/A2-ai/rv/releases/download/v0.23.3/rv-v0.23.3-${rv_arch}-unknown-linux-gnu.tar.gz" \
      | tar -xz -C /usr/local/bin

# The non-root user the demo runs as, and the directories it writes to.
RUN useradd --create-home --shell /bin/zsh demo \
 && mkdir -p /opt/ge-demo/state /opt/ge-demo/cache /opt/ge-demo/browsers /out \
 && chown -R demo:demo /opt/ge-demo /out
ENV SHELL=/bin/zsh \
    UV_CACHE_DIR=/opt/ge-demo/cache/uv \
    RV_CACHE_DIR=/opt/ge-demo/cache/rv \
    PLAYWRIGHT_BROWSERS_PATH=/opt/ge-demo/browsers \
    GE_DEMO_HOME=/opt/ge-demo

# The journal's packages, installed once into the caches from the lock files alone. The demo runs `rv sync` and
# `uv sync` again in every new state directory; with these caches that needs no download.
USER demo
RUN mkdir /tmp/warm
COPY --chown=demo:demo repo/vscode-sync-experiment/demo/journal/rproject.toml repo/vscode-sync-experiment/demo/journal/rv.lock /tmp/warm/
COPY --chown=demo:demo repo/vscode-sync-experiment/demo/journal/pyproject.toml repo/vscode-sync-experiment/demo/journal/uv.lock /tmp/warm/
RUN cd /tmp/warm && rv sync && uv sync && cd / && rm -rf /tmp/warm

# The staged tree. npm ci compiles node-pty (its install script falls back to node-gyp rebuild on Linux).
COPY --chown=demo:demo repo /opt/ge-demo/repo
WORKDIR /opt/ge-demo/repo
RUN npm_config_cache=/tmp/npm-cache npm ci --no-audit --no-fund && rm -rf /tmp/npm-cache
USER root
RUN npx playwright install-deps chromium && rm -rf /var/lib/apt/lists/*
USER demo
RUN npx playwright install chromium
# VS Code, through the demo's own downloader, into the extension's .vscode-test.
RUN node vscode-sync-experiment/demo/bundle/fetch-vscode.mjs

# q2 and the manifest change on every commit: last.
COPY --chown=demo:demo bin/q2 /opt/ge-demo/bin/q2
COPY --chown=demo:demo MANIFEST.json /opt/ge-demo/MANIFEST.json

WORKDIR /opt/ge-demo
ENTRYPOINT ["/opt/ge-demo/repo/vscode-sync-experiment/demo/image/entrypoint.sh"]
CMD ["stories"]
