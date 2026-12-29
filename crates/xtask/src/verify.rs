//! Verify command - Full project verification.
//!
//! Runs all build and test steps to ensure the entire project is healthy,
//! matching the CI environment as closely as possible:
//! 0. Preflight: the `node` on PATH satisfies `engines.node` (see
//!    `node_version.rs`; skipped only when every npm-driven step is off)
//! 1. Run custom lint checks, hub-client `lint:css` and `lint:embed-contracts`, the quarto2 PyPI
//!    packaging tests (`packaging/pypi/tests`), and clippy
//! 2. Check Rust formatting (cargo fmt --check)
//! 3. Build all Rust crates (warnings denied, matching CI), then check pampa
//!    under its consumers' no-default feature sets (`check_feature_sets.rs`)
//!    and render claude-notes with `q2 render --strict` (both matching CI's
//!    test-suite steps)
//! 4. Test tree-sitter grammars
//! 5. Run all Rust tests (warnings denied, matching CI)
//! 6. Build ts-packages workspaces + quarto-hub-mcp smoke check
//!    (bd-6rczoll3 — see `ts_packages.rs`), and typecheck / test / build
//!    the VS Code extension (`editors/vscode`)
//! 7. Build hub-client (including WASM)
//! 8. Run hub-client tests
//! 9. Build trace-viewer SPA
//! 10. Run trace-viewer tests
//! 11. Run shared workspace-package tests (@quarto/preview-renderer +
//!     @quarto/preview-runtime, both unit and integration)
//! 12. Run hub MCP package tests (quarto-sync-client + quarto-hub-mcp,
//!     including the q2-mcp bundle smoke test)
//! 13. Build q2-preview-spa placeholder
//! 14. q2-preview-spa Playwright E2E (only when --e2e is set; its preflight
//!     fails without a TeX engine or `rsvg-convert`, since the TeX spec would
//!     otherwise skip)
//! 15. Build both editor profiles and run static local-editor E2E (only --e2e)

use anyhow::{Context, Result, bail};

use crate::lint;
use crate::test;

const TOTAL_STEPS: u32 = 15;

/// The hub-client CSS lint, exactly as CI's `Lint hub-client CSS` step in
/// `.github/workflows/ts-test-suite.yml` runs it (from the repo root, via the
/// npm workspace). Kept as a constant so a test can hold the two in sync.
/// `--if-present` matters: `-w hub-client` also matches the nested
/// `hub-client/vscode-sync-experiment` workspace, which has no `lint:css`
/// script; without the flag npm 11 errors after the clean hub-client run.
const CSS_LINT_ARGS: [&str; 5] = ["run", "lint:css", "-w", "hub-client", "--if-present"];
const EMBED_CONTRACT_LINT_ARGS: [&str; 5] = [
    "run",
    "lint:embed-contracts",
    "-w",
    "hub-client",
    "--if-present",
];

/// The interpreter args of CI's quarto2 PyPI packaging test step in
/// `.github/workflows/pypi-package.yml` (bd-2p7dwmqe). Stdlib only, offline,
/// a couple of seconds. Kept as a constant so a test can hold the two in sync.
const PYPI_TEST_ARGS: [&str; 6] = [
    "-I",
    "-m",
    "unittest",
    "discover",
    "-s",
    "packaging/pypi/tests",
];

/// `python3` on Unix; Windows installs from python.org provide only `python`.
const PYTHON: &str = if cfg!(windows) { "python" } else { "python3" };

/// The q2 args of CI's `Render claude-notes (warnings are errors)` step in
/// `.github/workflows/test-suite.yml`. Kept as a constant so a test can hold
/// the two in sync (bd-zn87vwi8).
const CLAUDE_NOTES_RENDER_ARGS: [&str; 3] = ["render", "--strict", "claude-notes"];

const LOCAL_EDITOR_BUILD_ARGS: [&str; 2] = ["run", "build:editor-profiles"];
const LOCAL_EDITOR_E2E_ARGS: [&str; 2] = ["run", "test:e2e:local-editor"];
const LOCAL_EDITOR_SANDBOX_URL: &str = "http://127.0.0.1:5181/";
const LOCAL_EDITOR_HARNESS_ENV: [(&str, &str); 1] =
    [("Q2_LOCAL_EDITOR_SANDBOX_URL", LOCAL_EDITOR_SANDBOX_URL)];

/// Configuration for the verify command.
#[derive(Default)]
pub struct VerifyConfig {
    /// Skip Rust build step.
    pub skip_rust_build: bool,
    /// Skip Rust tests.
    pub skip_rust_tests: bool,
    /// Skip the ts-packages build + quarto-hub-mcp smoke check.
    pub skip_ts_packages_build: bool,
    /// Skip hub-client build.
    pub skip_hub_build: bool,
    /// Skip hub-client tests.
    pub skip_hub_tests: bool,
    /// Skip trace-viewer build.
    pub skip_trace_viewer_build: bool,
    /// Skip trace-viewer tests.
    pub skip_trace_viewer_tests: bool,
    /// Skip tree-sitter grammar tests.
    pub skip_treesitter_tests: bool,
    /// Skip the CRLF parity run of tree-sitter grammar tests.
    pub skip_treesitter_crlf_tests: bool,
    /// Skip the shared preview-renderer + preview-runtime tests.
    pub skip_shared_package_tests: bool,
    /// Skip the q2-preview-spa placeholder build.
    pub skip_q2_preview_spa_build: bool,
    /// Skip the quarto-sync-client + quarto-hub-mcp package tests.
    pub skip_hub_mcp_tests: bool,
    /// Skip the hub-client CSS lint (`npm run lint:css`).
    pub skip_css_lint: bool,
    /// Skip the quarto2 PyPI packaging tests.
    pub skip_pypi_tests: bool,
    /// Skip the strict claude-notes render (`q2 render --strict claude-notes`).
    pub skip_claude_notes_render: bool,
    /// Skip the pampa consumer feature-set check (`check-feature-sets`).
    pub skip_feature_sets: bool,
    /// Run hub-client e2e tests (slower, requires browser).
    pub include_e2e: bool,
    /// Do not deny warnings (allows them during iteration).
    pub no_deny_warnings: bool,
}

/// Whether step 1 runs the hub-client CSS lint. Deliberately independent of
/// `skip_hub_build`: a CSS-only change verified with `--skip-hub-build` is
/// exactly the case that slipped past the local gate in PR #667
/// (bd-4bu7vwi5).
fn runs_css_lint(config: &VerifyConfig) -> bool {
    !config.skip_css_lint
}

/// Whether step 3 renders claude-notes. Off under `--skip-rust-build` too:
/// the render goes through `cargo run`, which would otherwise build the q2
/// the caller asked not to build.
fn runs_claude_notes_render(config: &VerifyConfig) -> bool {
    !config.skip_claude_notes_render && !config.skip_rust_build
}

/// Whether step 3 checks pampa's consumer feature sets. Off under
/// `--skip-rust-build` too, like the claude-notes render: a caller skipping
/// the Rust build has opted out of compiling Rust.
fn runs_feature_set_check(config: &VerifyConfig) -> bool {
    !config.skip_feature_sets && !config.skip_rust_build
}

/// Whether any npm-driven step is enabled, so the Node preflight has
/// something to protect. Must list every step that shells out to `npm` or
/// `node`; a step missing here can run under a mismatched Node unannounced.
fn needs_node(config: &VerifyConfig) -> bool {
    config.include_e2e
        || runs_css_lint(config)
        || !(config.skip_ts_packages_build
            && config.skip_hub_build
            && config.skip_hub_tests
            && config.skip_trace_viewer_build
            && config.skip_trace_viewer_tests
            && config.skip_shared_package_tests
            && config.skip_q2_preview_spa_build
            && config.skip_hub_mcp_tests)
}

/// The Pandoc-hybrid `L`-tier tests in `quarto-core` (Task 7, P4) are part
/// of `cargo nextest run --workspace`, so they need pandoc whenever Rust
/// tests run at all.
fn needs_pandoc(config: &VerifyConfig) -> bool {
    !config.skip_rust_tests
}

/// The pandoc preflight's gate logic, pure and unit-testable: `found` is
/// `pandoc --version`'s stdout (or `None` if the subprocess couldn't be
/// spawned at all). Mirrors `quarto_core::pandoc_filters::version::gate`,
/// but duplicated rather than imported — `xtask` cannot depend on
/// `quarto-core` (a large crate; `xtask` is meant to build fast) — see
/// `crates/quarto-core/src/pandoc_filters/version.rs`'s own doc comment on
/// this same tradeoff.
fn pandoc_preflight(found: Option<&str>) -> Result<()> {
    let floor = crate::dev_setup::PANDOC_HYBRID_MIN_VERSION;
    match found {
        None => bail!(
            "pandoc not found on PATH. The Pandoc-hybrid `L`-tier tests in `quarto-core` \
             require it (floor {}.{}). Install from https://pandoc.org/installing.html",
            floor.0,
            floor.1
        ),
        Some(version_str) => {
            if crate::dev_setup::pandoc_version_at_least(version_str, floor.0, floor.1) {
                Ok(())
            } else {
                let first_line = version_str.lines().next().unwrap_or("unknown version");
                bail!(
                    "{first_line} detected, but the Pandoc-hybrid `L`-tier tests in \
                     `quarto-core` require {}.{}+. Update from \
                     https://pandoc.org/installing.html",
                    floor.0,
                    floor.1
                )
            }
        }
    }
}

/// The nextest env a TeX preflight outcome adds. `Require` sets
/// `QUARTO_REQUIRE_TEX=1`, as CI does, so a broken install fails instead of
/// skipping; the other outcomes add nothing.
fn tex_env(preflight: &crate::tex_tools::TexPreflight) -> Vec<(&'static str, &'static str)> {
    match preflight {
        crate::tex_tools::TexPreflight::Require => vec![("QUARTO_REQUIRE_TEX", "1")],
        _ => Vec::new(),
    }
}

/// The nextest env the Typst preflight adds: `QUARTO_REQUIRE_TYPST=1`, as CI does, when
/// `typst` is on `PATH`, so a broken install fails instead of skipping.
fn typst_env(found: bool) -> Vec<(&'static str, &'static str)> {
    if found {
        vec![("QUARTO_REQUIRE_TYPST", "1")]
    } else {
        Vec::new()
    }
}

/// Run the verify command.
pub fn run(config: &VerifyConfig) -> Result<()> {
    let project_root = find_project_root()?;

    // Deny warnings through cargo's `build.warnings`, not RUSTFLAGS, so every
    // step below shares one build cache with a plain `cargo build` /
    // `cargo nextest run` (see `crate::util::deny_warnings`).
    let deny_warnings = !config.no_deny_warnings;

    // Preflight: Node toolchain. Every npm-driven step below (the css lint
    // in step 1, then 6–14) runs whatever `node` is first on PATH, and the
    // repo pins a Node major in `engines.node` / `.nvmrc`. Drift surfaces
    // late and misleadingly (23 unrelated-looking vitest failures under Node
    // 26 — bd-lh30hlvd), so check first: a mismatch fails in seconds, before
    // the Rust build, with the cause named. Nothing to check when every
    // npm-driven step is disabled.
    println!("\n━━━ Preflight: Node toolchain ━━━\n");
    if needs_node(config) {
        crate::node_version::preflight_verify(&project_root)?;
    } else {
        println!("  (skipped — every npm-driven step is disabled)");
    }

    // Preflight: pandoc toolchain. The Pandoc-hybrid `L`-tier tests in
    // `quarto-core` (P4) hard-panic if pandoc is absent or below the floor,
    // but only once nextest reaches them deep into step 5 — check first, so
    // a missing/stale pandoc fails in seconds with the cause named, exactly
    // like the Node preflight above.
    println!("\n━━━ Preflight: pandoc toolchain ━━━\n");
    if needs_pandoc(config) {
        let version_output = std::process::Command::new("pandoc")
            .arg("--version")
            .output();
        let stdout = version_output
            .as_ref()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        pandoc_preflight(stdout.as_deref())?;
        println!("  pandoc — suitable version detected");
    } else {
        println!("  (skipped — Rust tests are disabled)");
    }

    // Preflight: TeX toolset (plan 6.1). Unlike pandoc a missing TeX never fails: a
    // contributor working elsewhere does not need TeX. An invalid `TINYTEX_DIR` does fail,
    // because the compile and the test gate report it as an error. With a complete toolset
    // the nextest run below sets QUARTO_REQUIRE_TEX=1, as CI does; otherwise it
    // warns and the TeX tests skip, so a green run here is looser than CI.
    println!("\n━━━ Preflight: TeX toolset ━━━\n");
    let tex_preflight = crate::tex_tools::classify(crate::tex_tools::detect()?);
    match &tex_preflight {
        crate::tex_tools::TexPreflight::Require => {
            println!(
                "  TeX engine, tectonic, rsvg-convert and context found — TeX tests are required"
            );
        }
        crate::tex_tools::TexPreflight::Partial { missing } => println!(
            "  Warning: {} not found. The TeX tests that need them skip, so a green run \
             here is looser than CI (which requires them).",
            missing.join(" and ")
        ),
        crate::tex_tools::TexPreflight::Absent => println!(
            "  Warning: no TeX engine found (looked in {}). The TeX tests skip, so a green \
             run here is looser than CI (which requires TeX).",
            crate::tex_tools::searched_places()
        ),
    }

    // Preflight: Typst (plan 8.1). Like TeX, a missing `typst` never fails: a contributor
    // working elsewhere does not need it. With `typst` found the nextest run below sets
    // QUARTO_REQUIRE_TYPST=1, as CI does; otherwise the Typst tests skip visibly.
    println!("\n━━━ Preflight: Typst ━━━\n");
    let typst_found = crate::tex_tools::typst_on_path();
    if typst_found {
        println!("  typst found — Typst tests are required");
    } else {
        println!(
            "  Warning: typst not found on PATH. The Typst tests skip, so a green run here is \
             looser than CI (which requires typst)."
        );
    }

    // Preflight: TeX for the e2e specs (plan 6.11). Stricter than the TeX
    // preflight above: the CLI TeX render spec skips when TeX is missing, so
    // only failing here makes a green `--e2e` mean it ran. CI's counterpart
    // is the "Check TeX tooling" step of q2-preview-spa-e2e.yml.
    if config.include_e2e {
        println!("\n━━━ Preflight: TeX for the e2e specs ━━━\n");
        crate::tex_tools::e2e_preflight(crate::tex_tools::detect()?)?;
        println!("  TeX engine and rsvg-convert found");
    }

    // Step 1: Custom lint checks + hub-client css lint + clippy gate
    {
        println!(
            "\n━━━ Step 1/{}: Running custom lints + hub-client lints + clippy ━━━\n",
            TOTAL_STEPS
        );
        let lint_config = lint::LintConfig {
            verbose: false,
            quiet: false,
        };
        lint::run_check(&lint_config)?;

        // hub-client CSS lint (design-system.md's token / logical-property
        // rules). CI runs it right after `npm ci`, before the WASM build;
        // it takes ~0.2 s, so it belongs with the fail-fast lints rather
        // than the hub-client leg. Added after PR #667 passed the whole
        // local gate and failed CI on a `margin-left: 0` (bd-4bu7vwi5).
        if runs_css_lint(config) {
            println!("  ↳ hub-client lint:css...");
            run_command(
                "npm",
                &CSS_LINT_ARGS,
                &project_root,
                false,
                "hub-client lint:css failed (see hub-client/design-system.md)",
            )?;
            println!("  ✓ hub-client lint:css clean");
            println!("  ↳ hub-client lint:embed-contracts...");
            run_command(
                "npm",
                &EMBED_CONTRACT_LINT_ARGS,
                &project_root,
                false,
                "hub-client embed-contract lint failed",
            )?;
            println!("  ✓ hub-client lint:embed-contracts clean");
        } else {
            println!("  ↳ Skipping hub-client lint:css and lint:embed-contracts");
        }

        // quarto2 PyPI packaging tests (bd-2p7dwmqe): pure-Python, stdlib
        // only, no network, so they belong with the fail-fast checks.
        if !config.skip_pypi_tests {
            println!("  ↳ PyPI packaging tests...");
            run_command(
                PYTHON,
                &PYPI_TEST_ARGS,
                &project_root,
                false,
                "PyPI packaging tests failed (packaging/pypi/tests)",
            )?;
            println!("  ✓ PyPI packaging tests pass");
        } else {
            println!("  ↳ Skipping PyPI packaging tests");
        }

        // Clippy gate (matches the CI step in test-suite.yml). The workspace
        // policy lives in the root Cargo.toml `[workspace.lints.clippy]` table;
        // denying warnings (unless --no-deny-warnings) makes any lint a failure.
        // Skipped together with the Rust build, since it is a compile pass.
        if !config.skip_rust_build {
            // No `-- -D warnings`: `build.warnings` denies clippy lints too,
            // and leaves the clippy cache shared with a plain `cargo clippy`.
            run_command(
                "cargo",
                &["clippy", "--workspace", "--all-targets"],
                &project_root,
                deny_warnings,
                "Clippy found issues (fix them or add a justified #[allow])",
            )?;
        }
        println!("✓ Custom lints + clippy complete");
    }

    // Step 2: Check Rust formatting
    {
        println!(
            "\n━━━ Step 2/{}: Checking Rust formatting ━━━\n",
            TOTAL_STEPS
        );
        run_command(
            "cargo",
            &["fmt", "--check"],
            &project_root,
            false,
            "Rust formatting check failed (run `cargo fmt` to fix)",
        )?;
        println!("✓ Rust formatting check complete");
    }

    // Step 3: Build Rust workspace
    if !config.skip_rust_build {
        println!(
            "\n━━━ Step 3/{}: Building Rust workspace{} ━━━\n",
            TOTAL_STEPS,
            if deny_warnings {
                " (warnings denied)"
            } else {
                ""
            }
        );
        // On Windows, Cargo cannot re-link target/debug/xtask.exe while the
        // currently-running xtask holds a file lock on it. Linux/macOS
        // tolerate overwriting a running binary.
        #[cfg(windows)]
        let build_args: &[&str] = &["build", "--workspace", "--exclude", "xtask"];
        #[cfg(not(windows))]
        let build_args: &[&str] = &["build", "--workspace"];

        run_command(
            "cargo",
            build_args,
            &project_root,
            deny_warnings,
            "Rust build failed",
        )?;

        // On Windows we excluded xtask above; `cargo check -p xtask` still
        // gives xtask the deny-warnings pass without relinking the running
        // exe (cargo check doesn't produce a binary). This keeps xtask
        // validated even under `cargo xtask verify --skip-rust-tests`.
        #[cfg(windows)]
        run_command(
            "cargo",
            &["check", "-p", "xtask"],
            &project_root,
            deny_warnings,
            "xtask check failed",
        )?;

        println!("✓ Rust build complete");
    } else {
        println!("\n━━━ Step 3/{}: Skipping Rust build ━━━\n", TOTAL_STEPS);
    }

    // The wasm crates build pampa with `default-features = false` outside
    // the workspace, so the build above never compiles their feature sets; a
    // gating mistake there first failed the v0.34.0 release (bd-yt3x1gwk).
    // Warnings are denied the same way as in the build.
    if runs_feature_set_check(config) {
        println!("  ↳ pampa consumer feature sets (check-feature-sets)...");
        crate::check_feature_sets::check(&project_root, None, deny_warnings)?;
    } else {
        let reason = if config.skip_rust_build {
            "--skip-rust-build"
        } else {
            "--skip-feature-sets"
        };
        println!("  ↳ Skipping pampa feature-set check ({})", reason);
    }

    // claude-notes is a q2 website, and CI renders it with `--strict`
    // (test-suite.yml, bd-7v3trpxn), so a note that fails to parse or warns
    // fails the PR. Nearly every branch adds a plan note, so run it here,
    // right after the build that produced q2 and before the long test
    // steps: a note typo fails in seconds (bd-zn87vwi8). `cargo run`
    // is link-only here: nothing about denying warnings changes a fingerprint
    // (a differing RUSTFLAGS once rebuilt the whole tree in CI, PR #809).
    if runs_claude_notes_render(config) {
        println!("  ↳ claude-notes render (q2 render --strict claude-notes)...");
        let mut render_args = vec!["run", "--bin", "q2", "--"];
        render_args.extend_from_slice(&CLAUDE_NOTES_RENDER_ARGS);
        run_command(
            "cargo",
            &render_args,
            &project_root,
            deny_warnings,
            "claude-notes render failed (see claude-notes/instructions/writing-notes.md)",
        )?;
        println!("  ✓ claude-notes render clean");
    } else {
        let reason = if config.skip_rust_build {
            "--skip-rust-build"
        } else {
            "--skip-claude-notes-render"
        };
        println!("  ↳ Skipping claude-notes render ({})", reason);
    }

    // A second `cargo build --bin q2` must be a no-op: an always-stale
    // build script turns every `cargo run --bin q2` into a rebuild
    // (bd-7xlph6ki). CI runs the same check in test-suite.yml.
    if !config.skip_rust_build {
        println!("  ↳ no-op rebuild check (cargo xtask check-noop-rebuild)...");
        crate::check_noop_rebuild::run(None, false, deny_warnings)?;
    }

    // Step 4: Tree-sitter grammar tests
    if !config.skip_treesitter_tests {
        println!(
            "\n━━━ Step 4/{}: Testing tree-sitter grammars ━━━\n",
            TOTAL_STEPS
        );
        // Pin the compiled-grammar cache to this checkout; the default
        // ~/.cache/tree-sitter/lib is shared by every checkout (bd-agsgrbfn).
        let ts_dir = crate::tree_sitter::Grammar::Qmd.dir(&project_root);
        let status = crate::tree_sitter::command(&crate::tree_sitter::libdir(&project_root))
            .arg("test")
            .current_dir(&ts_dir)
            .status()
            .context("Failed to run tree-sitter test")?;
        if !status.success() {
            bail!("Tree-sitter grammar tests failed");
        }
        println!("✓ Tree-sitter grammar tests complete");

        if !config.skip_treesitter_crlf_tests {
            println!("\n  ↳ Re-running with CRLF line endings...");
            crate::treesitter_crlf::run_parity_check(&ts_dir)
                .context("Tree-sitter CRLF parity check failed")?;
            println!("  ✓ CRLF parity check complete");
        } else {
            println!("\n  ↳ Skipping CRLF parity check");
        }
    } else {
        println!(
            "\n━━━ Step 4/{}: Skipping tree-sitter grammar tests ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 5: Run Rust tests
    if !config.skip_rust_tests {
        println!(
            "\n━━━ Step 5/{}: Running Rust tests{} ━━━\n",
            TOTAL_STEPS,
            if deny_warnings {
                " (warnings denied)"
            } else {
                ""
            }
        );
        let nextest_args = test::nextest_base_args();
        let nextest_refs: Vec<&str> = nextest_args.iter().map(|s| s.as_str()).collect();
        run_command_with_env(
            "cargo",
            &nextest_refs,
            &project_root,
            deny_warnings,
            &[tex_env(&tex_preflight), typst_env(typst_found)].concat(),
            "Rust tests failed",
        )?;
        println!("✓ Rust tests complete");
    } else {
        println!("\n━━━ Step 5/{}: Skipping Rust tests ━━━\n", TOTAL_STEPS);
    }

    // Step 6: Build ts-packages workspaces + quarto-hub-mcp smoke check
    //
    // The ts-packages `dist/` output is consumed at runtime only by Node
    // consumers — concretely the quarto-hub-mcp server, which resolves
    // workspace imports via the `"import": "./dist/index.js"` export
    // condition. hub-client bundles these packages from source, so no
    // other step builds them (bd-6rczoll3).
    let ts_workspaces = crate::ts_packages::workspace_paths(&project_root);
    if !config.skip_ts_packages_build && !ts_workspaces.is_empty() {
        println!(
            "\n━━━ Step 6/{}: Building ts-packages workspaces ━━━\n",
            TOTAL_STEPS
        );
        let mut npm_args: Vec<&str> = vec!["run", "build", "--if-present"];
        for workspace in &ts_workspaces {
            npm_args.push("-w");
            npm_args.push(workspace);
        }
        run_command(
            "npm",
            &npm_args,
            &project_root,
            false,
            "ts-packages build failed",
        )?;

        // Smoke check: `--help` exits 0 only after the entire ESM graph
        // links, so a missing/stale dependency dist (the failure mode that
        // kills the MCP server with ERR_MODULE_NOT_FOUND) fails verify
        // instead of the next MCP session.
        if ts_workspaces.iter().any(|w| w.ends_with("quarto-hub-mcp")) {
            let mcp_entry = project_root.join("ts-packages/quarto-hub-mcp/dist/index.js");
            if !mcp_entry.is_file() {
                bail!(
                    "ts-packages build did not produce {} — quarto-hub-mcp's build script is broken",
                    mcp_entry.display()
                );
            }
            println!(
                "\n  ↳ Smoke-checking quarto-hub-mcp module graph (node dist/index.js --help)..."
            );
            let mcp_entry_str = mcp_entry.to_string_lossy();
            run_command(
                "node",
                &[mcp_entry_str.as_ref(), "--help"],
                &project_root,
                false,
                "quarto-hub-mcp smoke check failed (module graph did not load)",
            )?;
            println!("  ✓ quarto-hub-mcp module graph loads");
        }
        println!("✓ ts-packages build complete");

        // The VS Code extension (editors/vscode, bd-xnpyb2vv) rides along:
        // typecheck, unit tests and bundle are a few seconds, and CI's
        // vscode-extension.yml runs the same three.
        if project_root.join("editors/vscode/package.json").is_file() {
            println!("\n  ↳ VS Code extension (quarto2-vscode): typecheck, test, build...");
            for (script, what) in [
                ("typecheck", "typecheck"),
                ("test", "unit tests"),
                ("build", "build"),
            ] {
                run_command(
                    "npm",
                    &["run", script, "-w", "quarto2-vscode"],
                    &project_root,
                    false,
                    &format!("quarto2-vscode {what} failed"),
                )?;
            }
            println!("  ✓ quarto2-vscode typecheck, tests and build pass");
        }
    } else if ts_workspaces.is_empty() {
        println!(
            "\n━━━ Step 6/{}: ts-packages/ not present, skipping ━━━\n",
            TOTAL_STEPS
        );
    } else {
        println!(
            "\n━━━ Step 6/{}: Skipping ts-packages build ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 7: Build hub-client (includes WASM)
    let hub_client_dir = project_root.join("hub-client");
    if !config.skip_hub_build {
        println!(
            "\n━━━ Step 7/{}: Building hub-client (includes WASM) ━━━\n",
            TOTAL_STEPS
        );
        run_command(
            "npm",
            &["run", "build:all"],
            &hub_client_dir,
            false,
            "hub-client build failed",
        )?;
        println!("✓ hub-client build complete");
    } else {
        println!(
            "\n━━━ Step 7/{}: Skipping hub-client build ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 8: Run hub-client tests
    if !config.skip_hub_tests {
        let test_script = if config.include_e2e {
            "test:all"
        } else {
            "test:ci"
        };
        println!(
            "\n━━━ Step 8/{}: Running hub-client tests ({}) ━━━\n",
            TOTAL_STEPS, test_script
        );
        // The real-wasm pandoc-host tests need the pinned pandoc.wasm (verified
        // download, cached) and the semantic output comparer; --require makes a
        // missing asset a failure here, as in CI.
        run_command(
            "node",
            &["../scripts/fetch-pandoc-wasm.mjs", "--require"],
            &hub_client_dir,
            false,
            "fetching pandoc.wasm failed",
        )?;
        run_command(
            "cargo",
            &["build", "-p", "quarto-output-extract"],
            &project_root,
            false,
            "building quarto-output-extract failed",
        )?;
        run_command(
            "npm",
            &["run", test_script],
            &hub_client_dir,
            false,
            "hub-client tests failed",
        )?;
        println!("✓ hub-client tests complete");
    } else {
        println!(
            "\n━━━ Step 8/{}: Skipping hub-client tests ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 9: Build trace-viewer SPA
    let trace_viewer_dir = project_root.join("trace-viewer");
    let have_trace_viewer = trace_viewer_dir.join("package.json").is_file();
    if !config.skip_trace_viewer_build && have_trace_viewer {
        println!(
            "\n━━━ Step 9/{}: Building trace-viewer SPA ━━━\n",
            TOTAL_STEPS
        );
        run_command(
            "npm",
            &["run", "build"],
            &trace_viewer_dir,
            false,
            "trace-viewer build failed",
        )?;
        println!("✓ trace-viewer build complete");
    } else if !have_trace_viewer {
        println!(
            "\n━━━ Step 9/{}: trace-viewer/ not present, skipping ━━━\n",
            TOTAL_STEPS
        );
    } else {
        println!(
            "\n━━━ Step 9/{}: Skipping trace-viewer build ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 10: Run trace-viewer tests
    if !config.skip_trace_viewer_tests && have_trace_viewer {
        println!(
            "\n━━━ Step 10/{}: Running trace-viewer tests ━━━\n",
            TOTAL_STEPS
        );
        run_command(
            "npm",
            &["test"],
            &trace_viewer_dir,
            false,
            "trace-viewer tests failed",
        )?;
        println!("✓ trace-viewer tests complete");
    } else if !have_trace_viewer {
        println!(
            "\n━━━ Step 10/{}: trace-viewer/ not present, skipping ━━━\n",
            TOTAL_STEPS
        );
    } else {
        println!(
            "\n━━━ Step 10/{}: Skipping trace-viewer tests ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 11: Run shared workspace-package tests
    //
    // These run the @quarto/preview-renderer + @quarto/preview-runtime
    // unit + integration suites. The packages were carved out of
    // hub-client in bd-hfjj; they hold the bulk of the q2-preview-format
    // code now, and changes here aren't covered by hub-client's
    // npm scripts alone.
    let preview_renderer_dir = project_root.join("ts-packages/preview-renderer");
    let preview_runtime_dir = project_root.join("ts-packages/preview-runtime");
    let have_shared_packages = preview_renderer_dir.join("package.json").is_file()
        && preview_runtime_dir.join("package.json").is_file();
    if !config.skip_shared_package_tests && have_shared_packages {
        println!(
            "\n━━━ Step 11/{}: Running shared preview-* package tests ━━━\n",
            TOTAL_STEPS
        );
        // Type-check the test files first (tsconfig.tests.json): the
        // package build excludes *.test.* from tsc and vitest only
        // transforms with esbuild, so without this leg a test harness
        // can silently drift from the interfaces it stubs — that's how
        // the s0 suite broke on main (bd-ddaqjb91).
        run_command(
            "npm",
            &["run", "typecheck:tests"],
            &preview_renderer_dir,
            false,
            "preview-renderer test typecheck failed",
        )?;
        run_command(
            "npm",
            &["run", "typecheck:tests"],
            &preview_runtime_dir,
            false,
            "preview-runtime test typecheck failed",
        )?;
        run_command(
            "npm",
            &["test"],
            &preview_renderer_dir,
            false,
            "preview-renderer unit tests failed",
        )?;
        run_command(
            "npm",
            &["run", "test:integration"],
            &preview_renderer_dir,
            false,
            "preview-renderer integration tests failed",
        )?;
        run_command(
            "npm",
            &["test"],
            &preview_runtime_dir,
            false,
            "preview-runtime tests failed",
        )?;
        // @quarto/engine-host-node: typecheck the sources and the `__type-tests__/` files
        // (bd-x3h4zjhl). CI runs the same `npm run typecheck`; nothing else compiles them.
        let engine_host_dir = project_root.join("ts-packages/quarto-engine-host-node");
        if engine_host_dir.join("package.json").is_file() {
            run_command(
                "npm",
                &["run", "typecheck"],
                &engine_host_dir,
                false,
                "engine-host-node typecheck failed",
            )?;
        }
        // @quarto/pandoc-host (host core; its real-wasm tests run in hub-client, step 8).
        let pandoc_host_dir = project_root.join("ts-packages/pandoc-host");
        if pandoc_host_dir.join("package.json").is_file() {
            run_command(
                "npm",
                &["run", "typecheck:tests"],
                &pandoc_host_dir,
                false,
                "pandoc-host test typecheck failed",
            )?;
            run_command(
                "npm",
                &["test"],
                &pandoc_host_dir,
                false,
                "pandoc-host tests failed",
            )?;
        }
        // @quarto/typst-host (typst compiler core, host phase H7). Its tests run the real typst.ts
        // wasm from node_modules and need the default fonts the fetch script caches.
        let typst_host_dir = project_root.join("ts-packages/typst-host");
        if typst_host_dir.join("package.json").is_file() {
            run_command(
                "node",
                &["scripts/fetch-pandoc-wasm.mjs", "--require"],
                &project_root,
                false,
                "fetching the typst assets failed",
            )?;
            run_command(
                "npm",
                &["run", "typecheck:tests"],
                &typst_host_dir,
                false,
                "typst-host test typecheck failed",
            )?;
            run_command(
                "npm",
                &["test"],
                &typst_host_dir,
                false,
                "typst-host tests failed",
            )?;
        }
        println!("✓ Shared package tests complete");
    } else if !have_shared_packages {
        println!(
            "\n━━━ Step 11/{}: shared preview-* packages not present, skipping ━━━\n",
            TOTAL_STEPS
        );
    } else {
        println!(
            "\n━━━ Step 11/{}: Skipping shared package tests ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 12: hub MCP package tests (bd-81cfshmw)
    //
    // quarto-sync-client + quarto-hub-mcp carry the MCP server that
    // `q2 mcp` embeds, including stdio-hygiene regression tests and the
    // bundle smoke test (which runs the esbuild bundler itself). Their
    // vitest suites spawn the tsc build (dist/index.js) and resolve
    // workspace deps through dist entries, so build in dependency
    // order first. (Step 6 typically pre-built these dists — the
    // builds here are incremental no-ops then — but this step stays
    // self-contained so --skip-ts-packages-build can't break it.)
    let schema_dir = project_root.join("ts-packages/quarto-automerge-schema");
    let sync_client_dir = project_root.join("ts-packages/quarto-sync-client");
    let hub_mcp_dir = project_root.join("ts-packages/quarto-hub-mcp");
    let have_hub_mcp = schema_dir.join("package.json").is_file()
        && sync_client_dir.join("package.json").is_file()
        && hub_mcp_dir.join("package.json").is_file();
    if !config.skip_hub_mcp_tests && have_hub_mcp {
        println!(
            "\n━━━ Step 12/{}: Running hub MCP package tests ━━━\n",
            TOTAL_STEPS
        );
        for (dir, what) in [
            (&schema_dir, "quarto-automerge-schema build"),
            (&sync_client_dir, "quarto-sync-client build"),
            (&hub_mcp_dir, "quarto-hub-mcp build"),
        ] {
            run_command(
                "npm",
                &["run", "build"],
                dir,
                false,
                &format!("{} failed", what),
            )?;
        }
        run_command(
            "npm",
            &["test"],
            &sync_client_dir,
            false,
            "quarto-sync-client tests failed",
        )?;
        run_command(
            "npm",
            &["test"],
            &hub_mcp_dir,
            false,
            "quarto-hub-mcp tests failed",
        )?;
        println!("✓ hub MCP package tests complete");
    } else if !have_hub_mcp {
        println!(
            "\n━━━ Step 12/{}: hub MCP packages not present, skipping ━━━\n",
            TOTAL_STEPS
        );
    } else {
        println!(
            "\n━━━ Step 12/{}: Skipping hub MCP package tests ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 13: Build q2-preview-spa placeholder
    //
    // The SPA is the future host of `quarto preview` (bd-kw93). Today
    // it's a skeleton — building it confirms the cross-package boundary
    // is healthy. Phase A of bd-kw93 will replace the placeholder with
    // the real wiring.
    let q2_preview_spa_dir = project_root.join("q2-preview-spa");
    let have_q2_preview_spa = q2_preview_spa_dir.join("package.json").is_file();
    if !config.skip_q2_preview_spa_build && have_q2_preview_spa {
        println!(
            "\n━━━ Step 13/{}: Building q2-preview-spa placeholder ━━━\n",
            TOTAL_STEPS
        );
        run_command(
            "npm",
            &["run", "build"],
            &q2_preview_spa_dir,
            false,
            "q2-preview-spa build failed",
        )?;
        println!("✓ q2-preview-spa build complete");
    } else if !have_q2_preview_spa {
        println!(
            "\n━━━ Step 13/{}: q2-preview-spa/ not present, skipping ━━━\n",
            TOTAL_STEPS
        );
    } else {
        println!(
            "\n━━━ Step 13/{}: Skipping q2-preview-spa build ━━━\n",
            TOTAL_STEPS
        );
    }

    // Step 14: q2-preview-spa Playwright E2E (gated on --e2e).
    //
    // The embed project drives the real editor, not its placeholder. Build
    // that bundle after the viewer SPA (its build dedupes shared files), then
    // re-embed it in q2 before any browser test starts.
    if config.include_e2e && have_q2_preview_spa {
        println!(
            "\n━━━ Step 14/{}: Running q2-preview-spa Playwright E2E ━━━\n",
            TOTAL_STEPS
        );
        run_command(
            "cargo",
            &["xtask", "build-hub-client-embed"],
            &project_root,
            false,
            "hub-client preview embed build failed",
        )?;
        run_command(
            "cargo",
            &["build", "--bin", "q2"],
            &project_root,
            false,
            "building q2 with the hub-client preview embed failed",
        )?;
        run_command(
            "npm",
            &["run", "test:e2e"],
            &q2_preview_spa_dir,
            false,
            "q2-preview-spa Playwright E2E failed",
        )?;
        println!("✓ q2-preview-spa E2E complete");
    } else {
        let reason = if !have_q2_preview_spa {
            "q2-preview-spa/ not present"
        } else {
            "--e2e not set"
        };
        println!(
            "\n━━━ Step 14/{}: Skipping q2-preview-spa Playwright E2E ({}) ━━━\n",
            TOTAL_STEPS, reason
        );
    }

    if config.include_e2e {
        println!(
            "\n━━━ Step 15/{}: Building editor profiles and running static local-editor E2E ━━━\n",
            TOTAL_STEPS
        );
        run_command_with_env(
            "npm",
            &LOCAL_EDITOR_BUILD_ARGS,
            &hub_client_dir,
            false,
            &[("Q2_LOCAL_EDITOR_SANDBOX_URL", LOCAL_EDITOR_SANDBOX_URL)],
            "editor profile build failed",
        )?;
        run_command_with_env(
            "npm",
            &LOCAL_EDITOR_E2E_ARGS,
            &hub_client_dir,
            false,
            &LOCAL_EDITOR_HARNESS_ENV,
            "static local-editor Playwright E2E failed",
        )?;
        println!("✓ Static local-editor E2E complete");
    } else {
        println!(
            "\n━━━ Step 15/{}: Skipping static local-editor E2E (--e2e not set) ━━━\n",
            TOTAL_STEPS
        );
    }

    println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("✓ All verification steps passed!");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

    Ok(())
}

/// Find the project root directory (where Cargo.toml with [workspace] lives).
pub(crate) fn find_project_root() -> Result<std::path::PathBuf> {
    let mut dir = std::env::current_dir().context("Failed to get current directory")?;

    loop {
        let cargo_toml = dir.join("Cargo.toml");
        if cargo_toml.exists() {
            let content =
                std::fs::read_to_string(&cargo_toml).context("Failed to read Cargo.toml")?;
            if content.contains("[workspace]") {
                return Ok(dir);
            }
        }

        if !dir.pop() {
            bail!("Could not find workspace root (Cargo.toml with [workspace])");
        }
    }
}

/// Run a command and check for success.
///
/// With `deny_warnings`, a child cargo fails on any warning, matching CI
/// (`crate::util::deny_warnings`).
fn run_command(
    program: &str,
    args: &[&str],
    dir: &std::path::Path,
    deny_warnings: bool,
    error_msg: &str,
) -> Result<()> {
    run_command_with_env(program, args, dir, deny_warnings, &[], error_msg)
}

/// [`run_command`] with extra environment variables for the child.
fn run_command_with_env(
    program: &str,
    args: &[&str],
    dir: &std::path::Path,
    deny_warnings: bool,
    env: &[(&str, &str)],
    error_msg: &str,
) -> Result<()> {
    // `nested_command` strips the outer `cargo xtask`'s package env vars so a
    // child cargo doesn't spuriously rebuild q2's TLS-stack closure (an
    // inherited CARGO_MANIFEST_DIR flips the `ring` build script dirty;
    // bd-awchm8w7), and on Windows runs `.cmd` shims like npm through `cmd /C`
    // so they resolve at all.
    let mut cmd = crate::util::nested_command(program);
    cmd.args(args).current_dir(dir).envs(env.iter().copied());

    crate::util::deny_warnings(&mut cmd, deny_warnings);

    let status = cmd
        .status()
        .with_context(|| format!("Failed to run {} {:?}", program, args))?;

    if !status.success() {
        bail!("{}", error_msg);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every npm-driven step disabled, css lint included.
    fn all_npm_steps_skipped() -> VerifyConfig {
        VerifyConfig {
            skip_ts_packages_build: true,
            skip_hub_build: true,
            skip_hub_tests: true,
            skip_trace_viewer_build: true,
            skip_trace_viewer_tests: true,
            skip_shared_package_tests: true,
            skip_q2_preview_spa_build: true,
            skip_hub_mcp_tests: true,
            skip_css_lint: true,
            ..VerifyConfig::default()
        }
    }

    #[test]
    fn hub_client_browser_tiers_run_in_ci_and_verify() {
        let package = include_str!("../../../hub-client/package.json");
        let test_all = package
            .lines()
            .find(|line| line.contains("\"test:all\""))
            .expect("hub-client test:all script");
        assert!(test_all.contains("npm run test:e2e"));
        assert!(test_all.contains("npm run test:harness"));

        let workflow = include_str!("../../../.github/workflows/hub-client-e2e.yml");
        assert!(workflow.contains("npx playwright test --project="));
        assert!(workflow.contains("playwright.harness.config.ts"));
    }

    #[test]
    fn preview_embed_workflow_tracks_embed_inputs() {
        let workflow = include_str!("../../../.github/workflows/q2-preview-spa-e2e.yml");
        for path in [
            "hub-client/src/**",
            "hub-client/public/**",
            "hub-client/vite.config.ts",
            "hub-client/index.html",
            "hub-client/debug.html",
            "hub-client/q2-debug.html",
            "hub-client/q2-preview.html",
            "hub-client/package.json",
            "hub-client/wasm-quarto-hub-client/**",
            "ts-packages/**",
            "crates/xtask/**",
            "crates/wasm-quarto-hub-client/**",
            "crates/quarto-build-support/**",
            "crates/quarto-wasm-embed/**",
            "resources/**",
            "scripts/**",
            "package.json",
            "package-lock.json",
            "hub-client/tsconfig.json",
            "hub-client/tsconfig.app.json",
            "hub-client/tsconfig.node.json",
        ] {
            let entry = format!("- '{path}'");
            assert_eq!(
                workflow.lines().filter(|line| line.trim() == entry).count(),
                2,
                "preview embed workflow must track {path} in PR and push filters"
            );
        }
    }

    #[test]
    fn preview_embed_e2e_builds_the_real_editor_before_running_tests() {
        let source = include_str!("verify.rs");
        let section = source
            .split("    // Step 14: q2-preview-spa Playwright E2E")
            .nth(1)
            .expect("step 14 implementation")
            .split("    if config.include_e2e {")
            .next()
            .expect("step 14 implementation");
        let embed = section
            .find("&[\"xtask\", \"build-hub-client-embed\"]")
            .expect("build the real editor bundle before preview E2E");
        let q2 = section
            .find("&[\"build\", \"--bin\", \"q2\"]")
            .expect("rebuild q2 with the real editor bundle");
        let tests = section
            .find("&[\"run\", \"test:e2e\"]")
            .expect("run preview E2E");
        assert!(embed < q2 && q2 < tests);
    }

    #[test]
    fn local_editor_commands_match_ci_workflow() {
        let workflow = include_str!("../../../.github/workflows/build-local-editor.yml");
        let build = format!("run: npm {}", LOCAL_EDITOR_BUILD_ARGS.join(" "));
        let e2e = format!("run: npm {}", LOCAL_EDITOR_E2E_ARGS.join(" "));
        assert!(
            workflow.contains(&build),
            "build-local-editor.yml has no `{build}` step"
        );
        assert!(
            workflow.contains(&e2e),
            "build-local-editor.yml has no `{e2e}` step"
        );
        assert!(workflow.contains(LOCAL_EDITOR_SANDBOX_URL));
    }

    #[test]
    fn local_editor_commands_run_inside_the_hub_client_workspace() {
        assert_eq!(
            LOCAL_EDITOR_BUILD_ARGS.as_slice(),
            &["run", "build:editor-profiles"]
        );
        assert_eq!(
            LOCAL_EDITOR_E2E_ARGS.as_slice(),
            &["run", "test:e2e:local-editor"]
        );
        let workflow = include_str!("../../../.github/workflows/build-local-editor.yml");
        assert!(
            workflow.matches("working-directory: hub-client").count() >= 2,
            "CI must use the same hub-client working directory as verify"
        );
    }

    #[test]
    fn local_editor_e2e_lets_the_loopback_harness_start_its_servers() {
        assert_eq!(
            LOCAL_EDITOR_HARNESS_ENV.as_slice(),
            &[("Q2_LOCAL_EDITOR_SANDBOX_URL", LOCAL_EDITOR_SANDBOX_URL)]
        );
        assert!(
            !LOCAL_EDITOR_HARNESS_ENV
                .iter()
                .any(|(key, _)| *key == "Q2_LOCAL_EDITOR_URL")
        );
    }

    #[test]
    fn local_editor_e2e_requires_node_even_when_other_npm_steps_are_skipped() {
        assert!(needs_node(&VerifyConfig {
            include_e2e: true,
            ..all_npm_steps_skipped()
        }));
    }

    #[test]
    fn css_lint_runs_by_default_and_honours_skip_flag() {
        assert!(runs_css_lint(&VerifyConfig::default()));
        assert!(!runs_css_lint(&VerifyConfig {
            skip_css_lint: true,
            ..VerifyConfig::default()
        }));
        // --skip-hub-build alone must NOT disable it: that was the hole in
        // bd-4bu7vwi5 (CSS-only change, Rust-only local gate, red CI).
        assert!(runs_css_lint(&VerifyConfig {
            skip_hub_build: true,
            ..VerifyConfig::default()
        }));
    }

    #[test]
    fn node_preflight_counts_css_lint_as_npm_driven() {
        assert!(needs_node(&VerifyConfig::default()));
        assert!(!needs_node(&all_npm_steps_skipped()));
        // Only the css lint left on: still needs Node.
        let only_css_lint = VerifyConfig {
            skip_css_lint: false,
            ..all_npm_steps_skipped()
        };
        assert!(needs_node(&only_css_lint));
    }

    /// The local step must run the same command CI runs, so the two gates
    /// cannot drift apart silently again (bd-4bu7vwi5: CI got the step in
    /// 28afc1e14, verify did not).
    #[test]
    fn css_lint_command_matches_ci_workflow() {
        let workflow = include_str!("../../../.github/workflows/ts-test-suite.yml");
        let local = format!("npm {}", CSS_LINT_ARGS.join(" "));
        assert!(
            workflow.contains(&format!("run: {local}")),
            "ts-test-suite.yml has no `run: {local}` step; keep CI and verify in sync"
        );
    }

    #[test]
    fn embed_contract_lint_command_matches_ci_workflow() {
        let workflow = include_str!("../../../.github/workflows/ts-test-suite.yml");
        let command = "run: npm run lint:embed-contracts -w hub-client --if-present";
        assert!(
            workflow.contains(command),
            "ts-test-suite.yml has no `{command}` step; keep CI and verify in sync"
        );
        let source = include_str!("verify.rs");
        assert!(
            source.contains("&EMBED_CONTRACT_LINT_ARGS"),
            "`run` no longer passes EMBED_CONTRACT_LINT_ARGS to npm"
        );
    }

    /// Same guard for the PyPI packaging tests (bd-2p7dwmqe).
    #[test]
    fn pypi_test_command_matches_ci_workflow() {
        let workflow = include_str!("../../../.github/workflows/pypi-package.yml");
        let local = format!("run: python {}", PYPI_TEST_ARGS.join(" "));
        assert!(
            workflow
                .lines()
                .any(|line| line.trim().trim_start_matches("- ") == local),
            "pypi-package.yml has no `{local}` step; keep CI and verify in sync"
        );
    }

    /// Same guard for the strict claude-notes render (bd-zn87vwi8: CI got
    /// the step via bd-7v3trpxn, verify did not). Matches only the q2 args,
    /// since CI runs the binary its nextest step built.
    #[test]
    fn claude_notes_render_command_matches_ci_workflow() {
        let workflow = include_str!("../../../.github/workflows/test-suite.yml");
        let local = format!("run: ./target/ci/q2 {}", CLAUDE_NOTES_RENDER_ARGS.join(" "));
        assert!(
            workflow.lines().any(|line| line.trim() == local),
            "test-suite.yml has no `{local}` step; keep CI and verify in sync"
        );
    }

    #[test]
    fn claude_notes_render_runs_by_default_and_honours_skip_flags() {
        assert!(runs_claude_notes_render(&VerifyConfig::default()));
        assert!(!runs_claude_notes_render(&VerifyConfig {
            skip_claude_notes_render: true,
            ..VerifyConfig::default()
        }));
        // No q2 build was asked for, so don't let `cargo run` build one.
        assert!(!runs_claude_notes_render(&VerifyConfig {
            skip_rust_build: true,
            ..VerifyConfig::default()
        }));
        assert!(runs_claude_notes_render(&VerifyConfig {
            skip_rust_tests: true,
            ..VerifyConfig::default()
        }));
    }

    /// A test of the args constant alone survives deleting the step from
    /// `run`; assert the wiring, as `pandoc_preflight_is_wired_into_run` does.
    #[test]
    fn claude_notes_render_is_wired_into_run() {
        let source = include_str!("verify.rs");
        assert!(
            source.contains("if runs_claude_notes_render(config) {"),
            "`run` no longer gates a step on `runs_claude_notes_render`"
        );
        assert!(
            source.contains("render_args.extend_from_slice(&CLAUDE_NOTES_RENDER_ARGS);"),
            "`run` no longer passes CLAUDE_NOTES_RENDER_ARGS to q2"
        );
    }

    #[test]
    fn feature_set_check_runs_by_default_and_honours_skip_flags() {
        assert!(runs_feature_set_check(&VerifyConfig::default()));
        assert!(!runs_feature_set_check(&VerifyConfig {
            skip_feature_sets: true,
            ..VerifyConfig::default()
        }));
        assert!(!runs_feature_set_check(&VerifyConfig {
            skip_rust_build: true,
            ..VerifyConfig::default()
        }));
        assert!(runs_feature_set_check(&VerifyConfig {
            skip_rust_tests: true,
            ..VerifyConfig::default()
        }));
    }

    /// CI and verify must both run the feature-set check (bd-yt3x1gwk: a
    /// gap there let a feature-gating break through to the release).
    #[test]
    fn feature_set_check_is_wired_into_run_and_ci() {
        let source = include_str!("verify.rs");
        assert!(
            source
                .contains("crate::check_feature_sets::check(&project_root, None, deny_warnings)?;"),
            "`run` no longer calls the feature-set check"
        );
        let workflow = include_str!("../../../.github/workflows/test-suite.yml");
        assert!(
            workflow.contains("run: cargo xtask check-feature-sets"),
            "test-suite.yml has no `run: cargo xtask check-feature-sets` step; \
             keep CI and verify in sync"
        );
    }

    /// CI and verify deny warnings the same way, and neither through
    /// `RUSTFLAGS`, which would give them a build cache of their own
    /// (bd-9w4pilob).
    #[test]
    fn ci_denies_warnings_the_way_verify_does() {
        let (name, value) = crate::util::DENY_WARNINGS_ENV;
        let workflow = include_str!("../../../.github/workflows/test-suite.yml");
        assert!(
            workflow.contains(&format!("{name}: {value}")),
            "test-suite.yml no longer sets `{name}: {value}`; keep CI and verify in sync"
        );
        assert!(
            !workflow.contains("RUSTFLAGS:"),
            "test-suite.yml sets RUSTFLAGS on a step: that step's builds get \
             their own fingerprints and rebuild the tree; deny warnings with \
             `{name}: {value}` instead"
        );
    }

    /// T7.5: the pandoc preflight helper, injected version strings.
    #[test]
    fn test_verify_pandoc_preflight() {
        // Derived from the floor so a pandoc bump doesn't need this edited.
        let (major, minor) = crate::dev_setup::PANDOC_HYBRID_MIN_VERSION;
        let at_floor = format!("pandoc {major}.{minor}\n...");
        let at_floor_patch = format!("pandoc {major}.{minor}.1\n...");
        let below_floor = format!("pandoc {major}.{}\n...", minor - 1);
        assert!(pandoc_preflight(Some("pandoc 3.6.0\n...")).is_err());
        assert!(pandoc_preflight(Some(&below_floor)).is_err());
        assert!(pandoc_preflight(Some(&at_floor)).is_ok());
        assert!(pandoc_preflight(Some(&at_floor_patch)).is_ok());
        assert!(pandoc_preflight(None).is_err());
    }

    #[test]
    fn needs_pandoc_follows_skip_rust_tests() {
        assert!(needs_pandoc(&VerifyConfig::default()));
        assert!(!needs_pandoc(&VerifyConfig {
            skip_rust_tests: true,
            ..VerifyConfig::default()
        }));
    }

    /// T7.5's vacuity note: a test of `pandoc_preflight` alone survives
    /// removing its call from `run` entirely (the CSS-lint-in-CI failure
    /// mode this repo already had once, bd-4bu7vwi5). Assert the wiring
    /// itself, the same way `css_lint_command_matches_ci_workflow` guards
    /// its own step's presence.
    #[test]
    fn pandoc_preflight_is_wired_into_run() {
        let source = include_str!("verify.rs");
        assert!(
            source.contains("pandoc_preflight(stdout.as_deref())?"),
            "`run` no longer calls `pandoc_preflight` — the preflight helper is untested \
             by any wiring-reachability check if this call is removed"
        );
    }

    /// The TeX preflight sets `QUARTO_REQUIRE_TEX=1` only for a complete
    /// toolset, and is wired into `run` and the nextest call (the same
    /// vacuity guard as `pandoc_preflight_is_wired_into_run`).
    #[test]
    fn tex_preflight_sets_require_only_for_a_complete_toolset() {
        use crate::tex_tools::TexPreflight;
        assert_eq!(
            tex_env(&TexPreflight::Require),
            vec![("QUARTO_REQUIRE_TEX", "1")]
        );
        assert!(tex_env(&TexPreflight::Absent).is_empty());
        assert!(
            tex_env(&TexPreflight::Partial {
                missing: vec!["tectonic"]
            })
            .is_empty()
        );
        let source = include_str!("verify.rs");
        assert!(source.contains("classify(crate::tex_tools::detect())"));
        assert!(source.contains("&tex_env(&tex_preflight)"));
    }

    /// Plan 6.11: `--e2e` fails fast without TeX, and the preview e2e
    /// workflow has the matching step (the repository rule: a gating CI step
    /// needs its `verify` counterpart in the same commit). The helper alone
    /// survives deleting its call, so assert the wiring too.
    #[test]
    fn e2e_tex_preflight_is_wired_into_run_and_ci() {
        // Only the code above the test module counts: the needles below
        // would otherwise match themselves.
        let source = include_str!("verify.rs");
        let source = &source[..source.find("#[cfg(test)]").unwrap()];
        assert!(
            source.contains("if config.include_e2e {")
                && source.contains("crate::tex_tools::e2e_preflight(crate::tex_tools::detect()?)?"),
            "`run` no longer calls the e2e TeX preflight when --e2e is set"
        );
        let workflow = include_str!("../../../.github/workflows/q2-preview-spa-e2e.yml");
        assert!(
            workflow.contains("uses: ./.github/actions/setup-tex"),
            "q2-preview-spa-e2e.yml does not install TeX through the shared setup-tex action"
        );
        assert!(
            workflow.contains("Check TeX tooling"),
            "q2-preview-spa-e2e.yml has no step that fails the leg when TeX or rsvg-convert is missing"
        );
    }

    /// CI's test step sets `QUARTO_REQUIRE_TEX`; `verify` sets it too when TeX
    /// is complete (the repository rule: a CI gate needs its verify
    /// counterpart in the same commit).
    #[test]
    fn ci_test_step_requires_tex() {
        let workflow = include_str!("../../../.github/workflows/test-suite.yml");
        assert!(workflow.contains("QUARTO_REQUIRE_TEX: \"1\""));
    }

    /// The Typst twin of the TeX tests above: CI's test step sets
    /// `QUARTO_REQUIRE_TYPST`, and `verify` mirrors it with a Typst preflight
    /// that sets the variable only when `typst` is found.
    #[test]
    fn ci_test_step_requires_typst() {
        let workflow = include_str!("../../../.github/workflows/test-suite.yml");
        assert!(workflow.contains("QUARTO_REQUIRE_TYPST: \"1\""));
        let source = include_str!("verify.rs");
        assert!(source.contains("Preflight: Typst"));
        assert!(source.contains("typst_env(typst_found)"));
    }

    #[test]
    fn typst_env_requires_only_when_found() {
        assert_eq!(typst_env(true), vec![("QUARTO_REQUIRE_TYPST", "1")]);
        assert!(typst_env(false).is_empty());
    }
}
