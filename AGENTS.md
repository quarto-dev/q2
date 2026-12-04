# Quarto Rust monorepo

After context compaction, read `claude-notes/plans/CURRENT.md` (a local, gitignored symlink to the active plan). If it is missing or broken, ask the user which plan to follow.

If terminal output gets corrupted (e.g. by truncated ANSI link sequences), or the user asks you to reset the terminal, run `printf '\033[0m' && printf '\033]8;;\007' && echo "Terminal reset"`.

## Git

- **Git push policy: never push without explicit user permission**, even at the end of a session. Before asking, run the tests for what you changed (`cargo nextest run -p <crate> [filter]`) and `cargo clippy -p <crate> --all-targets -- -D warnings`. Recommended (CI runs them anyway): `cargo nextest run --workspace` when you touched a crate with dependents (`pampa`, `quarto-core`, `quarto-pandoc-types`), and `cargo xtask verify` (see below).
- Commit only with approval, except during execution of a plan the user approved: then commit at each clean phase boundary (checklist in `claude-notes/instructions/review.md` passed, workspace tests green) and report the commit.
- "Stage and commit everything" means `git add -A`, not just the files you edited.
- **Snapshot changes** (`.snap` files) can hide regressions. In the commit message and to the user, report how many were added/modified/removed, summarize what changed, flag anything not obviously caused by the code change, and list the files after committing.

## Test-driven development

Write or update tests before implementing; plans list test specifications as their first phase. When fixing **any** bug: write the test, run it and see it fail, fix, see it pass. This is non-negotiable; if you cannot think of a way to test the bad behavior mechanically, stop and ask. Then preferably run `cargo nextest run --workspace`, since changes in one crate can break dependents. Do not close a braid test-suite strand unless all tests pass; if you run low on context, say so and file subtasks.

## Work tracking: braid and plans

- Issues are **strands** in **braid** (`/braid` skill; `braid agents-info` is the authoritative, version-matched guide). The skein, a synced CRDT, is the source of truth: nothing to commit, it syncs on every command. Priorities: 0 critical (security, data loss, broken builds), 1 high, 2 medium, 3 low, 4 backlog.
- **Snapshot backup policy:** `.braid/snapshot.jsonl` is a **one-way backup** (`cargo xtask braid-snapshot`). **Never run `braid import` on it.** On a git conflict in it, regenerate it with `braid export` instead of hand-merging.
- Plans for multi-step or cross-package work go in `claude-notes/plans/YYYY-MM-DD-<description>.md` (overview, `- [ ]` checklist, details) and are referenced from the strand. Check items off as you go. Simple tasks only need the todo list.
- `claude-notes/` is a Quarto 2 website, so notes are qmd, not GitHub Markdown (no indented code blocks, escape a non-math `$`; see `claude-notes/instructions/writing-notes.md`). CI runs `q2 render --strict claude-notes`; check a note with `q2 render --strict <file>`.

## Memory vs. repo

Claude's project memory is per-user and per-machine: colleagues never see it and it cannot be reviewed. Project-wide facts (architecture decisions, project state, conventions) belong in the repo: `AGENTS.md` for always-on guidance, `claude-notes/plans/` and `claude-notes/research/` for decisions and findings, code comments for local invariants, commits and braid for history. Use memory only for facts about the user, their feedback on how you work, and pointers to external systems.

## Workspace structure

Crates in `crates/`:

- **Binaries:** `quarto` (the `q2` CLI, including `q2 hub`), `hub` (collaborative editing server), `pampa` (qmd to Pandoc AST and other formats), `qmd-syntax-helper` (converts files to the new syntax).
- **Core:** `quarto-core` (rendering orchestration), `quarto-util`, `quarto-error-catalog` (the `Q-*` error codes), `quarto-wasm-embed` (embeds the render WASM once in `q2`).
- **Parsing and documents:** `quarto-xml`, `quarto-parse-errors`, `quarto-pandoc-types` (Pandoc AST), `quarto-doctemplate`, `quarto-csl`, `quarto-citeproc`.
- **Tree-sitter:** `tree-sitter-qmd` (one unified block+inline grammar), `tree-sitter-doctemplate`, `quarto-treesitter-ast`.
- **WASM:** `wasm-quarto-hub-client` is the render WASM client (not `wasm-qmd-parser`, the parser-only build; see its `AGENTS.md`). Both are excluded from the workspace.
- **External** (crates.io version deps from their own `posit-dev/` repos): `quarto-error-reporting` (catalog-agnostic; `json` wire shape behind a feature), `quarto-source-map`, `quarto-yaml`. `quarto-yaml-validation` is published alongside `quarto-yaml` but q2 does not use it.

`hub-client/` is the React/TypeScript collaborative editor (Automerge sync, WASM preview). The repo uses npm workspaces: always run `npm install` from the **repo root**, with the Node major pinned in `.nvmrc`. Commits that touch `hub-client/` must also add a `hub-client/changelog.md` entry; see [hub-client/AGENTS.md](hub-client/AGENTS.md).

At the start of a continuation session, check `git diff` for uncommitted work.

## Architecture Notes

- **VFS paths** in WASM context always carry the `/project/` prefix; bare paths do not work.
- **Document profile checkpoint:** `DocumentProfileStage` (between `MetadataMergeStage` and `PreEngineSugaringStage`) extracts a read-only, serializable `DocumentProfile` that project-scoped features consume without re-running engines. A feature that needs more state moves its producer earlier and adds a field with a `profile_version` bump; never back-patch. Contract: `claude-notes/designs/document-profile-contract.md`.
- **No DOM postprocessor.** Q2 writes HTML directly from the AST. Port Quarto 1 DOM postprocessors as AST transforms (example: `crates/quarto-core/src/revealjs/auto_stretch.rs`); do not add a DOM-mutation stage without an explicit discussion.
- **Transform phases.** `build_transform_pipeline` must visit transforms in non-decreasing phase: `Normalization` → `Crossref` → `Navigation` → `Finalization`. A format-specific presentation transform that consumes floats, captions, numbers or resolved `@ref`s runs in `Finalization`, after `crossref-render`. Every transform overrides `phase()`; add format-specific late transforms via a named seam (`reveal_finalization_transforms`, `footer_render_stage`), not an inline `if is_revealjs`. Enforced by `test_build_transform_pipeline_phase_ordering`; contract: `claude-notes/designs/transform-pipeline-phases.md`.
- **Config paths** (`_quarto.yml`, `_metadata.yml`, front matter) resolve relative to the file that declared them; a leading `/` means the project root. Path bugs recur key by key, so before scoping one, read `claude-notes/designs/path-resolution-model.md` and check the sibling keys in its inventory. File deliberate scope-outs as strands linked to bd-oejuizi9. When auditing, enumerate consumers (file reads, joins), not handlers of the convention.

## Testing and verification

- Use `cargo nextest run`, never `cargo test`, and do not pipe it through `tail` or other commands (it hangs).
- Read `claude-notes/instructions/testing.md` before writing tests, and `claude-notes/instructions/coding.md` before writing code.
- For hub-client changes, `npm run build:all` (from `hub-client/`) must succeed too; its `tsc -b && vite build` catches errors `tsc --noEmit` and vitest miss.
- Windows is not in CI. For platform-specific APIs, `#[cfg]` gates, test helpers, or path/line-ending assertions, cross-check with `cargo clippy -p <crate> --all-targets --target x86_64-pc-windows-msvc -- -D warnings` (see `.claude/rules/cross-platform.md`).
- **Full project verification:** `cargo xtask verify` mirrors CI (`--help` lists the steps and skip flags). Use at least `--skip-hub-build` for Rust-only changes, and the full run when the WASM leg could be affected: `wasm-quarto-hub-client` depends on `quarto-core` and `quarto-pandoc-types` types and builds for a separate target. **When you add a gating step to CI, add its `verify` counterpart in the same commit** (known drift: bd-l7mcijfe, bd-ya2nacaa; the release pipeline is deliberately outside the mirror).
- Fresh clones need the `dist/` directories; run a full build before testing. Build WASM with `npm run build:all`, not `cargo build --target wasm32-unknown-unknown`.
- Releases follow `claude-notes/instructions/release-runbook.md`; do not improvise one.

### End-to-end verification before declaring success

Passing tests are not enough for a CLI- or user-visible feature. Run it through the binary a user runs (`cargo run --bin q2 -- render <fixture>.qmd`; for hub-client, a browser against a running hub), inspect the actual output, and report the invocation plus an output snippet. Prefer tests that drive the real entry point (`render_document_to_file` with realistic config, not `render_qmd_to_html` with defaults), and cover the config branch the feature depends on. If you could not verify end-to-end, say so.

### The `q2` binary embeds prebuilt artifacts

`cargo build --bin q2` re-embeds whatever was built last; it does not rebuild these bundles, so the binary can silently run old code while every test passes. Before verifying through one of these commands, refresh the artifact, then `cargo build --bin q2` and restart any running preview:

| You changed | Verifying via | Refresh with |
|---|---|---|
| Rust that flows into the render WASM (`quarto-core`, `pampa`, ...) | `q2 preview`, `q2 mcp` | `cd hub-client && npm run build:wasm`, then `cargo xtask build-q2-preview-spa` (plus `cargo xtask build-hub-mcp-bundle` for `q2 mcp`) |
| `hub-client/src` or the `ts-packages` it bundles | `q2 preview --ui editor` | `cargo xtask build-hub-client-embed` |
| `quarto-hub-mcp`, `quarto-sync-client`, `quarto-automerge-schema` | `q2 mcp` | `cargo xtask build-hub-mcp-bundle` |
| anything under `docs/` | `q2 docs llms` / `q2 docs serve` / `q2 agents-info` | `cargo xtask build-agents-docs` (renders with `q2`, so it runs *after* a Rust build) |

Details and staleness diagnostics: the `refresh-q2-embeds` skill.

## Custom lints

`cargo xtask lint` runs the rules in `crates/xtask/src/lint/` (each module's doc comment is its spec). Write code that passes them:

- Never reference `external-sources/` in `include_dir!`/`include_str!`/`include_bytes!`.
- Don't call `SourceContext::add_file_with_id` outside the blessed modules; use `quarto_core::config_sources::bind_config_source`.
- A new code in `error_catalog.json` needs its `docs/errors/<subsystem>/<code>.qmd` page and a `docs/_quarto.yml` sidebar entry (ascending by code) in the same commit.
- Read metadata with `as_plain_text()`, never `as_str()` (a bare YAML string is `PandocInlines`).
- In `quarto-core/src/{stage,transforms}/`, never pick a base directory for a path read from metadata; use `crate::config_paths::resolve_config_path`.
- A new `test` script in a workspace package must be wired into `.github/workflows/ts-test-suite.yml` or `hub-client-e2e.yml` (or excused in `ci_test_wiring.rs`) in the same commit.
- Keep the vendored pandoc filters' "Ours vs. pinned" section and the pandoc pin in sync.
- Never commit rendered HTML; frozen repros go under `claude-notes/plans/<name>-investigation/`.

`add-file-with-id`, `metadata-as-str` and `config-path-base` accept `// lint:allow(<rule>)` plus a reason for a deliberate exception.

Build scripts watch their inputs through `quarto_build_support::watch_dir`/`watch_file`: `cargo xtask check-noop-rebuild` (run by `verify` and CI) fails when a second `cargo build --bin q2` compiles anything, typically because of a `rerun-if-changed` on a missing path or a broad directory.

## External Sources Policy and vendored assets

`external-sources/` (reference checkouts such as `quarto-cli`) is not version-controlled. Read it, compare against it, and copy from it, but never reference it from compiled code, build scripts, embedded resources, test fixtures or runtime paths. Every vendored third-party asset is registered in `resources/vendored.toml` with a README holding its provenance and refresh procedure (when refreshing one, update that README and the registry `version`, then run the entry's `guards` and `cargo xtask lint`); the `vendored-registry` lint fails on unregistered files under `resources/`, `hub-client/public/` or `crates/*/vendor/`. Check for updates with `cargo xtask vendored outdated` or the `/upgrade-vendored-deps` skill.

## General

- "Rust Quarto" means this project; "TypeScript Quarto" / "TS Quarto" means quarto-dev/quarto-cli. "qmd" is Quarto markdown; differences from Pandoc may be deliberate and are documented in `docs/guides/authoring/migrating-markdown.qmd` (keep it current). qmd supports only inline links (`[link](./target.html)`), not reference-style links.
- `docs/` is the user-facing site (document usage, not internals), rendered with Quarto 2: `cargo run --bin q2 -- render docs/`, never `quarto render`.
- **Debugging approach:** diagnose before proposing fixes: check the actual error path and runtime values instead of guessing. Fix one bug at a time. For performance work, read `claude-notes/instructions/performance-profiling.md` first (`QUARTO_PERF_STATS=1` enables perf output).
- If you find yourself wanting a hacky solution, or a TODO that undoes existing work, stop and ask the user: the plan is not good enough.
- Tree-sitter: after changing a grammar (`crates/tree-sitter-qmd/tree-sitter-markdown`), run `cargo xtask ts-test`, never bare `tree-sitter test` (it shares a compiled-grammar cache across checkouts); for other hand runs, first `export TREE_SITTER_LIBDIR="$(git rev-parse --show-toplevel)/target/tree-sitter-lib"`. Only change corpus tests you just added; if stuck, ask. Parse with `-v` to print the concrete syntax tree.
- Lua filters use Pandoc's Lua API ([lua-filters.md](https://raw.githubusercontent.com/jgm/pandoc/refs/heads/main/doc/lua-filters.md)); `.c` only works in JSON formats.
- Shell: use `cargo run --` instead of locating binaries; check `pwd` when a `cd` fails; single-quote strings containing `!`; use `jq` for JSON and `xxd` for binary diffs; prefer temp directories inside the project.
- A post-edit hook runs `cargo fmt` on edited Rust files (needs `jq` and `rustfmt`).
