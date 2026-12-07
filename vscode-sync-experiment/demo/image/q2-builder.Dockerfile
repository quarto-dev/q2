# Builder image for the Linux q2 of the demo image (plan 5.1 of the demo bundle epic).
#
# It mirrors the tool set of .github/workflows/vscode-extension-e2e.yml for its q2 build, which is known to work on
# Linux. build-q2.sh reads the three versions below from the repository (rust-toolchain.toml, .nvmrc and
# crates/wasm-quarto-hub-client/Cargo.lock) and passes them as build arguments, so nothing is copied here by hand.
#
# Left out on purpose, relative to the workflow:
#   - wasm-pack: hub-client/scripts/build-wasm.js drives cargo, wasm-bindgen and wasm-opt itself.
#   - the tree-sitter CLI: parser.c is tracked in crates/tree-sitter-qmd/tree-sitter-markdown/src/ and no build script
#     calls the CLI.
#   - the Rust cache action: the build uses named Docker volumes for the cargo registry and the target directories.
#   - pkg-config and libssl-dev: the build uses the vendored-openssl feature (as release-pipeline.yml does), so the
#     binary needs no libssl3t64 at run time.
FROM ubuntu:24.04

ARG RUST_CHANNEL
ARG NODE_MAJOR
ARG WASM_BINDGEN_VERSION

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates clang curl git perl rsync xz-utils \
 && rm -rf /var/lib/apt/lists/*

# Node, from NodeSource (the major comes from .nvmrc).
RUN curl -fsSL "https://deb.nodesource.com/setup_${NODE_MAJOR}.x" | bash - \
 && apt-get install -y --no-install-recommends nodejs \
 && rm -rf /var/lib/apt/lists/*

# Rust: the pinned nightly, with the components and the WASM target of rust-toolchain.toml.
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "${RUST_CHANNEL}" \
      -c rust-src -c rustfmt -c clippy -t wasm32-unknown-unknown

# The version hub-client/scripts/build-wasm.js checks against crates/wasm-quarto-hub-client/Cargo.lock. Installed without
# --locked, as the workflow and `cargo xtask dev-setup` do: a --locked build resolves older transitive dependencies
# (walrus), and that CLI emitted a module wasm-opt rejects ("call param types must match", externref vs i32), where the
# unlocked CLI on the same input did not.
RUN cargo install wasm-bindgen-cli --version "${WASM_BINDGEN_VERSION}" \
 && rm -rf /usr/local/cargo/registry /usr/local/cargo/git

# wasm-opt, as the workflow does.
RUN npm install -g binaryen@132.0.0

# cmake: wasmtime-c-api's build script spawns it (ubuntu-latest ships it; this image does not). A late layer, so the
# toolchain layers above stay cached.
RUN apt-get update && apt-get install -y --no-install-recommends cmake && rm -rf /var/lib/apt/lists/*
