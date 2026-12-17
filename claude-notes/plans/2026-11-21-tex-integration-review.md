---
title: 'TeX output plans: integration review (third review)'
date: 2026-11-21
description: 'Record of the third review of the TeX output epic: four independent reviewers checked the plans against each other and the code, what was verified, what Gordon decided, what the lead changed, and how the open list was resolved.'
status: complete  # the open list is resolved; the plan edits are uncommitted
---

Record of the third review of the [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [plans](2026-11-18-tex-output-epic/index.md). The second review rewrote about 60 plans with six editors working in parallel ([record](2026-11-20-tex-implementability-review.md)), so this review looked for integration faults: plans that name one thing two ways, assume what another plan did not provide, or cite facts nobody re-checked.

## Method

Four read-only Sonnet reviewers, each given the settled decisions and one area: the compile path; the crate and CI; the front half (blocks 1 to 4 and the fixture corpus); and preview, hub-client, docs and knitr. The lead then verified each claim that changed a plan against the code, Quarto 1 at v1.11.6, R's `tinytex` or a command run, and classified it. Implementation details were fixed directly. Design questions went to Gordon one topic at a time.

## Verified by the lead (ran or read the source)

- The four dependency sources (each plan, `index.md`, the epic's block tables, the epic's dependency block) agree for all 67 plans and the graph is acyclic (script).
- `PreviewBroad` accepts images by extension and excludes only `.quarto/preview-out/` (`watch.rs:73-87`, `:308-313`).
- Quarto 1 deletes the log and the output PDF before every engine run (`latex.ts:68-73`); R deletes only the log (`latex.R:179`).
- R keeps the log when a run has warnings (`latex.R:187`).
- One `child_deadline` field reaches every child process (`render_to_file.rs:532`, `pipeline.rs:1350`, `stage/context.rs:607-609`).
- `PandocWriteStage` sets no working directory for the Pandoc child (`pandoc_write.rs:1583`); Quarto 1 uses `dirname(options.source)` (`pandoc.ts:380`).
- `text-highlighting` is read by the vendored Lua (`code-annotation.lua:232`) and supplied by no plan.
- The GUID definitions are single-line (`format-pdf.ts:704-707`).
- The PDF-standard version can be set by an inferred version before an explicit one (`format-pdf.ts:1357-1385`).
- `docs/errors/index.qmd` lists pages by glob.
- The mediabag directory is computed from `ctx.output_path()` (`pandoc_write.rs:870-882`).
- `hooks.R:356` is the animation hook, not the table dialect; the predicate has four consumers.
- The development machine runs TeX Live 2025 (`tlmgr --version`).
- A `format: pdf` fixture under `smoke-all/` would run in every default `cargo nextest run -p quarto`, and the harness gates only on engines.

## Design decisions

| Question | Decision | Decided by |
|---|---|---|
| Missing dependency edges | Add 5.3a and 5.3b on 5.2; 3.6 on 3.3; 6.3b on 3.7 and 3.3; 6.9 on 6.7 and 6.8a; 6.10 on 6.8a; 8.4 on 8.3. Add an order line: 1.6, then 1.7, then 2.2. 6.9 takes no edge on 8.1 (it reads the `tex_deadline` field that 6.7 defines). | Gordon |
| Pre-build cleanup | R's rule: q2 and the crate never delete a file that existed before the build. Plan 6.5b loses its leftover test and fallback; plan 10.3 records the difference. The crate still removes the stale log and the stale output PDF. | Gordon |
| Compile-loop rules where R and Quarto 1 differ | Quarto 1's rules for missing-package recovery (first run only), the bibliography trigger (any of three markers) and the hyphenation repeat (with a guard against an install that does not clear the report). One run counter: `max_runs` bounds every engine run. R's `delete_texmf_user()`, its install retry and its Ghostscript step are not adopted. | Gordon |
| Crate API and CLI | All eight: `Tlmgr::new` takes an `Observer`; `Latex` carries `missing`, `Bibliography` and `Index` carry `log`; the crate renames to `pdf_file` and creates `output_dir`; `pub const AUX_EXTENSIONS`; `is_writable` follows R's `tlmgr_writable()`; `--print-request` prints `{request, config}`; `--auto-install` is added; an error table maps variants to codes and exit codes. | Gordon |
| Order of the hub-client pane plans | A chain `hub-client-panes: 8.5b 8.6 8.7 8.9` in the worker protocol (they edit the same panes; the cycle check passes). | Gordon |
| `cargo xtask verify` without TeX | Warn and skip. With an engine found it sets `QUARTO_REQUIRE_TEX=1`, so a broken install fails; `verify --e2e` stays strict (plan 6.11). | Gordon |
| The first review\'s record | Deleted. The fifth review\'s record linked to it, so that link became plain text. | Gordon |

## Changes the lead made without a question (implementation details)

- **Failure and log retention.** Plan 6.5b now follows the crate rule for a failed build. Plan 6.8b says q2 removes `Compiled.log` after printing warnings, which settles D29 against R's keep-on-warnings.
- **Stale PDF.** Plan 5.4 and the design note remove the stale output PDF before each run.
- **Deadline.** Plan 6.7 adds a separate `tex_deadline` and plan 8.1 sets it. `TexPolicy::cap` takes and returns the `Config`, since `latex-tlmgr-opts` lives there. Plan 6.7 reads `CommandSpec::changes_installation` instead of classifying commands by program name.
- **In-place consequences.** Plan 6.5a runs the Pandoc child in the source directory for route Ours and moves the mediabag directory beside the `.tex`; plan 6.9 reuses that. Plan 8.1 creates no per-request directory for TeX, widens `check_servable_format`, and resolves the artifact key before `may_render_book`. Plan 8.2 excludes `_files/mediabag/` from `PreviewBroad` and ignores the engine's intermediate PDF.
- **Leftover text.** D30 and D43 no longer say the document directory is first in `TEXINPUTS`; plans 6.9 and 8.1 say the same; D34 says "fetching", not "prefetch".
- **Other fixes.** `text-highlighting` joins plan 3.3's contributor; `cite-method` goes through the same contributor (3.7). The GUID claims in 4.1 and 4.2, the PDF-standard version rule in 3.6, the lint claims in 3.1 and the error-index step in 2.1 are corrected. The fixture layout is per topic (manifest and test module), so the processor plans edit no shared file. Plan 4.4 names the fixtures that make each processor fire; plan 4.3 adds the natbib-refs-plus-margin case. Plan 8.3 names its type `TexProgress`. Plan 9.6 moves its fixture out of `smoke-all/`; plans 9.1 and 9.3 correct their citations. Plan 6.11 names the Playwright change. Plan 6.1 corrects the TeX Live fact. Plan 10.4 adds the checks it was missing. The stale plan count in `index.md` is 67.

## Resolving the open list

The open list was applied in a fourth pass, after the fourth and fifth reviews (the knitr block and the `tinytex` interface) and the worker protocol had changed the plans, so each finding was re-verified against the current text, Quarto 1 (`v1.11.6`), R\'s `tinytex` and the code before any edit. Implementation details were fixed in the plan files; the three design questions above went to Gordon.

**Applied (implementation details).**

- **`TexTarget` handoff.** Plan 3.2 defines `TexTarget { dispatch }`, the accessor `PandocTarget::tex_route()` (the single route reader for plans 3.8, 6.5a and 6.9) and the extension of `Format::resolve`; plan 1.6 gives `Format::resolve` the error type `FormatResolveError { Unknown(String), Tex(DiagnosticMessage) }`, which reconciles the dispatch\'s `DiagnosticMessage` with `from_format_string`\'s `String`. Plan 6.5a adds the `Pdf` row to the identifier table. `TexPrepInputs` is dropped: `PrepareCx.citeproc_resolved` (plan 1.5) already carries the value, plan 3.7 makes its margin exclusion per format (`pandoc_write.rs:993` excludes margin mode, a typst rule), and `TexTarget::output_plan` hands it to plan 6.5a\'s `TexJob`. The epic\'s `TargetInputs` and `EarlyMetadata` sketches match. Plan 3.7 joined the `pandoc-write-prepare` chain.
- **Carrier fields and wasm.** Plans 8.3 and 8.4 declare the progress and policy fields `#[cfg(not(target_arch = "wasm32"))]` and add `npm run build:wasm` to their gates.
- **Host-policy provenance.** `TexPolicy::cap` (6.7) is the single authority; plan 6.6 lost its provenance item; plan 8.4 owns reading layers for the notice and stripping guest values.
- **Log path.** Plans 6.5b, 6.8a and decision D29 name the engine\'s output directory (beside the source, or `latex-output-dir`).
- **6.6 and 6.8a order.** Plan 6.6\'s test asserts only that the message names the package; plan 6.8a handles both landing orders.
- **Smaller compile-path items.** Plan 8.1\'s overview states the real guarantee (the per-path slot; the `.tex` is written inside it); the epic says five typst-keyed places; plan 6.4 and the block purpose of every block-6 plan no longer say "binary discovery"; the epic\'s `EarlyMetadata` sketch is current.
- **Crate and CI.** Plan 6.1: `threads-required = "num-cpus"` for package-mutating tests (a group only serializes its own members), the package list in a checked-in file and in the cache key, `tex_gate` takes the tools a test needs so `QUARTO_REQUIRE_TEX=1` covers `rsvg-convert` and `tectonic`, the librsvg packages, a Tectonic bundle cache and network gate, and `dev-docs/tex.md` as the pin lint\'s README (not under `resources/`, which the vendored-registry lint covers). Plan 5.4b: the crate CI runs on Linux and macOS with R\'s own install script (`TINYTEX_VERSION` and `TINYTEX_INSTALLER` are R\'s variables, checked) and the same isolation, and the tool-resolution order (`ToolPaths`, `bin_dir`, `PATH`; q2 sets no `ToolPaths`). Plan 5.4a: `index: None` means makeindex with no options, and the loop reads `missfont.log`. Plan 5.3a: `Distribution::tex_live_year`. Plan 6.5a: the second lockfile (`crates/wasm-quarto-hub-client/Cargo.lock` lists the git dependency even though it is gated off wasm) and a fetch check of every workflow that runs `cargo` or `wasm-pack`.
- **Front half.** Plan 3.3 owns the one caption-location reader (`caption_locations`), which plans 3.5 and 4.1 (and, through 4.1, 4.2) use; plan 4.3 accepts a single-string `bibliography` (Quarto 1 casts it to `string[]` and `bibs.join` throws); plan 4.5 counts UTF-16 code units for the 75-column padding; the 4.3, 4.4 and 4.5 tests that "fail without 3.3" are marked as characterization tests; plan 3.2 owns `render_to_tex_before_fixup`, so its smoke golden does not move when plan 4.1 adds `TexFixupStage`; the stage-list builder `build_pandoc_pipeline_stages_with_captures` is named in plans 4.1, 6.5a and 7.2, `TexFixupStage` is used throughout, and the `TexDispatch::resolve` argument order is `(format, early)` in both places of plan 2.2. Plan 4.1 joined the `pipeline-stages` chain.
- **Preview, hub-client, docs.** The editor-embed chain (`cargo xtask build-hub-client-embed`, after the SPA step and before the cargo build) is in plans 8.5a, 8.5b, 8.6, 8.7, 8.8 and 8.9. Plan 8.2\'s ignore list adds `_minted-<stem>/`, `<stem>-blx.bib`, `lol`, `listing`, `pdf_tex`, `*-eps-converted-to.pdf` and every `*.aux` in the input\'s directory (checked: `classify` gives `_minted-*` `Action::Full`). Plan 8.1 says where `PreviewConfig` is read (the handlers do not see it, so a `set_tex_deadline` beside `RECORD_SOURCES_CEILING`). Plan 10.1 lists the `preview.qmd` passages and the `pandoc/index.qmd` list that become false and the rows for D14, D15, D29, D30, D43, D50 and D51; plan 10.3 adds the D30 and D43 differences.

**Found already fixed by the fourth and fifth reviews (no edit).** The `update_noted` flag and the install filter under the lock (plan 5.3b), the undefined crate types, the `StdExec` constructor and deadline, `TEXLIVE_PREFER_OWN` for `tlmgr` only, the `Exec::interrupted()` check before parsing a failed run, `TexFixupStage` in plan 6.5a and the `ResourceCopyFlushStage` order.

**Not applied.** Plan 8.2 does not "ignore everything while the first render runs": the initial render finishes before the watcher starts (`preview_static.rs:505` precedes `:513`), so none of its events reach `classify`. Plan 8.2\'s Details records this and the one extra render an input new since the last render can cause.

## Housekeeping

- Gordon deleted the stale `2026-11-19-tex-plans-review.md`. The second review\'s record is tracked and stays.
- The dependency edges are unchanged (no dependency line moved); `scripts/tex-epic.py check` against the working tree gives 73 plans, 3 lanes, 9 chains, no problems. The lane system changed in two ways: a new chain `hub-client-panes` (Gordon), and plans 3.7 and 4.1 joined the chains for the files they edit.
