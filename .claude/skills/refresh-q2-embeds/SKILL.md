---
name: refresh-q2-embeds
description: How to refresh the prebuilt artifacts the `q2` binary embeds (the preview viewer SPA and render WASM, the `--ui editor` hub-client bundle, the `q2 mcp` bundle, and the `q2 docs` site), which a plain `cargo build --bin q2` does not rebuild. Use before verifying a change through `q2 preview`, `q2 preview --ui editor`, `q2 mcp`, or `q2 docs llms`/`q2 docs serve`/`q2 agents-info`; when one of those shows old behavior after a rebuild; or when a build or launch warns about a stale or placeholder embed.
---

# Refreshing the artifacts embedded in `q2`

`cargo build --bin q2` re-embeds whatever bundle was built last and never rebuilds one, so after a change the binary can run old code while every test passes. Refresh the artifact, then `cargo build --bin q2`, then restart any running `q2 preview` (it serves the bundle from the old binary). Fresh clones embed placeholders (with a cargo warning), and the command then fails at runtime, naming the xtask to run.

## Viewer SPA and render WASM (`q2 preview`)

The preview SPA (`q2-preview-spa/dist/`) runs the render WASM built from `wasm-quarto-hub-client`, which depends on `quarto-core`, `pampa` and others. After a Rust change:

```bash
cd hub-client && npm run build:wasm   # rebuild the WASM
cargo xtask build-q2-preview-spa      # bundle it into q2-preview-spa/dist/
cargo build --bin q2                  # re-embed
```

`cargo xtask verify` (without `--skip-hub-build`) runs the first two steps; the third is still manual. The WASM is embedded once, by `quarto-wasm-embed` from the SPA dist's copy, and shared with `q2 mcp`. Background and stale-WASM symptoms: `claude-notes/instructions/preview-spa-rebuild.md`.

## Editor bundle (`q2 preview --ui editor`)

Serves `hub-client/dist-preview-embed/`, not the viewer SPA. After changing `hub-client/src` or the `ts-packages` it bundles, run `cargo xtask build-hub-client-embed`. It writes a source fingerprint (`build-info.json`), and `q2 preview --ui editor` warns at startup when the bundle is stale or unstamped. The fingerprint does not cover the render WASM; refresh that as above.

## MCP bundle (`q2 mcp`)

Embeds `ts-packages/quarto-hub-mcp/dist-bundle/`. After changing `quarto-hub-mcp`, `quarto-sync-client` or `quarto-automerge-schema`, run `cargo xtask build-hub-mcp-bundle`. After a Rust change that reaches the WASM, rebuild both `build-hub-mcp-bundle` (glue and `wasmSha256` stamp) and `build-q2-preview-spa` (the shared WASM); a mismatch prints a warning at launch. `q2 mcp --launcher-info` shows the embedded bundle's commit, dirty flag and build time. `cargo xtask build-all` includes this step. Design: `claude-notes/plans/2026-06-11-q2-mcp-hub-auth.md`.

## Docs (`q2 docs llms`, `q2 docs serve`, `q2 agents-info`)

All three read `agents-docs-dist/` (generated, gitignored; never commit it). After changing `docs/`:

```bash
cargo xtask build-agents-docs        # renders docs/ with q2, so build q2 first
cargo build --bin q2                 # re-embed
```

Staging fails if the site loads a remote resource; the allowlist is in `crates/xtask/src/docs_offline_check.rs`. `q2 docs llms --embed-info` shows the source commit, a `(dirty)` marker and the page count. `cargo xtask build-all` runs this step last (`--skip-agents-docs` skips it). Design: `claude-notes/plans/2026-08-24-agents-info-command.md`, `claude-notes/plans/2026-10-26-q2-docs-serve.md`.
