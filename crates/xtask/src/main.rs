//! Xtask - Project-specific automation tasks for Quarto Rust.
//!
//! This crate provides development automation tasks that can be run via:
//! ```bash
//! cargo xtask <command>
//! ```
//!
//! Available commands:
//! - `dev-setup`: Install required development tools (cargo-nextest, wasm-bindgen-cli)
//! - `lint`: Run custom lint checks on the codebase
//! - `create-worktree`: Create git worktree with CLAUDE.local.md context stub
//! - `check-feature-sets`: `cargo check` pampa under every no-default feature set its consumers use
//! - `braid-snapshot`: Write a backup-only `braid export` to `.braid/snapshot.jsonl`
//! - `pandoc-check`: Check local pandoc against the pampa oracle tests
//! - `render-corpus-diff`: Dev-only byte-identity corpus capture/diff harness
//! - `capture-extension-facts`: Dev-only capture of Quarto 1 facts for the format-extension journal fixtures
//! - `capture-dashboard-goldens`: Dev-only capture of Quarto 1 dashboard skeletons for the dashboard corpus
//! - `test`: Run workspace tests with platform-appropriate crate exclusions
//! - `ts-test`: Regenerate, build, and test a tree-sitter grammar with a per-checkout grammar cache
//! - `verify`: Run full project verification (build + tests for Rust and hub-client)
//! - `check-noop-rebuild`: Fail if a second `cargo build --bin q2` recompiles anything
//! - `build-all`: Fresh-clone build orchestration (npm install + hub-client + Rust workspace)
//! - `build-trace-viewer`: Build just the trace-viewer SPA
//! - `build-hub-client-embed`: Build the hub-client editor bundle for `q2 preview --ui editor`
//! - `build-hub-mcp-bundle`: Build the self-contained hub MCP server bundle
//! - `build-engine-host-bundle`: Build the committed engine-host-node.mjs bundle
//! - `build-ts-bundle`: Build the committed ts-bundle.mjs driver for `q2 call build-ts-extension`
//! - `vendor-react`: Rebuild the vendored React ES modules under `resources/js/react/`
//! - `vendored outdated`: Ask each vendored asset's upstream (per `resources/vendored.toml`) what is newer
//! - `build-agents-docs`: Stage the rendered docs site for `q2 docs llms` and `q2 docs serve`
//! - `stage-doc-examples`: Render `examples/manifest.yml` projects into `docs/examples/`
//! - `seed-target`: Clone a seed checkout's `target/` into another checkout
//! - `pull-extension-subtree`: Sync vendored extension subtrees under `resources/extension-subtrees/`

mod braid_snapshot;
mod build_agents_docs;
mod build_all;
mod build_engine_host_bundle;
mod build_hub_client_embed;
mod build_hub_mcp_bundle;
mod build_q2_preview_spa;
mod build_trace_viewer;
mod build_ts_bundle;
mod capture_dashboard_goldens;
mod capture_extension_facts;
mod capture_import_recordings;
mod capture_pandoc_goldens;
mod capture_pandoc_recordings;
mod capture_smoke;
mod check_feature_sets;
mod check_noop_rebuild;
mod check_skip_ledger;
mod create_worktree;
mod dev_setup;
mod docs_offline_check;
mod gen_excluded;
mod gen_math_spec;
mod lint;
mod node_version;
mod pandoc_check;
mod pandoc_resources_lag;
mod pull_extension_subtree;
mod pull_pandoc_resources;
mod render_corpus_diff;
mod seed_target;
mod setup_tex_install;
mod setup_tex_verify;
mod stage_doc_examples;
mod switch_task;
mod test;
mod tex_sandbox;
mod tex_tools;
mod tex_tree_check;
mod tree_sitter;
mod treesitter_crlf;
mod ts_packages;
mod util;
mod vendor_react;
mod vendored;
mod verify;

use anyhow::Result;
use clap::{Parser, Subcommand};

/// Project-specific automation tasks for Quarto Rust.
#[derive(Parser)]
#[command(name = "xtask")]
#[command(about = "Development automation tasks for Quarto Rust")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum VendoredAction {
    /// Query every `track` asset's upstream and report what is newer.
    /// Needs the network (curl, git); keeps git history caches under
    /// `target/vendored-cache/`.
    Outdated {
        /// Emit JSON (groups + one report per asset) instead of a table.
        #[arg(long)]
        json: bool,
        /// Only survey this asset id.
        #[arg(long)]
        id: Option<String>,
        /// Only survey assets in this group.
        #[arg(long)]
        group: Option<String>,
    },
}

#[derive(Subcommand)]
enum CaptureImportAction {
    /// Rebuild each fixture's `source.<ext>` from `sources/` (run when a source changes).
    Generate,
}

#[derive(Subcommand)]
enum Command {
    /// Warn when the vendored Quarto 1 resources are too far behind
    /// quarto-cli's `main` (the scheduled staleness alarm).
    PandocResourcesLag {
        #[command(subcommand)]
        action: pandoc_resources_lag::Action,
    },

    /// Regenerate crates/quarto-math/spec/commands.json from mitex's spec
    /// dump plus spec/overrides.json (or verify it is current with --check).
    GenMathSpec {
        /// Only compare; exit non-zero when the committed file is stale.
        #[arg(long)]
        check: bool,
    },

    /// Regenerate the host profile's `excluded` table from the pruning ledger
    /// (or verify it is current with --check). See dev-docs/filter-host.md.
    GenExcluded {
        /// Only compare; exit non-zero when the committed file is stale.
        #[arg(long)]
        check: bool,
    },

    /// Install required development tools.
    ///
    /// Checks for cargo-nextest and wasm-bindgen-cli (pinned version), installing any that are missing.
    /// Uses cargo-binstall for faster binary installs when available,
    /// falling back to cargo install --locked otherwise.
    DevSetup {},

    /// Run custom lint checks on the codebase.
    ///
    /// These checks catch issues that standard Rust linters miss,
    /// such as references to external-sources/ in compile-time macros.
    Lint {
        /// Show verbose output including all files checked.
        #[arg(short, long)]
        verbose: bool,

        /// Only show errors, no progress or summary.
        #[arg(short, long)]
        quiet: bool,
    },

    /// Create a new git worktree with a CLAUDE.local.md context stub.
    ///
    /// Modes (exactly one required):
    ///   <bd-id>      — braid strand (positional)
    ///   --issue N    — GitHub issue triage
    ///   --upgrade    — cargo dependency upgrade (date-based branch)
    #[command(verbatim_doc_comment)]
    CreateWorktree {
        #[command(flatten)]
        args: create_worktree::Args,
    },

    /// Check pampa under every feature set a consumer builds it with after
    /// turning its defaults off.
    ///
    /// The sets are derived from the consumers' manifests (via `cargo
    /// metadata --no-deps`), so the out-of-workspace wasm crates' sets are
    /// compiled natively on every PR instead of first in the nightly/release
    /// wasm build (bd-yt3x1gwk). Also runs as part of `cargo xtask verify`.
    CheckFeatureSets {
        /// Cargo profile for the checks (CI passes `ci`, Clippy's profile,
        /// to reuse its artifacts).
        #[arg(long)]
        profile: Option<String>,
    },

    /// Write a backup-only `braid export` snapshot to `.braid/snapshot.jsonl`.
    ///
    /// The braid skein (CRDT) is the source of truth; this committed snapshot
    /// is for grep/diff/recovery only. It is STRICTLY ONE-DIRECTIONAL —
    /// never `braid import` it back, and on a git conflict regenerate rather
    /// than hand-merge. See AGENTS.md § Snapshot backup policy.
    BraidSnapshot {},

    /// Switch the current worktree to a new sub-task branch (no new worktree).
    ///
    /// For *sequential* sub-task work in an epic: reuses the worktree's
    /// warm node_modules/ + target/ caches instead of paying the
    /// fresh-clone cost. Companion to `create-worktree`, which is the
    /// right answer for *parallel* / *investigation* work.
    ///
    /// With `--from <branch>`, switches to that branch and fast-forward-
    /// pulls before creating the topic branch. Without `--from`,
    /// branches off the current HEAD. Updates CLAUDE.local.md and marks
    /// the braid strand `in_progress`.
    SwitchTask {
        /// Braid strand ID to switch to (e.g. `bd-yxqt`).
        beads_id: String,

        /// Integration / epic branch to switch+pull before branching.
        /// Omit to branch off the current HEAD.
        #[arg(long)]
        from: Option<String>,

        /// Optional slug override (kebab-case).
        #[arg(long)]
        slug: Option<String>,

        /// Don't mark the strand `in_progress` in braid.
        #[arg(long)]
        no_claim: bool,
    },

    /// Run workspace tests with platform-appropriate crate exclusions.
    ///
    /// On Windows, automatically excludes crates that depend on v8 (which cannot
    /// compile test binaries on Windows). On other platforms, runs the full suite.
    ///
    /// Extra arguments after `--` are forwarded to cargo nextest.
    Test {
        /// Set RUSTFLAGS="-D warnings" (deny warnings, matching CI).
        #[arg(long)]
        deny_warnings: bool,

        /// Extra arguments to pass to cargo nextest run.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Regenerate, build, and test a tree-sitter grammar in this checkout.
    ///
    /// Runs `tree-sitter generate`, `build`, and `test` in the grammar
    /// directory with TREE_SITTER_LIBDIR pinned to
    /// `<checkout>/target/tree-sitter-lib`, so the compiled grammar is never
    /// shared with (or clobbered by) another checkout on this machine.
    /// Extra arguments after `--` are forwarded to `tree-sitter test`
    /// (e.g. `-- -i 'emphasis'`).
    TsTest {
        /// Which grammar to test.
        #[arg(long, value_enum, default_value = "qmd")]
        grammar: tree_sitter::Grammar,

        /// Force `tree-sitter test` to recompile the grammar.
        #[arg(long)]
        rebuild: bool,

        /// Extra arguments to pass to `tree-sitter test`.
        #[arg(last = true)]
        test_args: Vec<String>,
    },

    /// Run full project verification (mirrors CI checks).
    ///
    /// This runs all build and test steps to ensure the entire project is healthy:
    /// 0. Preflight: the `node` on PATH satisfies `engines.node` in package.json
    ///    (fails early; override with Q2_ALLOW_NODE_MISMATCH=1 for experiments)
    /// 1. Run custom lint checks (cargo xtask lint), hub-client lint:css, clippy
    /// 2. Check Rust formatting (cargo fmt --check)
    /// 3. Build all Rust crates (cargo build --workspace, with -D warnings),
    ///    then check pampa's consumer feature sets
    /// 4. Test tree-sitter grammars (tree-sitter test)
    /// 5. Run all Rust tests (cargo nextest run --workspace, with -D warnings)
    /// 6. Build ts-packages workspaces + quarto-hub-mcp smoke check
    /// 7. Build hub-client including WASM (npm run build:all)
    /// 8. Run hub-client tests (npm run test:ci)
    ///
    /// Use this before pushing to ensure nothing will fail in CI.
    Verify {
        /// Skip Rust build step.
        #[arg(long)]
        skip_rust_build: bool,

        /// Skip Rust tests.
        #[arg(long)]
        skip_rust_tests: bool,

        /// Skip the ts-packages build + quarto-hub-mcp smoke check.
        #[arg(long)]
        skip_ts_packages_build: bool,

        /// Skip hub-client build.
        #[arg(long)]
        skip_hub_build: bool,

        /// Skip hub-client tests.
        #[arg(long)]
        skip_hub_tests: bool,

        /// Skip trace-viewer build.
        #[arg(long)]
        skip_trace_viewer_build: bool,

        /// Skip trace-viewer tests.
        #[arg(long)]
        skip_trace_viewer_tests: bool,

        /// Skip tree-sitter grammar tests.
        #[arg(long)]
        skip_treesitter_tests: bool,

        /// Skip the CRLF parity run of tree-sitter grammar tests.
        #[arg(long)]
        skip_treesitter_crlf_tests: bool,

        /// Skip the shared preview-renderer + preview-runtime tests.
        #[arg(long)]
        skip_shared_package_tests: bool,

        /// Skip the q2-preview-spa placeholder build.
        #[arg(long)]
        skip_q2_preview_spa_build: bool,

        /// Skip the quarto-sync-client + quarto-hub-mcp package tests.
        #[arg(long)]
        skip_hub_mcp_tests: bool,

        /// Skip the hub-client CSS and embed-contract lints. Independent of
        /// --skip-hub-build: they run in step 1 with the other fail-fast lints.
        #[arg(long)]
        skip_css_lint: bool,

        /// Skip the quarto2 PyPI packaging tests (python3 -m unittest over
        /// packaging/pypi/tests). They run in step 1 with the fail-fast lints.
        #[arg(long)]
        skip_pypi_tests: bool,

        /// Skip the strict claude-notes render (q2 render --strict
        /// claude-notes) that runs right after the Rust build. Also skipped
        /// by --skip-rust-build.
        #[arg(long)]
        skip_claude_notes_render: bool,

        /// Skip the check of pampa under its consumers' no-default feature
        /// sets (cargo xtask check-feature-sets) that runs right after the
        /// Rust build. Also skipped by --skip-rust-build.
        #[arg(long)]
        skip_feature_sets: bool,

        /// Include hub-client and static local-editor e2e tests (slower, requires browsers).
        #[arg(long)]
        e2e: bool,

        /// Do not set RUSTFLAGS="-D warnings" (allows warnings during iteration).
        #[arg(long)]
        no_deny_warnings: bool,
    },

    /// Check the local `pandoc` against the pampa oracle tests.
    ///
    /// Print-only calibration tool for bd-i9i5ad2t's version-gated oracle
    /// tests (`test_html_writer`, `test_json_writer`,
    /// `unit_test_corpus_matches_pandoc_markdown`,
    /// `unit_test_corpus_matches_pandoc_commonmark`). Runs those 4 tests
    /// against the local pandoc under a bypass of the calibrated version
    /// gate, then reports pass/fail and — on a green run past the current
    /// ceiling — the exact line in `test.rs` to bump. Never edits the file.
    PandocCheck {},

    /// Dev-only `G`-tier capture of docx/pptx golden fixtures from a real,
    /// pinned-release `quarto` (pandoc-hybrid epic, P7 Task 10).
    ///
    /// Requires a real `quarto` binary at exactly the pinned release
    /// (`capture_pandoc_goldens::QUARTO_PINNED_VERSION`) on `PATH` — fails
    /// loudly, never skips, if absent or at the wrong version. Renders each
    /// fixture in `tests/fixtures/pandoc-goldens/` to docx and pptx,
    /// extracts semantic content via `quarto-output-extract`, and writes the
    /// result as a committed insta snapshot. Never invoked from `cargo
    /// xtask verify` or CI.
    CapturePandocGoldens {},

    /// Dev-only capture of Quarto 1 dashboard skeletons for the dashboard
    /// compatibility corpus (`crates/quarto-core/tests/fixtures/dashboard-goldens/`,
    /// plan `2026-11-03-dashboard-format-port.md`, Phase 0).
    ///
    /// Renders each manifest fixture with `q1_golden = true` using a Quarto 1
    /// `quarto`, extracts its dashboard skeleton with `quarto-output-extract`,
    /// and writes `goldens/<name>.q1.skeleton` plus `goldens/q1-provenance.txt`.
    /// Fixtures need R and Python where they say so; a fixture that fails to
    /// render is reported, not fatal. Never invoked from `cargo xtask verify`
    /// or CI.
    CaptureDashboardGoldens {
        /// The Quarto 1 binary to render with.
        #[arg(long, default_value = "quarto")]
        quarto: String,
        /// Only capture fixtures whose manifest path contains this substring.
        #[arg(long)]
        only: Option<String>,
    },

    /// Dev-only capture of Quarto 1 facts for the format-extension journal
    /// fixtures (format-extensions epic, plan 8.2).
    ///
    /// Renders each fixture under
    /// `crates/quarto-core/tests/fixtures/extensions/` that has a
    /// `facts.toml` with a Quarto 1 `quarto`, reduces each output to facts
    /// (HTML title/meta/classes/resources, TeX preamble lines, Typst PDF text
    /// lines) and writes the `<name>.q1.facts` files the manifest names, with
    /// a provenance header. Never invoked from `cargo xtask verify` or CI.
    CaptureExtensionFacts {
        /// The Quarto 1 binary to render with.
        #[arg(long, default_value = "quarto")]
        quarto: String,
        /// Fixture names to capture (default: every fixture with a facts.toml).
        fixtures: Vec<String>,
    },

    /// Dev-only capture of the exact inputs of real native pandoc runs
    /// (pandoc.wasm epic, phase R0): renders each recording fixture to docx,
    /// pptx, epub and typst with `QUARTO_PANDOC` set to
    /// `scripts/pandoc-capture.sh`, then normalizes the captures into
    /// `crates/quarto-core/tests/fixtures/pandoc-recordings/recordings/`.
    /// Needs the pinned native pandoc on `PATH`. Unix only; never invoked
    /// from `cargo xtask verify` or CI.
    CapturePandocRecordings {
        /// Write the recordings under this directory instead of the committed
        /// recordings directory (a scratch capture for comparison).
        #[arg(long)]
        out_dir: Option<std::path::PathBuf>,
        /// Capture only the fixture with this name (all of its formats).
        #[arg(long)]
        only: Option<String>,
        /// Instead of the fixtures, capture Quarto 1's engine-free non-HTML
        /// smoke documents under this directory into `--out-dir`, a cache
        /// outside git.
        #[arg(long, requires = "out_dir", conflicts_with = "only")]
        smoke: Option<std::path::PathBuf>,
    },

    /// Dev-only capture of native pandoc *reader* runs for document import
    /// (plan P1 T2): runs the pinned pandoc over each checked-in
    /// `source.<ext>` under `crates/quarto-core/tests/fixtures/import-recordings/`
    /// with the import argv and writes `argv.json`, `pandoc.json`, `stderr.txt`,
    /// `status.json`, `media/` and `manifest.json` beside it. `generate` first
    /// rebuilds the binary sources from `sources/`. Needs the pinned native
    /// pandoc on `PATH`. Unix only; never invoked from `cargo xtask verify` or CI.
    CaptureImportRecordings {
        #[command(subcommand)]
        action: Option<CaptureImportAction>,
    },

    /// Byte-diff a rendered corpus between `--base <commit>` and `HEAD`.
    ///
    /// Dev-only, local-only (Tier `G`): builds two real `q2` binaries (one
    /// from a throwaway detached worktree of `--base`, one from this
    /// worktree's `HEAD`), renders `--corpus` (default `docs`) with each,
    /// and byte-diffs the two output trees. Written for the pandoc-hybrid
    /// epic's P1 no-regression bar (Task 8) but not specific to it. Never
    /// run from `cargo xtask verify` or CI.
    RenderCorpusDiff {
        /// Commit-ish to check out into a throwaway worktree and compare
        /// against HEAD.
        #[arg(long)]
        base: String,

        /// Corpus to render, relative to the repo root.
        #[arg(long, default_value = "docs")]
        corpus: String,

        /// Keep the capture directories (and, on a clean run, the
        /// throwaway `--base` worktree) instead of cleaning them up. A
        /// failing run always leaves its captures behind regardless of
        /// this flag.
        #[arg(long)]
        keep: bool,
    },

    /// Stage doc-example projects into the docs site for `.embed-example-iframe`.
    ///
    /// Renders each project listed in `examples/manifest.yml` with `q2` and
    /// copies its static output (`*.html` + `*_files/`) into
    /// `docs/examples/<entry>/`, where the docs `.embed-example-iframe`
    /// placeholders point. The staged output is generated and gitignored —
    /// regenerate with this command; never commit it. See bd-z1smhvuo.
    StageDocExamples {
        /// Build and render with the release-profile `q2`.
        #[arg(long)]
        release: bool,
    },

    /// Clone a seed checkout's `target/` into another checkout.
    ///
    /// Copies `target/` from a checkout that was built from scratch (the seed) using copy-on-write
    /// file clones, and aligns source mtimes with the seed, so
    /// the next build recompiles only what differs from the seed or embeds
    /// files from outside its own package.
    /// Needs APFS or a reflink-capable Linux filesystem (bd-brei3r4s).
    SeedTarget {
        /// The seed checkout to clone from.
        #[arg(long, env = seed_target::SEED_ENV, value_name = "PATH")]
        from: Option<std::path::PathBuf>,

        /// The checkout to seed; defaults to the current one. Running this
        /// from the seed with `--to` seeds a checkout before its first
        /// build, so nothing has to be replaced.
        #[arg(long, value_name = "PATH")]
        to: Option<std::path::PathBuf>,

        /// Delete the destination's existing build trees first.
        #[arg(long)]
        replace: bool,

        /// Copy in full where a copy-on-write clone is not possible.
        #[arg(long)]
        allow_copy: bool,
    },

    /// Fail if a test skipped itself for a reason the allowlist does not permit.
    ///
    /// Reads the skip ledger that tests append to (`QUARTO_SKIP_LEDGER`) and
    /// fails on any `gate=<id>` line whose id is not in the allowlist. CI runs
    /// it after nextest.
    CheckSkipLedger {
        /// The ledger file (`QUARTO_SKIP_LEDGER`); a missing file is an empty ledger.
        ledger: std::path::PathBuf,

        /// An allowlist of gates whose skips are permitted. Repeat it to combine several;
        /// the gates of every list are allowed.
        #[arg(long, default_value = check_skip_ledger::DEFAULT_ALLOWLIST)]
        allowlist: Vec<std::path::PathBuf>,
    },

    /// Build a disposable copy of the TeX tree for the tests that install or
    /// remove packages, and optionally run them against it.
    ///
    /// With no arguments after `--`: create a copy and print `TINYTEX_DIR=` and
    /// `TINYTEX_SANDBOX_NONCE=` lines to export. With arguments: create a copy,
    /// run `cargo nextest run <args>` against it with `QUARTO_REQUIRE_SANDBOX=1`,
    /// and delete it. See `dev-docs/tex.md`.
    TexSandbox {
        /// Leave the copy after a failing run (a passing run always deletes it).
        #[arg(long)]
        keep: bool,

        /// Delete stale copies (a crash, or a copy that was never deleted).
        #[arg(long)]
        clean: bool,

        /// Arguments for `cargo nextest run`.
        #[arg(last = true)]
        nextest_args: Vec<String>,
    },

    /// Fail if a second `cargo build --bin q2` recompiles anything.
    ///
    /// Guards against build scripts that are always stale (for example,
    /// ones watching a path that does not exist), which turn every
    /// `cargo run --bin q2` into a rebuild (bd-7xlph6ki). `cargo xtask
    /// verify` runs this after its workspace build; CI runs it with
    /// `--tests --profile ci`.
    CheckNoopRebuild {
        /// Cargo profile to build with (e.g. `ci`); defaults to `dev`.
        #[arg(long)]
        profile: Option<String>,

        /// Check the test targets nextest builds instead of `--bin q2`.
        #[arg(long)]
        tests: bool,

        /// `RUSTFLAGS` for both builds. Pass it here rather than in the
        /// environment so the xtask itself is not rebuilt with them; it
        /// must match the build that came before (CI: `-D warnings`).
        #[arg(long, allow_hyphen_values = true)]
        rustflags: Option<String>,
    },

    /// Build just the trace-viewer SPA.
    ///
    /// Faster than `build-all` when only the SPA source has changed. The
    /// resulting `trace-viewer/dist/` is picked up on the next `cargo
    /// build -p quarto-trace-server` (via `include_dir!`).
    BuildTraceViewer {},

    /// Sync configured vendored extension subtrees (port of Q1's hidden
    /// `pull-git-subtree` dev command).
    ///
    /// Fetches each subtree's remote and reconciles it into
    /// `resources/extension-subtrees/<name>/`: `git subtree add --squash`
    /// if no prior split is recorded, `git subtree pull --squash` if
    /// upstream has new commits, otherwise a no-op.
    ///
    /// Dev/test seams: `QUARTO_SUBTREE_ROOT` operates on a repo other than
    /// the real one, `--table` replaces the built-in subtree list with a
    /// JSON file.
    PullExtensionSubtree {
        /// Name of the subtree to pull. Omit or pass `all` to pull every
        /// configured subtree.
        name: Option<String>,

        /// Dev/test seam: replace the built-in subtree table with this
        /// JSON file's contents.
        #[arg(long)]
        table: Option<std::path::PathBuf>,
    },

    /// Sync the quarto-pandoc-resources subtree at resources/pandoc-resources.
    ///
    /// A sibling of pull-extension-subtree with its own source policies. See
    /// dev-docs/pandoc-resources-pull.md.
    PullPandocResources {
        /// Print what would happen and change nothing.
        #[arg(long, global = true)]
        dry_run: bool,
        #[command(subcommand)]
        mode: pull_pandoc_resources::Mode,
    },

    /// Stage the rendered docs site for `q2 docs llms` / `q2 docs serve`.
    ///
    /// Renders `docs/` and copies the whole site (HTML, assets, and the
    /// llms-txt output) plus the llms ledger into `agents-docs-dist/`,
    /// failing if the site would need network access for its content.
    /// The tree is generated and gitignored — regenerate with this
    /// command; never commit it. It is picked up on the next `cargo
    /// build --bin q2` (archived by the quarto crate's build.rs);
    /// without it the binary embeds a placeholder. See bd-hwop1zii,
    /// bd-x248xpyh.
    BuildAgentsDocs {
        /// Build and render with the release-profile `q2`.
        #[arg(long)]
        release: bool,
    },

    /// Build just the q2-preview SPA.
    ///
    /// Faster than `build-all` when only the SPA source has changed. The
    /// resulting `q2-preview-spa/dist/` is picked up on the next `cargo
    /// build -p quarto-preview` (via `include_dir!`).
    BuildQ2PreviewSpa {},

    /// Build the hub-client editor bundle for `q2 preview --ui editor`.
    ///
    /// Produces `hub-client/dist-preview-embed/` (auth off, sync server
    /// pinned to the relative `/ws`, PWA disabled) — picked up on the
    /// next `cargo build -p quarto-preview` (via `include_dir!`, with
    /// viewer-dist-identical files stripped at embed time).
    BuildHubClientEmbed {},

    /// Build the self-contained hub MCP server bundle.
    ///
    /// Produces `ts-packages/quarto-hub-mcp/dist-bundle/` (esbuild) —
    /// the artifact `q2 mcp` embeds (bd-81cfshmw). A plain `cargo
    /// build` does NOT refresh it; run this after changing
    /// quarto-hub-mcp / quarto-sync-client / quarto-automerge-schema.
    BuildHubMcpBundle {},

    /// Rebuild the vendored React ES modules under `resources/js/react/`
    /// from the workspace `node_modules` (bd-react-components-a8flgldm).
    /// Runs `build.mjs` then `check.mjs` (jsdom smoke). The files are
    /// committed and version-pinned by the Rust test suite; run this
    /// after bumping `react` / `react-dom`.
    VendorReact {},

    /// Vendored third-party assets registered in `resources/vendored.toml`
    /// (bd-xm7l). The registry itself is checked offline by `lint`.
    Vendored {
        #[command(subcommand)]
        action: VendoredAction,
    },

    /// Build the committed engine-host-node.mjs bundle (Plan 1b).
    ///
    /// Produces `ts-packages/quarto-engine-host-node/dist/engine-host-node.mjs`
    /// (esbuild, ESM, node24) — the artifact `quarto-core` embeds via
    /// `include_str!` in `engine/ts_process.rs`. A plain `cargo build`
    /// does NOT refresh it; run this after changing `quarto-engine-host-node`,
    /// `@quarto/api`, or `@quarto/types` sources.
    BuildEngineHostBundle {},

    /// Build the committed ts-bundle driver (`q2 call build-ts-extension`).
    ///
    /// Produces `ts-packages/quarto-ts-bundle/dist/ts-bundle.mjs` (rollup +
    /// plugins + wasm in one ESM file) — the artifact `quarto-core` embeds via
    /// `include_str!` in `extension/build.rs` and pipes to `node -`. A plain
    /// `cargo build` does NOT refresh it; run this after changing
    /// `quarto-ts-bundle`.
    BuildTsBundle {},

    /// Fresh-clone build orchestration.
    ///
    /// Runs the full build sequence in dependency order, serving as the source
    /// of truth for what a fresh checkout (or CI) needs to produce a working
    /// build:
    /// 1. npm install at the repo root (npm workspaces)
    /// 2. ts-packages build (dist/ for Node consumers like quarto-hub-mcp)
    /// 3. hub-client build (includes WASM)
    /// 4. trace-viewer build (if present; Phase 4.3+)
    /// 5. q2-preview-spa build (if present; q2-preview Phase A.4)
    /// 6. hub MCP bundle (q2-mcp embed artifact; bd-81cfshmw)
    /// 7. engine-host-node bundle (quarto-core embed artifact; Plan 1b)
    /// 8. ts-bundle driver (quarto-core embed artifact for build-ts-extension)
    /// 9. cargo build --workspace
    BuildAll {
        /// Skip `npm install`.
        #[arg(long)]
        skip_npm_install: bool,

        /// Skip the ts-packages build.
        #[arg(long)]
        skip_ts_packages_build: bool,

        /// Skip the hub-client build.
        #[arg(long)]
        skip_hub_build: bool,

        /// Skip the trace-viewer build.
        #[arg(long)]
        skip_trace_viewer_build: bool,

        /// Skip the q2-preview-spa build.
        #[arg(long)]
        skip_q2_preview_spa_build: bool,

        /// Skip the hub MCP bundle build.
        #[arg(long)]
        skip_hub_mcp_bundle: bool,

        /// Skip the engine-host-node bundle build.
        #[arg(long)]
        skip_engine_host_bundle: bool,

        /// Skip the ts-bundle driver build.
        #[arg(long)]
        skip_ts_bundle: bool,

        /// Skip the Rust workspace build.
        #[arg(long)]
        skip_rust_build: bool,

        /// Skip staging + embedding the docs for `q2 docs llms`.
        #[arg(long)]
        skip_agents_docs: bool,

        /// Pass `--release` to `cargo build`.
        #[arg(long)]
        release: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::DevSetup {} => dev_setup::run(),
        Command::GenExcluded { check } => gen_excluded::run(check),
        Command::GenMathSpec { check } => gen_math_spec::run(check),
        Command::Lint { verbose, quiet } => {
            let config = lint::LintConfig { verbose, quiet };
            lint::run(&config)
        }
        Command::CreateWorktree { args } => create_worktree::run(args),
        Command::BraidSnapshot {} => braid_snapshot::run(),
        Command::CheckFeatureSets { profile } => check_feature_sets::run(profile.as_deref()),
        Command::SwitchTask {
            beads_id,
            from,
            slug,
            no_claim,
        } => switch_task::run(switch_task::Args {
            beads_id,
            from,
            slug,
            no_claim,
        }),
        Command::Test {
            deny_warnings,
            args,
        } => {
            let rustflags = if deny_warnings {
                Some("-D warnings")
            } else {
                None
            };
            test::run(&args, rustflags)
        }
        Command::TsTest {
            grammar,
            rebuild,
            test_args,
        } => tree_sitter::run_ts_test(tree_sitter::TsTestArgs {
            grammar,
            rebuild,
            test_args,
        }),
        Command::Verify {
            skip_rust_build,
            skip_rust_tests,
            skip_ts_packages_build,
            skip_hub_build,
            skip_hub_tests,
            skip_trace_viewer_build,
            skip_trace_viewer_tests,
            skip_treesitter_tests,
            skip_treesitter_crlf_tests,
            skip_shared_package_tests,
            skip_q2_preview_spa_build,
            skip_hub_mcp_tests,
            skip_css_lint,
            skip_pypi_tests,
            skip_claude_notes_render,
            skip_feature_sets,
            e2e,
            no_deny_warnings,
        } => {
            let config = verify::VerifyConfig {
                skip_rust_build,
                skip_rust_tests,
                skip_ts_packages_build,
                skip_hub_build,
                skip_hub_tests,
                skip_trace_viewer_build,
                skip_trace_viewer_tests,
                skip_treesitter_tests,
                skip_treesitter_crlf_tests,
                skip_shared_package_tests,
                skip_q2_preview_spa_build,
                skip_hub_mcp_tests,
                skip_css_lint,
                skip_pypi_tests,
                skip_claude_notes_render,
                skip_feature_sets,
                include_e2e: e2e,
                no_deny_warnings,
            };
            verify::run(&config)
        }
        Command::PandocCheck {} => pandoc_check::run(),
        Command::PandocResourcesLag { action } => pandoc_resources_lag::run(action),
        Command::CapturePandocGoldens {} => capture_pandoc_goldens::run(),
        Command::CaptureDashboardGoldens { quarto, only } => {
            capture_dashboard_goldens::run(&capture_dashboard_goldens::Options { quarto, only })
        }
        Command::CaptureExtensionFacts { quarto, fixtures } => {
            capture_extension_facts::run(&capture_extension_facts::Options { quarto, fixtures })
        }
        Command::CapturePandocRecordings {
            out_dir,
            only,
            smoke,
        } => match (smoke, out_dir) {
            (Some(smoke), Some(out)) => capture_smoke::run(&smoke, &out),
            (_, out_dir) => capture_pandoc_recordings::run(out_dir, only),
        },
        Command::CaptureImportRecordings { action } => {
            capture_import_recordings::run(matches!(action, Some(CaptureImportAction::Generate)))
        }
        Command::RenderCorpusDiff { base, corpus, keep } => {
            render_corpus_diff::run(render_corpus_diff::Args { base, corpus, keep })
        }
        Command::BuildAgentsDocs { release } => build_agents_docs::run(release),
        Command::StageDocExamples { release } => stage_doc_examples::run(release),
        Command::SeedTarget {
            from,
            to,
            replace,
            allow_copy,
        } => seed_target::run(seed_target::Args {
            from,
            to,
            replace,
            allow_copy,
        }),
        Command::CheckNoopRebuild {
            profile,
            tests,
            rustflags,
        } => check_noop_rebuild::run(profile.as_deref(), tests, rustflags.as_deref()),
        Command::CheckSkipLedger { ledger, allowlist } => {
            check_skip_ledger::run(&ledger, &allowlist)
        }
        Command::TexSandbox {
            keep,
            clean,
            nextest_args,
        } => tex_sandbox::run(tex_sandbox::Args {
            keep,
            clean,
            nextest_args,
        }),
        Command::BuildTraceViewer {} => build_trace_viewer::run(),
        Command::PullExtensionSubtree { name, table } => {
            pull_extension_subtree::run(pull_extension_subtree::Args { name, table })
        }
        Command::PullPandocResources { dry_run, mode } => pull_pandoc_resources::run(mode, dry_run),
        Command::BuildQ2PreviewSpa {} => build_q2_preview_spa::run(),
        Command::BuildHubClientEmbed {} => build_hub_client_embed::run(),
        Command::BuildHubMcpBundle {} => build_hub_mcp_bundle::run(),
        Command::VendorReact {} => vendor_react::run(),
        Command::Vendored {
            action: VendoredAction::Outdated { json, id, group },
        } => vendored::outdated::run(vendored::outdated::Args { json, id, group }),
        Command::BuildEngineHostBundle {} => build_engine_host_bundle::run(),
        Command::BuildTsBundle {} => build_ts_bundle::run(),
        Command::BuildAll {
            skip_npm_install,
            skip_ts_packages_build,
            skip_hub_build,
            skip_trace_viewer_build,
            skip_q2_preview_spa_build,
            skip_hub_mcp_bundle,
            skip_engine_host_bundle,
            skip_ts_bundle,
            skip_rust_build,
            skip_agents_docs,
            release,
        } => {
            let config = build_all::BuildAllConfig {
                skip_agents_docs,
                skip_npm_install,
                skip_ts_packages_build,
                skip_hub_build,
                skip_trace_viewer_build,
                skip_q2_preview_spa_build,
                skip_hub_mcp_bundle,
                skip_engine_host_bundle,
                skip_ts_bundle,
                skip_rust_build,
                release,
            };
            build_all::run(&config)
        }
    }
}
