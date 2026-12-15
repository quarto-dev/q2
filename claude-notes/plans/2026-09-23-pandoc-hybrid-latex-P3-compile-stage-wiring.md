# P3 — `LatexCompileStage` wiring into q2

> **Superseded (2026-11-20, plan 10.4).** The [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [73 plans](2026-11-18-tex-output-epic/index.md) replace this plan, and all of them have landed. The epic's "Accounting of the earlier plans" maps every item below to the plan that carried it. This file is kept so that existing links stay valid; do not work from it.

**Date:** 2026-09-23 (split from the combined "P2 — pdf compile" doc, 2026-09-24 —
see [P2](2026-09-23-pandoc-hybrid-latex-P2-tinytex-rs-crate.md)\'s header for why; reworked
2026-09-30 for the standalone crate and merged API)
**Epic:** [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md) — read
it first for scope, the settled Decisions, and the review findings (B1, B4, B5 below are
epic-level decisions folded into this doc's checklist).
**Design (the crate's API this phase consumes):**
[`../designs/2026-09-30-tinytex-rs-api.md`](../designs/2026-09-30-tinytex-rs-api.md)
**Depends on:** [P1](2026-09-23-pandoc-hybrid-latex-P1-latex-writer.md) (needs its
`FormatIdentifier::Pdf` CLI-gate entry and `PandocWriteStage`\'s `is_intermediate` arm)
and [P2](2026-09-23-pandoc-hybrid-latex-P2-tinytex-rs-crate.md) (this phase consumes the
finished crate from `posit-dev/tinytex-rs` — it has nothing to wire without P2's public
API existing).

## How the crate is called

`tinytex-rs` has a **blocking** API. That is safe at every q2 call site:
`LatexCompileStage` is an `async fn run` that calls the crate directly.
`TypstCompileStage` (`crates/quarto-core/src/stage/stages/typst_compile.rs`) runs its
child through `crate::child_runner::run_child`, which gives it a deadline and
cancellation; decide in P2/P3 whether `tinytex-rs` accepts a deadline and cancel hook so
`q2 preview` can cancel a superseded compile, or whether the stage wraps it; `q2 render` runs the pipeline
under `pollster::block_on`, where a `tokio::process`-based API could not be called; and
`q2 preview` already runs each render inside `tokio::task::spawn_blocking`. No runtime
bridging is needed (epic Decision 6). This phase links the **library** only: it builds a
`CompileRequest` and calls `Compiler::compile`. It never runs the `tinytex` binary (epic
Decision 9).

## Status

Not started. **Rev 7 (2026-11-17):** re-checked against `main` at `a3cb3e2de`; items
marked "Rev 7" below are new.

## Checklist

- [ ] Add the dependency on `tinytex-rs` as a pinned git revision (the revision P2's M4
      records), switching to a crates.io version once the crate is published. Native-only:
      the dependency and everything that uses it are excluded on `wasm32`.
- [ ] **Rev 7:** In `build_pandoc_pipeline_stages_with_captures` (`pipeline.rs`, around
      line 825), `Typst` appends `ResourceCopyFlushStage` and then `TypstCompileStage`.
      `Pdf` does the same with `LatexCompileStage`: image copies must be on disk before
      the TeX run. Add a stage-list test like
      `typst_stage_list_appends_typst_compile_after_pandoc_write` for `Pdf`.
- [ ] **Rev 7:** Handle `output-ext` the way `TypstCompileStage` does through
      `output_ext::is_typst_compile_ext`: an `output-ext` other than `pdf` makes the `.tex`
      the deliverable and skips the compile. Add the latex counterpart.
- [ ] **Rev 7:** `q2 preview` has a native pdf.js viewer and `/api/preview/pdf`
      (`crates/quarto-preview/src/pdf_preview.rs`), built for typst. Decide whether
      `pdf` from latex reaches it in this phase or is explicitly deferred. `latex` and `pdf`
      stay `FormatClass::Neither` in the wasm/hub host (`pandoc_request/formats.rs`).
- [ ] Add a new pipeline stage (`LatexCompileStage`) after `PandocWriteStage`, gated
      **purely on `FormatIdentifier::Pdf`** — identical shape to
      `build_pandoc_pipeline_stages`\'s `Typst` branch in `pipeline.rs` (no
      self-skipping stage, no render config threaded into the stage-list builder;
      settled as epic-review B1 — `--to latex` never compiles, `--to pdf` always does,
      and the tectonic-vs-loop choice is an *internal* engine-dispatch decision made
      inside the crate, not a reason to omit the stage). WASM-gate it the way
      `TypstCompileStage` is gated (re-checked on `main`: the declaration-site gate still holds): it has no inner file attribute; it is
      excluded at the *declaration* site — `#[cfg(not(target_arch = "wasm32"))] mod
      typst_compile;` in the parent `stage/stages/mod.rs:80` plus its re-export, and the
      `#[cfg(not(target_arch = "wasm32"))]`-gated `build_pandoc_pipeline_stages` function
      in `pipeline.rs` that constructs it. Mirror the `mod`-declaration-site gating, not
      an inner file attribute (`engine/knitr/mod.rs` self-gates differently, with an inner
      `#![cfg(not(target_arch = "wasm32"))]`).
- [ ] Add TeX-engine binary discovery to `BinaryDependencies`
      (`crates/quarto-core/src/render.rs`) — `QUARTO_PDFLATEX`/`QUARTO_XELATEX`/
      `QUARTO_LUALATEX`/`QUARTO_LATEXMK`-style env-var overrides plus `PATH`, passed to the
      crate as `ToolPaths`; the TinyTeX-directory probing is delegated to the crate's
      `find`/`find_tinytex`.
- [ ] Fill the `"TinyTexBinDir"` Lua filter param in `quartoEnvironmentParams()`
      (`crates/quarto-core/src/pandoc_filters/params.rs`; it is emitted as `""` today,
      with a comment that it has no Q2 equivalent yet). Q1 fills it from
      `tinyTexBinDir()`, and the vendored Lua reads it through
      `quarto.paths.tinytex_bin_dir()`. Use the crate's **filesystem-only**
      `find_tinytex` (this runs on every render, including formats that never compile
      LaTeX); emit an empty value when no TinyTeX is found, matching Q1's "undefined →
      look in `PATH`".
- [ ] Map Q2 config keys onto the crate's `CompileRequest` and `Config`:
      `latex-auto-mk`, `latex-auto-install` (`auto_install`), `latex-min-runs`/
      `latex-max-runs` (`runs`), `latex-clean` (`clean`), `latex-makeindex[-opts]`
      (`index`), `latex-tlmgr-opts` (`Config.tlmgr_opts`), `latex-output-dir`
      (`output_dir`), `latex-tinytex` (`Prefer::System` when `false`),
      `latex-input-paths` (`input_paths`, which the crate applies to both `TEXINPUTS` and
      `BSTINPUTS`), `pdf-engine[-opt(s)]` (`engine`, `engine_args`; includes
      `Engine::Latexmk` and `Engine::Tectonic`), `cite-method` (→ **explicit** `Bib`,
      mirroring Q1's mapping exactly: `natbib` → `Bibtex`, otherwise `Biber`, and `Skip`
      when citeproc handles citations — epic Decision 5; the crate's own `Infer` is only the
      fallback for stand-alone use), `keep-tex`. Keep Q1's exact YAML key names for
      user-facing compatibility.
- [ ] Replicate Q1's validation error when `citeproc: true` and an explicit bib engine
      are both set (Q1's `citeMethod()`; settled as epic-review B5 — in the spirit of
      Decision 5's "mirror Q1 exactly where it makes sense").
- [ ] `keep-tex` semantics: delete the intermediate `.tex` unless set; debug mode
      forces it on (matching `keep-md`/`keep-typ`\'s existing Q2 semantics if any, or
      establishing the pattern if this is the first).
- [ ] Diagnostics (epic-review B4): the crate returns a plain Rust error enum with no
      `Q-*` awareness; `LatexCompileStage` maps `CompileError` variants onto whichever
      `Q-*` code is chosen. The *specific* subsystem choice (own `Q-<n>-*` vs. fold into
      the epic's `pandoc` subsystem/18) stays deferred to this implementation point,
      following the epic's process (docs page + sidebar entry in the same commit) once
      chosen. Surface the engine's stdout/stderr and the parsed log summary and hints
      from `CompileError::Latex`, not just an exit code — this is meant to be *better*
      than a bare subprocess failure.
- [ ] Turn the crate's structured diagnostics into Quarto-worded messages: PDF/UA
      accessibility warnings (missing alt text → suggest `fig-alt`; missing language →
      suggest `lang:`), unresolved missing-hyphenation files, and reaching
      `latex-max-runs`. The crate returns data; the wording stays in q2.
- [ ] The `CompileError::NoTexInstallation` message must not tell users to run
      `q2 install tinytex` while that command is an unimplemented stub; point at the
      TeX-distribution install instructions in the P4 docs instead, and revisit when the
      installer lands (strand `bd-6s1fi9c7`).
- [ ] End-to-end verification per the repo's standing rule: render a real `.qmd`
      fixture (including a callout, a figure/table/equation crossref, a citation, and
      — if feasible in CI — an intentionally-missing-package scenario to exercise the
      auto-install path) to `--to pdf`, inspect the actual PDF, and record the
      invocation + what was inspected. Also render the same fixture to `--to latex`
      and confirm no compile step ran (`.tex` only). Candidate fixture scenarios to
      port from Q1's `tests/docs/latexmk/*.Rmd` (biblatex/natbib/citeproc
      bibliographies, `make-index` + custom index, babel language, eps→pdf
      conversion, missing-font recovery — see research note §"Test suites on both
      sides"). The biblatex and index fixtures also verify the crate's
      auxiliary-file cleanup semantics (it only removes files its own run created).
