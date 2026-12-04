---
name: refresh-q2-embeds
description: How to refresh the prebuilt artifacts the `q2` binary embeds (the preview viewer SPA and render WASM, the `--ui editor` hub-client bundle, the `q2 mcp` bundle, and the `q2 docs` site), which a plain `cargo build --bin q2` does not rebuild. Use before verifying a change through `q2 preview`, `q2 preview --ui editor`, `q2 mcp`, or `q2 docs llms`/`q2 docs serve`/`q2 agents-info`; when one of those shows old behavior after a rebuild; or when a build or launch warns about a stale or placeholder embed.
---

# Refreshing the artifacts embedded in `q2`

The `q2` binary embeds several bundles that are built outside cargo. `cargo build --bin q2` re-embeds whatever was built last, so after a change the binary can silently run old code while every test passes. The summary table lives in `AGENTS.md` ("The `q2` binary embeds prebuilt artifacts"); this skill has the full procedure, the diagnostics and the design links for each artifact.

## Verifying Rust changes in `q2 preview`

`q2 preview` embeds the SPA bundle at `q2-preview-spa/dist/` into the
binary via `include_dir!`. The SPA loads the WASM at
`hub-client/wasm-quarto-hub-client/wasm_quarto_hub_client_bg.wasm`,
which is a build artifact of the `wasm-quarto-hub-client` crate (which
in turn depends on `quarto-core`, `pampa`, etc.).

A plain `cargo build --bin q2` does NOT rebuild the WASM, and the
preview will silently run pre-change code. Tests will all pass; the
render path will look correct; the preview iframe will not.

To pick up Rust changes in `q2 preview`, run the full chain:

```bash
cd hub-client && npm run build:wasm   # rebuild WASM from current Rust
cargo xtask build-q2-preview-spa      # bundle WASM into q2-preview-spa/dist/
cargo build --bin q2                  # re-embed dist/ via include_dir!
```

Note: the ~36 MB `wasm_quarto_hub_client_bg-*.wasm` is no longer part
of the preview's embedded archive itself — `quarto-preview`'s build.rs
strips it and the server reads the bytes from the `quarto-wasm-embed`
crate, which embeds the SPA dist's copy (so the chain above still
refreshes it; `q2 mcp` draws from the same crate). The served bytes,
hashed URL, and gzip behavior are unchanged.

`cargo xtask verify` (without `--skip-hub-build`) runs steps 1 and 2
as part of the hub-build leg; after it finishes you still need step 3
manually if you want the next `q2 preview` invocation to be fresh.

For the deeper context (which crate produces which artifact, why the
chain doesn't auto-fire, how to diagnose stale-WASM symptoms) see
`claude-notes/instructions/preview-spa-rebuild.md`.

## Verifying hub-client changes in `q2 preview --ui editor`

Same trap, third artifact: `--ui editor` serves the bundle at
`hub-client/dist-preview-embed/` (not the viewer SPA in
`q2-preview-spa/dist/`), embedded by `quarto-preview`'s build.rs. A plain
`cargo build --bin q2` embeds whatever was built last, so the editor
silently runs old hub-client code (a stale bundle once showed a
`format: pdf` project as HTML). After changing `hub-client/src` or the
`ts-packages` it bundles, run:

```bash
cargo xtask build-hub-client-embed    # rebuild dist-preview-embed/ and stamp it
cargo build --bin q2                  # re-embed via include_dir!
```

The xtask writes `dist-preview-embed/build-info.json`, a fingerprint of
the bundle's sources (`quarto_build_support::embed_stamp`). The build
script compares it with the sources and `q2 preview --ui editor` prints a
warning at startup when the bundle is stale or unstamped. The render WASM
is not covered: it is shared with the viewer SPA (see the previous
section). Restart any running preview after rebuilding, since it serves
the bundle embedded in the old binary.

## Verifying TypeScript changes in `q2 mcp`

Same trap, different artifact: `q2 mcp` embeds the esbuild bundle at
`ts-packages/quarto-hub-mcp/dist-bundle/` via `include_dir!` and runs
it with ambient Node. A plain `cargo build --bin q2` re-embeds
whatever bundle was last built — after changing `quarto-hub-mcp`,
`quarto-sync-client`, or `quarto-automerge-schema`, run:

```bash
cargo xtask build-hub-mcp-bundle      # rebuild dist-bundle/ from TS sources
cargo build --bin q2                  # re-embed via include_dir!
```

One file is NOT re-embedded from the bundle: when `build-info.json`
carries `wasmSha256` (every fresh bundle does), the launcher strips
`wasm_quarto_hub_client_bg.wasm` from its embed and extracts the
`quarto-wasm-embed` crate's copy instead — the q2 binary carries the
render WASM exactly once. After changing Rust code that flows into
the WASM, rebuild BOTH payloads (`cargo xtask build-hub-mcp-bundle`
for the bundle's glue + sha stamp, `cargo xtask build-q2-preview-spa`
for the shared embed source) before `cargo build --bin q2`; a
generation mismatch prints a stderr warning at `q2 mcp` launch naming
both commands.

`cargo xtask build-all` includes the bundle step (ordered before the
Rust build). Diagnose staleness with `q2 mcp --launcher-info`, which
prints the embedded bundle's git commit, dirty flag, and build time.
Fresh clones build fine without the bundle (a placeholder is embedded,
with a cargo warning); `q2 mcp` then fails at runtime pointing at the
xtask. Design: `claude-notes/plans/2026-06-11-q2-mcp-hub-auth.md`
(bd-81cfshmw).

## Refreshing the embedded docs for `q2 docs llms` / `q2 docs serve`

The same trap once more, with one twist. `q2 docs llms` (aliased as `q2
agents-info`) serves the docs site's llms.txt mirror — the index, the
per-page `.md` companions, and `llms-full.txt` — and `q2 docs serve`
(aliased as `q2 docs open`) serves the whole rendered HTML site offline.
Both read one embed: `agents-docs-dist/` (the rendered site plus the llms
ledger), archived as a tar.zst by `crates/quarto/build.rs` and stored
llms-first so `docs llms` decodes only its prefix. After changing
anything under `docs/`, the embed is stale until you run:

```bash
cargo xtask build-agents-docs        # render docs/, stage agents-docs-dist/
cargo build --bin q2                 # re-embed (build.rs re-archives)
```

The twist: staging *renders the docs with `q2` itself*, so unlike every
other embed artifact this step runs **after** a Rust build, not before.
`cargo xtask build-all` reflects that — its docs step comes last and
ends with its own `cargo build --bin q2` (skip it with
`--skip-agents-docs`). Staging also fails if the site loads a remote
subresource (a CDN script, stylesheet, iframe, …): the embedded docs
must work offline. The allowlist lives in
`crates/xtask/src/docs_offline_check.rs`.

Diagnose staleness with `q2 docs llms --embed-info`, which prints the
source commit, a `(dirty)` marker, and the page count. Fresh clones
build fine without the staged tree (a placeholder is embedded, with a
cargo warning); `q2 docs llms` and `q2 docs serve` then fail at runtime
pointing at the xtask. `agents-docs-dist/` is generated and gitignored —
never commit it. The release workflow stages it once in `web-payloads`
and fails any leg whose binary reports a placeholder or a foreign
commit. Design: `claude-notes/plans/2026-08-24-agents-info-command.md`
(bd-hwop1zii), `claude-notes/plans/2026-10-26-q2-docs-serve.md`
(bd-x248xpyh).
