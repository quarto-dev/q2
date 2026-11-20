---
title: "Epic: TeX output formats (latex, pdf, beamer, context)"
date: 2026-11-18
description: "Add Quarto 1's TeX output family to q2: latex, pdf, beamer and context, with a standalone TeX compile library, a tinytex CLI, preview support in the native q2 preview modes, and the knitr LaTeX lift. Ten blocks of 73 plans."
status: done  # Rev 14 (2026-11-20, plan 10.4): all 73 plans landed on feature/tex-output; open items are Gordon's deferred steps; the individual plans are in 2026-11-18-tex-output-epic/
---

## Summary

This epic adds Quarto 1's TeX output family to q2: `latex`, `pdf` (through `pdflatex`, `xelatex`, `lualatex`, `latexmk` or `tectonic`), `beamer`, and `context`, together with the preview, diagnostics, tooling and documentation around them. It uses the pattern the earlier pandoc-hybrid formats established (Pandoc's own writers plus the vendored Quarto 1 Lua filters), and it adds four large pieces that no earlier format needed:

1. **A text-rewrite stage over the `.tex` file.** Quarto 1 rewrites Pandoc's LaTeX output in two line-oriented passes, and six Lua-to-TypeScript marker pairs only work because of that pass. It must be reimplemented in Rust.
2. **A real compile driver.** TeX is not a single-shot compiler like typst. A build reruns the engine until references settle, runs the bibliography and index tools, parses the log, and installs missing packages with `tlmgr`. This is built as a standalone library, `tinytex-rs`, in its own repository (`posit-dev/tinytex-rs`), with a `tinytex` command-line binary over the same API so that the R package `tinytex` and Quarto 1 can adopt it.
3. **An engine dispatch.** One setting, `pdf-engine`, decides the Pandoc writer, whether Quarto's LaTeX extras apply, and who produces the PDF. Quarto 1 spreads that decision over three predicates. This epic puts it in one place.
4. **A template tree with override-by-name staging.** Quarto 1 ships its own `template.tex` plus 22 partials, staged so that they override Pandoc's built-in partials by name.

Along the way the epic does two refactors that make all of this possible and benefit every format: a general **early metadata resolution** utility (settings that must be known before the pipeline runs), and a **per-format target** abstraction that replaces the `if is_typst` branches inside `PandocWriteStage`.

### What users get

- `format: latex` (or `--to latex`): a `.tex` file with Quarto's templates, KOMA-script defaults and `.tex` fixes. It never compiles.
- `format: pdf`: a PDF built by our own driver, with automatic package installation, bibliography and index passes, and rerun detection. Engines: `pdflatex`, `xelatex`, `lualatex`, `latexmk` (as the per-pass engine), `tectonic`. `latex-auto-mk: false` hands the build to Pandoc, as in Quarto 1.
- `format: beamer`, and `pdf-engine: context` / `format: context` for ConTeXt.
- A PDF pane in the native `q2 preview` modes (editor embed, static, viewer, `--join`, `--share`; the `--hub-url` mirror has no native render) with diagnostics, progress while packages install, and a host-controlled policy for shared sessions.
- knitr and Jupyter documents rendered from structured outputs for LaTeX targets, instead of knitr's finished markdown (block 9); Julia follows once the writers exist.
- A reusable crate and CLI, so the R package and Quarto 1 can drop their own compile loops.

### Status of this document

Rev 14, 2026-11-20 (closeout, plan 10.4): all 73 plans are done on the integration branch `feature/tex-output`. Plan 10.4 re-read every checklist (the unchecked boxes that remain are listed in the plan, each with its reason: steps that need Gordon, a machine without `tectonic`, `context` or a working `biber`, and Windows cross-checks that `ring` blocks on a macOS host), confirmed that the three dependency sources agree and are acyclic, verified the strands, and retired the earlier plans. "Verification items still open" below records what each plan answered and what carries forward. Rev 13, 2026-11-22: the review of the `tinytex-rs` interface, and a Quarto 1 smoke-test port, folded in. Three independent agents read the crate design and plans 5.1 to 5.6 against Quarto 1's driver and the R package, for implementability, and surveyed Quarto 1's LaTeX smoke tests; their claims were checked against the sources, several by running `latexmk` and Quarto 1 on a TinyTeX 2025 machine, and the design questions were decided with Gordon (D57 to D64; D65 records choices of the review that Gordon has not reviewed). One rule now governs every place R and Quarto 1 differ: Quarto 1's behavior is q2's default and R's is an option of the crate (D57, D58), which added the options `Driver`, `Recover`, `OnBibFailure`, `Clean`, `KeepLog`, `TlmgrUpdate`, `Output` and `Config.prefer`. The Quarto 1 baseline for the crate moved to `v1.12.3` and the R baseline is pinned at `7818777` with an audit to 2026-11-09 (D59); the design note had called Quarto 1's `tlmgr update` eager, and it is lazy. Plan 5.4 became 5.4a and 5.4b (D62). The Windows `cmd /c` temporary script was Quarto 1's, not R's, and is not ported (D60). `posit-dev/tinytex-rs` is private while q2 is public, so it must be public before the tag q2 pins (D61). Three plans were added from the survey of 206 Quarto 1 documents that set a TeX format: plan 6.12 (the `latex_file_regex` predicate, format-variant test keys, a TeX gate and an `expect-fail` tag in the smoke-all harness, and 34 new Quarto 1-validated documents landed first), plan 4.6 (the LaTeX-source tier, 51 documents ported as they are) and plan 7.5 (the PDF-text tier, 11 documents); plan 7.4 now depends on 7.5 (D63, D64). The survey also corrected the handoff: the 90 uses of `ensurePdfRegexMatches` and 89 of `ensurePdfTextPositions` are nearly all Typst documents, and Quarto 1's LaTeX coverage is the text of the `.tex` ([the corpus](../research/2026-11-22-q1-latex-smoke-corpus/survey.md)). The design review note is [`2026-11-22-tex-tinytex-interface-review.md`](2026-11-22-tex-tinytex-interface-review.md). Rev 12, 2026-11-18: the knitr block review, folded in. Two independent reviewers read block 9 (plans 9.1 to 9.6), one for design against Quarto 1, Pandoc and knitr and one for implementability against the code as it stands; their claims were checked, several by running knitr and `q2 render` and by reading Pandoc's source, and the open design questions were decided with Gordon (D53 to D55). Plans 9.1 to 9.6 were rewritten, plans 9.7 (Jupyter kernel setup) and 9.8 (Julia on the LaTeX targets) were added (69 plans), and plans 3.2, 3.3, 6.3a and 7.3 gained one item each. The main findings: `kable` returns pipe tables under every Pandoc target, so there is no table dialect to port and raw LaTeX is the narrow case; a `.pdf` figure cannot be recorded (`image()` in the knitr record adapter maps PNG, JPEG and SVG only), so after plan 3.3 nearly every figure chunk would have fallen back; the presenter has no writer for `text/latex` or `application/pdf`, and the ranking fix alone would present nothing; q2's qmd rejects bare TeX where Quarto 1 relies on Pandoc's `raw_tex`; a Python kernel is never set up for PDF output; Julia admission needs the TeX writers and so cannot be independent; the corpus cannot show a LaTeX target before the flip; and the cache text was stale. Rev 11, 2026-11-20: the second review of the plans, folded in. Five independent reviewers read the plans for implementability (foundations and knitr; templates and fixups; the crate and the compile stage; diagnostics, preview and docs; and a holistic design review), every claim was checked against the code or the sources, and the design questions were decided with Gordon. The main change is that the build runs in the document's directory, as in Quarto 1, in `q2 render` and in preview (D44, D33): a separate directory fails for `bibtex`, `makeindex` and `./`-relative paths. Also: one TeX build at a time (D52), one whole-compile preview deadline set by the host (D33), no Rust prefetch of remote images (D43), `--static` supports TeX PDFs (D32), `-M` with `--ui editor` for the host-policy keys (D34), `pandoc_target` on `Format` (D40), and the flag-append rule for engine options (D46). Plan 5.3 became 5.3a and 5.3b, plan 8.5 became 8.5a and 8.5b, plan 8.2 became the preview-in-place plan, and plan 6.5b became the output opt-ins (67 plans). Rev 10 (2026-11-19) was the first review of the plans, folded in. Four independent reviewers read the epic and the plans (sequencing, fidelity to Quarto 1 and the R package, the code as it is today, and users and operators). Every correction was checked against the code or the sources, and the design questions were decided with Gordon. The review split plans 6.5 and 6.8 (67 plans now), rewrote decisions D3, D13, D20, D21, D28 to D30, D33, D34, D37, D44 and D49 in place, and added D50 and D51. Rev 9 (2026-11-18) was Rev 8 (written 2026-11-17) with its three errata batches folded in; each of its corrections was checked against the code or the sources where reading or running could settle it. Rev 8 **replaced** the earlier Rev 7 of this file (in git history) and the phase documents that sit next to it: the P1 to P4 plans (`2026-09-23-pandoc-hybrid-latex-P1-latex-writer.md`, `-P2-tinytex-rs-crate.md`, `-P3-compile-stage-wiring.md`, `-P4-docs-polish.md`) and the beamer sketch (`2026-09-24-pandoc-hybrid-latex-beamer-followon.md`). The plans in [`2026-11-18-tex-output-epic/`](2026-11-18-tex-output-epic/index.md) supersede them. They stay in place, with a superseded banner added by the closeout plan (10.4); "Accounting of the earlier plans" near the end maps every item in them to a plan. The epic file name is kept so that links from other plans (the knitr epic cites the P1 file) stay valid.

Companion documents:

- [`../designs/2026-09-30-tinytex-rs-api.md`](../designs/2026-09-30-tinytex-rs-api.md): the crate's contract (public API, merge strategy between the R package and Quarto 1, feature inventory, milestones, the CLI in section 5.1).
- [`../research/2026-09-23-latex-pdf-pandoc-q1-inventory.md`](../research/2026-09-23-latex-pdf-pandoc-q1-inventory.md) and its appendix [`../research/2026-09-23-latex-q1-inventory-appendix.md`](../research/2026-09-23-latex-q1-inventory-appendix.md): the Quarto 1 inventory (formats, `formatExtras`, postprocessors, compile leg, test suites).
- [`../designs/pandoc-hybrid-architecture.md`](../designs/pandoc-hybrid-architecture.md): the writer-hybrid architecture this epic builds on (buckets, the wire cut, the Lua shim).

## How to read this document and how the epic will be run

**This document is the epic outline, not a set of plans.** Ten blocks group 73 plans, numbered `block.n` (for example `6.5a`; `6.3` is split into `6.3a` and `6.3b`, and `5.4` into `5.4a` and `5.4b`). Each plan is its own document in [`2026-11-18-tex-output-epic/`](2026-11-18-tex-output-epic/index.md), written from this outline and the errata resolution of 2026-11-18. The decisions, the architecture, the dependency index and the notes for plan authors stay here; the plans hold their own checklists, scope, details and acceptance.

**Execution model.**

- The whole epic is built **locally on one integration branch**. Nothing in it is merged to `main` separately, so no external surface needs to stay coherent in the middle; only the integrity of our own tests and good practice for a large epic.
- **A plan depends only on completed plans, never on part of another plan.** That is why the structure has many small plans. Each plan states what must be done before it starts, and its own acceptance ("done when") is a coherent end state.
- **Every plan ends green**: `cargo clippy -p <crate> --all-targets -- -D warnings` and `cargo nextest run -p <crate>` for each crate it touched, plus the Windows cross-check when it adds `cfg` gates or platform code. A plan that changes code compiled into wasm also runs `npm run build:wasm` from `hub-client/` (the wasm module alone, without the hub-client build). The full `cargo xtask verify`, with the hub-client build, runs at a **block boundary** (every plan of the block is complete; blocks overlap and have backward edges, so block numbers are not a schedule), per plan only where the plan touches hub-client or the wasm exports (8.1, 8.5, 8.9), and at the closeout. The final plan reconciles every plan checklist.
- **Crate fixes after the first tag.** Plans 6.5a to 6.9 are the crate's first real consumers and will find problems after plan 5.5 tags it. Fix them in the crate repository, tag, and bump the pin in the plan that found the problem; record the bump in that plan, and do not reopen the 5.x plans.
- **Admission rule.** `Latex` becomes a Pandoc-hybrid format in plan 3.2, a deliberately thin but complete slice. `Pdf`, `Beamer` and `Context` become hybrid formats only in the plan that provides their compile path (6.5a, 7.2, 7.3). Before then `--to pdf` stays refused; it must never write raw `.tex` text into a `.pdf` file. Between plan 6.5a (which admits `Pdf`) and plans 6.9 and 7.3, a document that the dispatch routes to Pandoc or to ConTeXt gets an explicit `tex` "not yet implemented" error, which those plans remove (D49).
- **Tests first.** Each plan's first phase writes the tests (repo rule); bug-like findings follow the fail-first sequence.
- **Hot files.** Several plans edit the same files (`format.rs`, `pandoc_write.rs`, the stage lists in `pipeline.rs`, the error catalog and its docs directory, `docs/_quarto.yml`, `resources/vendored.toml`). Plans that touch them are sequenced by dependency, and the fixup block reserves named registration slots (see block 4) so parallel work does not collide, and the compile stage is a directory of modules, `stage/stages/tex_compile/`, one module per plan (6.5a `mod.rs`, 6.5b `output.rs`, 6.6 `config_map.rs`, 6.7 `exec_adapter.rs` and `compile_lock.rs`, 6.8a and 6.8b `diagnostics.rs`, 6.9 `pandoc_route.rs`, 6.10 `tectonic.rs`, 7.3 `context.rs`), so those plans edit separate files. If independent plans run in parallel worktrees, the integration branch takes them with merge commits, one per plan.
- **No braid strands for in-plan work.** Strands exist only for work that falls outside every plan; the deferred-work strands were filed on 2026-11-17 (see "Filed strands").
- **Branches and workers.** The integration branch is `feature/tex-output`, checked out in `workspace-2`, where nobody edits. Three lane agents work in `workspace-3`, `workspace-4` and `workspace-5` with no orchestrator, one plan per session, each on its own topic branch `plan/tex-<id>` that it claims and lands by itself: rebase onto the integration tip, rerun the gate, fast-forward `workspace-2` (no merge commits, D66). The whole procedure, the lanes, the hot-file chains and the console handoff are in the [worker protocol](2026-11-18-tex-output-epic/worker-protocol.md), run by `scripts/tex-epic.py`; the topic branches are made by that script, because `cargo xtask create-worktree` and `switch-task` take braid strand ids and this epic forbids strands for in-plan work.
- **Plan files and notes** follow the repo conventions: `claude-notes/` renders as a Quarto 2 website, so write qmd (escape an apostrophe that follows a code span or a link, no indented code blocks), American spelling, and check each file with `q2 render --strict <file>` before any push.

## The starting point (facts, as of 2026-11-17, main at `a3cb3e2de`)

These facts were verified in the repository during the design session unless marked otherwise.

**Pandoc-hybrid foundation (landed).**

- The writer-hybrid epic is on `main`: `PandocWriteStage` (`crates/quarto-core/src/stage/stages/pandoc_write.rs`, about 2100 lines), `pandoc_filters/{harness,bundle,params,...}`, the Lua shim, the vendored Quarto 1 filters under `resources/pandoc-filters/filters/` at **Quarto 1 v1.11.6** (`QUARTO_CLI_PIN`), the **pandoc 3.13** pin (`PANDOC_PIN`), and typst (with its compile stage), epub, docx, pptx and about 35 long-tail writers.
- `crates/quarto-core/src/pandoc_formats/latex.rs` is a 25-line documented stub: it says `--to latex` returns "Unknown format" by design until this epic. Its Quarto 1 citation is stale: `latexFormat` lives in `src/format/pdf/format-pdf.ts:91`, and there is no `src/format/latex/` directory.
- `FormatIdentifier` has `Pdf` (output extension `pdf`, inert: not native, not hybrid) but no `Latex`, `Beamer` or `Context`. `is_pandoc_hybrid()`, `pandoc_writer_name_for`, `pandoc_invocation_args_for` and `output_extension_for` are `match` tables in `format.rs`. The CLI gate in `crates/quarto/src/commands/render.rs` (around line 2072) is `!is_native() && !is_pandoc_hybrid()`. Only `format.rs` and `pandoc_filters/format_defaults.rs` list identifiers exhaustively (probed with `Pdf` and `Texinfo`), so adding variants has a small blast radius. `PipelineProfile::from_format` already sends an unknown string such as `latex` to the Pandoc profile and splits extension strings such as `acm-pdf` through `parse_format_descriptor`; the new names must still be added to `FormatIdentifier::try_from`. `test_is_pandoc_hybrid_predicate` asserts that `Pdf` is not hybrid and must flip in plan 6.5a.
- `PandocWriteStage::prepare` is one function of roughly 700 lines, with about 15 `is_typst` branches: section numbering and heading shift (line 833), typst root dir, code line numbers and CSS property processing (about 899 to 912), the `TypstFilterParamsContributor`, the `Q-21-5` citation check (about 1180), template files (about 1222), highlight arguments and a TOC defaults YAML (about 1256 to 1290), the intermediate output path (1109), whether the compile step reads files (about 1342 to 1365), and `is_intermediate` (1497). Typst's pre-write inputs come from a separate I/O-capable prestep (`typst_prestep`, producing `TypstPrepInputs`), then the pure `prepare`; the wasm host supplies the prestep result. `FilterParamsBuilder::with_contributor` and helper functions such as `epub_extra_args` are the partial factoring that exists.
- `TypstCompileStage` (`stage/stages/typst_compile.rs`) is the precedent for a compile stage: appended after `PandocWriteStage` (plus `ResourceCopyFlushStage`) in `build_pandoc_pipeline_stages_with_captures` only for `Typst`; native-only (declaration-site `cfg(not(target_arch = "wasm32"))`); runs its child through `crate::child_runner::run_child` (deadline and cancellation); passes through when `output-ext` is not `pdf` (`output_ext::is_typst_compile_ext`) or when the intermediate path equals the final path; reports `Q-21-*` diagnostics.
- The pandoc request and wasm host (`pandoc_request/`): `FormatClass` is `Preview`, `Download` or `Neither`; `latex` and `pdf` are `Neither` today; a declared `typst` resolves to the artifact key `typst-pdf` (class `Download`) or to `typst` source depending on `output-ext`; `RequestPost::{None, CompileTypst}` encodes a post step in the request; `render_pandoc_request` and `PANDOC_FORMATS` are the wasm download table. LaTeX needs a native TeX, so the browser-only host keeps reporting it as unavailable.

**Early metadata resolution (today).**

- `metadata_layers::collect_metadata_layers` is the one collector of ordered, unflattened metadata layers with provenance (extension contributions, project, extension format, the `_metadata.yml` chain, document, runtime). The merge stage and the early readers share it. `layered_value` is a generic "highest layer that sets this path wins" helper with one consumer (`execute.record-sources`).
- Per-field early resolvers are written by hand: `format_resolution` (`format`, `book-scope`, Quarto 1's key-list rule), `output_ext` (`format.<key>.output-ext` then top-level per layer, highest layer wins, non-strings fall through), and `record/source_key` (a path lookup with a host ceiling). Three lookup rules, none equal to the merge stage's flatten-and-deep-merge semantics.
- Known blind spots, documented as intentional for format selection (format-resolution epic FR14, `2026-10-15-fr-f2-metadata-layers.md`): the resolver passes `extensions: None`, so extension-set values are invisible early; included metadata (`metadata-files`) is not seen; `output-ext` resolution is applied only to typst by `typst_output_ext` in `render_to_file.rs`. Strand `bd-zgj7nfuv` records the gap.

**Citations and typst-gated seams (today).**

- q2 never passes `--citeproc` to Pandoc for any hybrid format; its own citeproc filter resolves citations upstream (`filter_resolve.rs`, `apply_citeproc_default`). It is added by default when a `bibliography` or `references` key exists (Quarto 1's `citeMethod()` rule), except for typst, and except when `cite-method` names `natbib` or `biblatex` (then Pandoc emits cite commands). `citation-location: margin` suppresses q2's citeproc on **every** hybrid format (`margin_handled_elsewhere: true` in `citeproc_defaults`, `stage/stages/user_filters.rs`), on the assumption that a Lua margin handler does the work; typst has one, LaTeX does not (ran and read, errata resolution).
- The `-citations` writer suffix in `pandoc_write.rs` is typst-only: Pandoc has a `citations` extension for typst and docx but not for `latex`, `beamer` or `context` (ran). With resolved `Cite` nodes and no `--natbib` or `--biblatex`, Pandoc's LaTeX writer prints the resolved text; `--natbib` prints `\citep`, `--biblatex` `\autocite` (ran). Lua's `FORMAT` is the plain writer name.
- Five places branch on the typst identifier outside `PandocWriteStage::prepare`: `transforms/resource_collector.rs` (skips the output-tree copy when typst renders away from the source), `transforms/link_rewrite.rs` (`keep_existing_image_dir`), `render_to_file.rs` (`source_mirroring_resolver`, which climbs from the output directory for typst), `stage/stages/prefetch_remote_images.rs` (remote images; on failure typst replaces the image with its alt text), and `stage/stages/user_filters.rs` (`citeproc_defaults` and the typst citation-key check). `project/book/single_file_render.rs` and `quarto/src/commands/preview_static.rs` also name typst and pdf.

**Extension formats (today).** A format extension such as `acm-pdf` layers an extension's bundle over a base format. It is a stub: the detail plan (`2026-06-22-format-extensions.md`) is a draft and the grand plan's Phase 5a points at it. Pieces exist (an `ExtensionFormat` metadata layer, `Format.extension_name`, the HTML theme rebase, Reveal.js extension recognition), but real journal extensions contribute nothing because q2 reads only the plural `contributes.formats` (`bd-mamqirfz`), and early resolution ignores extensions (`bd-zgj7nfuv`). This epic builds the TeX family for the base format `pdf` only (D47).

**Preview infrastructure.**

- Typst PDF in preview: `POST /api/preview/pdf` (`crates/quarto-preview/src/pdf_preview.rs`), supersede-aware per path (a newer request cancels the running render through `quarto_core::stage::Cancellation` and `run_child` kills the child; the old request answers 409 `{"superseded": true}`); `render_blocking` renders into a per-request directory `<project>/.quarto/preview-out/<uuid>/` (`quarto-core/src/preview_out.rs`: removed on drop, swept after an hour at server start) with `ExecutionPolicy::None` and a `CHILD_DEADLINE`; post-render information travels in `X-Q2-Diagnostics` and `X-Q2-Stats` response headers.
- Hub-client: `PdfPreviewPane` (pdf.js, debounced recompiles; in the `q2 preview --ui editor` embed it calls the server route; in the browser-only host pandoc.wasm plus the typst worker compile in the browser), `DownloadController` (a framework-free state machine whose `working` status carries a stage and optional load or chapter progress), the viewer SPA's own `PdfPane` in `q2-preview-spa` (a separate pane from the embed's `PdfPreviewPane`, with its own fetch, banner and warnings list), `DiagnosticList` (one line per diagnostic; it reads code, title and problem, and ignores hints and details).
- The only streaming channel on the native side is the SSE reload channel of `q2 preview --static` (`static_mode/reload.rs`). Live share (`--share` / `--join`) splices raw bytes through an authenticated peer-to-peer tunnel (`join_frontend.rs`): `/ws` and `/api/*` cross it unchanged. The host's documented trust model: anyone holding the join string can ask the host to run renders, using the host's tools and project; code execution by guests is a host opt-in (`--records engine`, `preview.engine: auto`) with a startup warning; guest edits reach disk only with `--allow-edit`. A host ceiling for `execute: record-sources` already exists (`render_helper::set_record_sources_ceiling`, `Trust::Ceiling`; "guests may only narrow", request metadata ignored).

**knitr and the presenter.**

- `engine/knitr/target_route.rs` routes `latex`, `beamer`, `pdf` and `context` to fallback (knitr's finished markdown); adding a structured target is one entry in `STRUCTURED_TARGETS` plus corpus cases. The reason the code gives (kable and `df_print` choose LaTeX output by format) does not hold by default: `kable` returns a pipe table under every Pandoc target (ran 2026-11-18 with `rmarkdown.pandoc.to` set to `latex` and to `context`; `knitr.kable.force.latex` is set nowhere). But the structured path is not ready for LaTeX: `image()` in `engine/knitr/pieces_map.rs` maps `png`, `jpg` and `svg` only, so a `.pdf` figure sends its chunk to the fallback; the presenter has no writer for `text/latex` or `application/pdf` and ranks both after the images (`inline.rs:112`, where Quarto 1 ranks them first); a Python kernel is never set up for PDF output; q2's qmd rejects bare TeX (`Q-2-41`) where Quarto 1 relies on Pandoc's `raw_tex`; and the corpus reports a LaTeX target as `Fallback` and counts it `not_compared` until the route is flipped. `LATEX_TARGETS` includes `context`.
- The shared presenter (`presenter/`, about 12.6k lines) already carries an `InlineTarget { to_html, to_latex, to_markdown }` through options, cell step and document, including a port of Quarto 1's `displayDataMimeType` for LaTeX targets (its LaTeX list is `pdf`, `latex`, `beamer`; the port orders the types wrongly), and it already reads and emits `fig-pos` on figures. Native Jupyter presents through it for every target. KNR-3 decision 8 already puts the output format on each structured unit as a flat option, so the unit hash question is settled. The corpus runner compares frozen live markdown per (fixture, format) pair (`live/<name>.<format>.md`, where `name` includes the group) and has `KNR_FORMAT=pdf`, an experiment that runs every fixture under one format and applies no format defaults; verifying a LaTeX target before the flip therefore takes a local experiment (plan 9.3) and does not need our LaTeX writer. The Julia parity runner compares `html`, `gfm`, `revealjs` and `typst` and extracts `docx`, `pptx` and `epub`; it has no TeX case.

**CI.** `test-suite.yml` pins `PANDOC_VERSION` ("3.13") and `TYPST_VERSION` ("0.15.1"), with a lint keeping the pandoc pin in agreement across CI, dev-setup and README; typst's L-tier tests need a real binary. There is no TeX in CI. A repo rule says a new gating CI step needs its `cargo xtask verify` counterpart in the same commit. Windows is not in CI. The `quarto-test` crate already has PDF assertions (`pdf_regex`, `pdf_text_position`, `pdf_metadata`).

**The development machine** has a TinyTeX under `~/Library/TinyTeX` (installed by Quarto 1; `xelatex`, `lualatex`, `pdflatex`, `latexmk`, `tlmgr`, `biber`, `bibtex`, `makeindex`), `rsvg-convert`, pandoc 3.13 and typst, but no `context` and no `tectonic`.

**Quarto 1** (`external-sources/quarto-cli`, now on `main`; tags `v1.11.3` to `v1.11.9` present).

- Between v1.11.3 and v1.11.6 the pdf and beamer template trees, `src/format/pdf`, and the latex Lua files did not change; only `latexmk/parse-error.ts` (+123/-24) and `latexmk/pdf.ts` (+13) changed. Between v1.11.6 and v1.11.9, `pdf/pandoc/template.tex` gains 8 lines and `parse-error.ts` and `pdf.ts` change again (relevant only if q2 moves its pin).
- The recipe (`src/command/render/output-tex.ts`): for `to: pdf` the writer becomes `latex` (or `context`); Pandoc writes `<texSafeFilename(stem + variants)>.tex` (`src/core/tex.ts`: ``[ <>()|\:&;#?*'\\/]`` become `-`); the driver compiles it; the PDF is renamed to the requested path; the `.tex` is deleted unless `keep-tex`; verapdf validation runs when a standard was applied. `useQuartoLatexmk` requires `to` to be `beamer` or `pdf`, `output-ext` equal to `pdf`, `latex-auto-mk` not false, and a latex-family engine (`isLatexPdfEngine`: `pdflatex`, `xelatex`, `lualatex`, `latexmk`). `format.pandoc.pdf-engine` defaults to `lualatex` at the format level and `pdflatex` at the engine-resolution fallback.
- `tectonic` has no references in Quarto 1's render code, only in the schema enum: it falls to the default recipe where Pandoc builds the PDF, with none of Quarto's LaTeX extras (the `formatExtras` gate is `isLatexPdfEngine`). `pdf-engine: context` has its own recipe (`context <file> --purgeall --batchmode`, one run). `latex-auto-mk: false` also hands the build to Pandoc, but Quarto 1 still registers `pdfLatexPostProcessor` for latex engines, which then runs on the PDF file Pandoc wrote (not verified at run time; no test covers the `false` path).
- The standalone `quarto-latexmk.ts` command (executable name `tinitex`, sic) is not wired into Quarto 1; its flags are the vocabulary the new CLI reuses.
- Lua format predicates (`_format.lua`): `isLatexOutput()` is `FORMAT == "latex" or "beamer" or "pdf"`, where `FORMAT` is Pandoc's writer name; the format-identifier checks serve only email, dashboard, gfm and hugo-md. So a `context` writer makes the LaTeX-specific Lua inert, and `font.lua` compares `quarto.doc.pdf_engine()` with `"lualatex"` for font handling.
- Full Quarto 1 detail lives in the research notes above.

**The R package `tinytex`** (`external-sources/tinytex`, read from `main`): `latexmk(file, engine, bib_engine, engine_args, emulation, min_times, max_times, install_packages, pdf_file, clean)` emulates `latexmk` in R: one engine run, the index pass, the bibliography pass (inferred from `.bcf` or `.aux`), then a loop that always runs the engine once more and reruns only when the log says "Rerun to get", "Please (re)run" or "Rerun LaTeX."; it deletes only auxiliary files its own run created; `tectonic` short-circuits the loop; non-TeX-Live distributions work without auto-install. It has no CLI. Quarto 1's TypeScript is a port of it that has absorbed some later fixes and added Quarto-only handling.

**Pandoc** (`external-sources/pandoc`, `src/Text/Pandoc/PDF.hs`): the engines Pandoc accepts for LaTeX are `pdflatex`, `lualatex`, `xelatex`, `latexmk`, `tectonic` (plus `-dev` variants in code); its own rerun loop caps at four runs and has no bibliography or index pass and no package install; ConTeXt and tectonic have their own functions. Pandoc runs with `TEXINPUTS` set to its temp directory first.

**Strands that already exist and matter here:** `bd-6s1fi9c7` (installer framework, TinyTeX first), `bd-zgj7nfuv` (extensions in early resolution), `bd-pyxh7mit` (many declared `q2 render` flags are silently ignored, including `pandoc_args`), `bd-k8ui7n5m` (repeated `-M` keys replace each other), `bd-lo1cs7u5` (knitr route for context), `bd-4y5scdhp` (knitr route for pptx; `main` already presents pptx from the record, so check whether it still needs closing), `bd-ka76vcrp` (knitr route for other targets), `bd-5aklrxgi` (number sections), `bd-wqdi1pd2` (crossref presentation options), `bd-mamqirfz` (the `contributes.format` alias), `bd-x8ft1hvi` (PDF preview tracking, now in scope here).

## Decision log

Decisions are grouped by topic. Dates are 2026-11-17 unless noted; "(Gordon)" marks a decision made directly.

### Scope

- **D1. In scope:** `latex`, `pdf`, `beamer` and `context` formats; engines `pdflatex`, `xelatex`, `lualatex`, `latexmk` (per-pass engine), `tectonic`, `context`; preview in the native `q2 preview` modes (not the `--hub-url` mirror, D48); the knitr LaTeX lift (block 9) as an independent block; the early-resolution and per-format-target refactors; the `tinytex-rs` crate and `tinytex` CLI; documentation. (Gordon)
- **D2. Out of scope (deferred; strands to file, listed near the end):** the External PDF engines (`wkhtmltopdf`, `weasyprint`, `prince`, `pagedjs-cli`, `pdfroff`; q2 reports "not supported yet", and Gordon wants a better design than the dispatch), book projects for the TeX family, verapdf validation (requesting a standard is in scope), DVI output, the installer (`bd-6s1fi9c7`), real `latexmk` delegation (R's `emulation = FALSE`, **cut**), extension participation in early resolution (`bd-zgj7nfuv`), a `latex.wasm` browser host (left open on purpose), mapping LaTeX errors back to `.qmd` lines, cross-process `tlmgr` locking, level-2 file-read confinement for shared previews, SSE for progress, warm-build measurement. Also out: section numbering (`bd-5aklrxgi`), crossref presentation options (`bd-wqdi1pd2`), and format extensions such as journal templates (D47; the Phase 5a stub, `bd-mamqirfz` and `bd-zgj7nfuv`).
- **D3. Book projects:** a book project with a TeX-family format is rejected for the whole-book scope with the existing `Q-5-33` error ("Format Not Supported by Book Projects"; `is_supported_format` allows `html`, `typst` and `epub` only), as docx and pptx are. A chapter or a named file renders as a standalone document. No new error. `single_file_render.rs` already anticipates `Pdf` for `top-level-division`, which the book-latex strand can reuse.
- **D4. Beamer and ConTeXt are in this epic** (Gordon), as plans 7.1 to 7.3 and with the details below. HTML-print and `pdfroff` engines stay deferred (Gordon).

### Principles

- **D5. The tinytex-over-Quarto principle (Gordon).** Below the `.tex` file (compile driver, `tlmgr`, distribution discovery, log parsing, engine handling) the R package `tinytex` is the reference wherever it is better, and Quarto 1's TypeScript contributes a clearly separated additional layer. Above the `.tex` file (YAML keys, formats, templates, Lua, defaults, what goes in the `.tex`) Quarto 1 is the reference, because `tinytex` has no equivalent. Where neither has an answer, decide on the merits and record it.
- **D6. Minimal invention.** No new vocabulary where Quarto 1 or `tinytex` has one (for example `latex-auto-install` and `--no-auto-install` are existing names). The `QUARTO_PDFLATEX`, `QUARTO_XELATEX`, `QUARTO_LUALATEX` and `QUARTO_LATEXMK` overrides the old P3 planned exist in neither tool and are dropped (Gordon). Binaries come from `PATH`, `latex-tinytex`, the platform-standard TinyTeX directories (probed by the crate), `TINYTEX_DIR` (R's name). Quarto 1's `QUARTO_TEXLIVE_BINPATH` is not adopted: Quarto 1 reads it only inside its TinyTeX installer, to set `tlmgr option sys_bin`, and never for discovery.
- **D7. Follow Quarto 1's behavior unless there is a reason not to** (Gordon). Documented departures: engine aliases `pdftex`, `xetex`, `luatex` are not accepted (R accepts them; they widen Quarto 1's enum and need normalizing in three places; a "did you mean" error covers the typo); `latex-auto-install` defaults off in shared previews (D34) and for non-writable installs (D45); tectonic goes through our driver (D17).
- **D8. Typo fix, no bug compatibility.** Quarto 1's KOMA opt-out list contains `"srcbook"`, a typo for `scrbook`, while a later check uses the correct spelling. q2 uses `scrbook`; document the divergence.
- **D9. Preferring AST transforms.** Per the repo's "no DOM postprocessor" rule, each fixup processor is evaluated for an earlier AST transform (in the `Finalization` phase, gated on family), but anything reacting to Pandoc's own LaTeX writer output stays a text pass. The default is a faithful text pass (D21).

### Terminology (used throughout; see also the glossary below)

- **D10.** *Engine* means the TeX engine (`pdflatex` and so on). q2 already uses "engine" for knitr and Jupyter execution (error subsystem `engine`, Q-18); in code the TeX type is `TexEngine`, and in prose it is "TeX engine" or "PDF engine". *Driver* means the loop that runs the engine, the bibliography and index tools, and the package installer. `latexmk` alone means the real Perl executable.

### Resolution and dispatch

- **D11. Early resolution is a general utility.** One `EarlyMetadata` view built once per document over the collected layers, with one precedence rule (per layer, `format.<resolved key>.<path>` beats the top-level `<path>`, highest layer first, `null` handling defined once, an `include_runtime` flag), typed field declarations, one entry point (`early::resolve(location, content, requested)`) used by `render_to_file`, preview, the wasm exports and the test runner, and a parity test comparing each early field with what `MetadataMergeStage` produces on the same fixtures. `output-ext`, `format`, `book-scope` and record sources move onto it; `output-ext` stops being typst-only. (Gordon: "include the broad vision".)
- **D12. Extensions stay out of early resolution here** (Gordon). Phase A (format selection) is unchanged and intentionally blind to extensions. Phase B (format-scoped early fields) is designed to take an optional extension list later; strand `bd-zgj7nfuv`. Consequences handled now: the early selection is used only for **dispatch**; the engine name and options the compile stage actually runs are read from **merged** metadata (which includes extensions), and a disagreement between early family or route and merged values is a loud `tex` diagnostic, never a silent wrong render. Code is designed so that adding extensions to early resolution later changes nothing else. Extension formats are out of scope here (D47); the diagnostic is the guard for the one case that can occur now, a hand-written extension using the plural `contributes.formats` key that sets `pdf-engine`.
- **D13. The dispatch is two independent axes** derived from the early selection (engine, `latex-auto-mk`, `output-ext`) and the format identifier:
  - **Family** (decides the intermediate writer, whether Quarto's LaTeX extras apply, whether the `.tex` fixups can run): **Latex** (`pdflatex`, `xelatex`, `lualatex`, `latexmk`, `tectonic`), **ConTeXt** (`context`), **External** (reserved, deferred).
  - **Route** (who produces the PDF): **Ours** (Latex family and `latex-auto-mk` not false; ConTeXt as a single `context` run), **Pandoc** (everything else, including `latex-auto-mk: false`), or **None** (stop at the `.tex`, when `output-ext` is not `pdf`, or for `format: latex` and `format: context`).
  - The writer is a function of format and family: `pdf` with Latex family writes `latex`; `beamer` writes `beamer`; `pdf` with ConTeXt writes `context`; `latex` writes `latex`; `context` writes `context`. Invalid combinations (a `beamer` document with a non-Latex engine such as `context`; `pdf-engine: typst`; an unknown engine value; External engines) are errors in the `tex` subsystem. The dispatch is a **pure function** usable without a `Format`, so the hub's format table and preview resolve through the same code.
  - Format defaults come from the format identifier and apply for every engine (`default-image-extension: pdf`, the `graphics` and `tables` variables, execute defaults `fig-width: 5.5`, `fig-height: 3.5`, `fig-format: pdf`, `fig-dpi: 300`, `block-headings: true`, the `pdf-engine: lualatex` default); the engine-gated extras (KOMA defaults, template partials, the `.tex` fixups) apply for the Latex family only. The format default `pdf-engine: lualatex` must be injected into the merged metadata and into the filter params blob through a `FilterParamsContributor` (Lua's `font.lua` reads `quarto.doc.pdf_engine()`, which reads only the blob; `FilterParamsBuilder::build` does not copy document metadata); the stage's mismatch check fires only when merged metadata explicitly sets a different value, never when it is absent or was injected as a default (the injected value carries generated provenance, so the check can tell it from an explicit one).
- **D14. `output-ext` is a dispatch input.** Compiling requires `output-ext: pdf`; any other value stops at the `.tex`, as typst does for a non-`pdf` extension.
- **D15. `latex-auto-mk: false` means Pandoc builds the PDF** (Gordon: "follow Quarto 1 and leave it to Pandoc"). The `.tex` fixups cannot run on a file Pandoc compiles itself, so the route skips them entirely (Quarto 1 appears to run its postprocessor on the PDF, which is a bug we do not copy). The Latex family keeps the template and KOMA extras; only the text pass, auto-install, bibliography and index passes are lost, and docs say so. The Pandoc route needs an absolute path to the engine (TinyTeX is usually not on `PATH`) found through the crate, with `PATH` and `TEXINPUTS` carried in the request's `env`; a missing engine yields our `tex` error, not Pandoc's generic failure. Ignored keys (`latex-min-runs`, `latex-max-runs`, `latex-clean`, `latex-makeindex*`, `latex-input-paths`, `keep-tex`) produce a quiet informational notice.
- **D16. Real `latexmk` delegation (R's `emulation = FALSE`) is not done** (Gordon). `Engine::Latexmk` keeps Quarto 1's meaning: run `latexmk` as the per-pass engine inside our driver. There is **no standard driver interface** among `latexmk`, `tinytex::latexmk()`, Quarto 1's driver, Pandoc's loop and `tectonic`, so the new CLI is a new interface, not a drop-in `latexmk`.
- **D17. Tectonic follows R, not Quarto 1** (Gordon): family Latex, route Ours, the crate short-circuits (one `tectonic` call, then check the PDF), and Quarto's templates and fixups apply. This is deliberately better than Quarto 1, where tectonic gets none of the extras. It is untested against Quarto's templates (they default to `lualatex`; tectonic is XeTeX-based), so plan 6.10 carries a fixture with a callout, a citation and a crossref float.
- **D18. Distributions without `tlmgr`** (MiKTeX and others): the crate compiles with the engines it finds on `PATH` and skips auto-install, as R does. Not an error.
- **D19. ConTeXt:** `pdf-engine: context` runs `context <file> --purgeall --batchmode` once through our own recipe, as Quarto 1 does (keeping `keep-tex` and the output directory behavior); no template tree, no fixups, no driver loop, no auto-install. `format: context` takes its family from the format (fixing Quarto 1's apparent accident of inheriting the LaTeX extras), and ConTeXt output gets the generic Lua renderers because the vendored Lua has no ConTeXt branch. Needs a `FormatIdentifier::Context`.
- **D20. Early-engine edge cases:** `--pdf-engine` and `--pdf-engine-opt` (repeatable) after `--` are mapped onto the runtime metadata layer, as Quarto 1 does (D46), and `-M pdf-engine:...` works too; the flags append to the document's values, as in Quarto 1 (D46), while repeated `-M pdf-engine-opt:...` replaces (`bd-k8ui7n5m`), so several options through `-M` are one array, `-M 'pdf-engine-opts:[-a,-b]'` (the docs say so, and `bd-u457m5l4` simplifies them when that strand is fixed). A path-valued `pdf-engine` is an invalid value; the error points to `PATH`, `latex-tinytex` and `TINYTEX_DIR` (not `QUARTO_TEXLIVE_BINPATH`, which D6 does not adopt).

### Writer, templates and fixups

- **D21. The `.tex` postprocessor is reimplemented in Rust** as a separate `TexFixupStage` (Gordon, original Decision 3), faithful to Quarto 1: all six Lua-to-TypeScript marker pairs (`%quarto-define-uuid:`, `%bib-loc-124C8010`, `{?quarto-cite:key}`, `5CB6E08D-list-annote-N`, `% quarto-tables-in-margin-AB1927C9`, and the `%quartopost-sidecaption-206BE349` begin and end pair of plan 4.4) and the standalone line processors, in Quarto 1's order, in two passes. The vendored Lua is patched only per pair if one proves awkward. The stage is a plain text transform with no subprocess and no native-only gating, so a browser host could produce a `.tex` later; it sits after `PandocWriteStage` in the stage list of every format that writes a LaTeX `.tex` (`latex`, `pdf`, `beamer`) and is skipped when the route is Pandoc.
- **D22. Templates:** vendor Quarto 1's `template.tex` plus 15 Quarto-division `.tex` partials and 7 Pandoc-division `.latex` partials from `src/resources/formats/pdf/pandoc/` at v1.11.6 (the `latex.template` and `latex.common` reference copies are skipped), and the beamer tree (`beamer.template`, the same partials minus `document-metadata`). Staged by override-by-name (Pandoc resolves `$partial()$` relative to the template directory), recorded in `resources/vendored.toml` with a README, and bookkept by the lint ("Ours vs. pinned"), including the coupling of the Pandoc-division partials to the pinned pandoc version (3.13). Use the existing embed-and-materialize pattern (`pandoc_filters/{mod,bundle,harness}.rs`, `TYPST_TEMPLATE_DIR`).
- **D23. Output naming** (Quarto 1's recipe, `output-tex.ts`): for route Ours, Pandoc writes `<texSafeFilename(stem + variants)>.tex` beside the source; the driver compiles it there; the PDF is renamed to the requested path; the `.tex` is deleted unless `keep-tex` is set, in which case it stays beside the source; `latex-output-dir` names the engine's `-output-directory` and the PDF is moved to the requested path. In route Pandoc, Pandoc writes the final PDF directly.
- **D24. Write-to-compile hand-off:** a `TexJob` carried on `RenderedOutput` holds the `.tex` path, the final path, the keep policy, the bibliography policy inputs (notably whether q2's citeproc already resolved the citations; the boolean chooses the `Bib` policy and is not a writer suffix, because only typst has a `citations` extension, D42), the bibliography files, and the engine selection. The `Bib` policy mirrors Quarto 1: `cite-method: natbib` means `bibtex`, otherwise `biber`, `Skip` when citeproc resolved; the crate's `Infer` is only the stand-alone fallback. Quarto 1's validation error (citeproc true plus an explicit bibliography engine) is replicated.

### Compile, crate and diagnostics

- **D25. The crate** is a general-purpose library with no q2 dependency, in `posit-dev/tinytex-rs` (public, or private with access for the agents; Gordon creates it), blocking (no async), with injected `Exec` (subprocess), `Observer` (events) and, with the `install` feature, `Fetcher`. A faithful port of the live R algorithm merged with Quarto 1's extra layer per the design note's tables. q2 pins a git revision until it is published (q2's earlier externalized crates were published and consumed as version dependencies). Details are in the design note and block 5.
- **D26. Decisions added in this session for the crate:** `CompileRequest` is the serializable contract (the library takes it; the CLI parses flags into it); `Exec` and `Observer` are `Send + Sync` (Pass 2 renders on rayon workers); `Exec` has a default method `interrupted()` so that lock waits and the compile loop can stop on cancellation, and q2 injects an `Exec` that wraps `run_child` with `Cancellation`, deadline and limits (so cancellation and deadlines need no crate-side hook); a process-wide lock keyed by distribution root serializes `tlmgr` install, update and format-rebuild operations (never a compile), taken at the top-level operation with a witness token passed to inner steps (std `Mutex` is not re-entrant), recovering from poisoning, and wrapped in a guard type so a cross-process file lock can replace it later; no async regime is committed.
- **D27. Concurrency reality:** Pass 2 (`pass2_renderer.rs`) renders documents in parallel on a rayon pool, and preview can render several paths at once, so concurrent auto-installs into one TinyTeX are a real risk; hence D26's lock for installs and D52's compile lock (one TeX build at a time), which also covers the first run of LuaLaTeX building its font database.
- **D28. Diagnostics:** a new `tex` error subsystem (not `pandoc`/18; the old plans mislabeled the subsystem: 18 is `engine`, and Pandoc is 20). Typst has its own (`Q-21-*`), and the precedent holds. About ten codes, numbers assigned at implementation (the catalog's highest was Q-27): citeproc margin citations not supported yet (D42); TeX engine not found; no TeX installation detected; LaTeX compile failed; package installation failed (with a reason: failed versus disabled); bibliography or index pass failed; engine settings disagree (early versus merged); unsupported `pdf-engine` value; invalid format and engine combination; the build timed out or was cancelled. Each code needs its `docs/errors/tex/Q-N-M.qmd` page and `docs/_quarto.yml` sidebar entry in the same commit (lint). The first plan creates the subsystem and reserves the numbers so parallel plans do not collide. A Pandoc-built PDF that fails arrives as `Q-20-3` and needs no new code.
- **D29. What diagnostics show** (follow Quarto 1, or `tinytex` where better): failure carries the stage (Quarto 1's wording: "missing packages (automatic installation failed)", "(automatic installation disabled)", "error generating bibliography", index errors, "no output produced"), every `!` block with its hints (R's block-per-`!` extraction, bounded; hints: unsupported Unicode, inline math, Ghostscript, luaotfload fallback), a bounded log excerpt, and the **log file path**. The message for a failed build names that log, which lies in the engine\'s output directory: beside the source, or in `latex-output-dir` when it is set (D44). Success warnings are the union: R's full set (every `LaTeX Warning:` and `Package X Warning:` block up to the blank line, except `fixltx2e`, `caption` and `hyperref`; box warnings do not match), plus Quarto 1's hyphenation, PDF/UA accessibility (Quarto wording: `fig-alt`, `lang:`) and max-runs messages. The log is kept when a build fails, and always under `latex-clean: false`. A success with warnings prints them with a hint to set `latex-clean: false` and keeps nothing: Quarto 1 removes the log on success, and this departs from R, which keeps it when there are warnings. Warnings are uncoded, as typst's are.
- **D30. Config keys and mapping** (keep Quarto 1's exact key names): `latex-auto-mk`, `latex-auto-install`, `latex-min-runs`, `latex-max-runs`, `latex-clean`, `latex-makeindex[-opts]`, `latex-tlmgr-opts`, `latex-output-dir`, `latex-tinytex`, `latex-input-paths`, `pdf-engine[-opt[s]]`, `cite-method`, `keep-tex`. Run counts are total engine runs, first included, and a document that settles after one run is built once (Quarto 1's meaning; R's `min_times` and `max_times` count reruns after a first run, so R always runs the engine at least twice). These are config-authored paths: the target hooks must resolve them with `resolve_config_path` (the `config-path-base` lint covers `stage/` and `transforms/`), and the keys join the consumption-site inventory in `claude-notes/designs/path-resolution-model.md`. The crate builds `TEXINPUTS` and `BSTINPUTS` from `latex-input-paths` in Quarto 1's append form (the paths joined with `;` and a trailing `;`, which keeps the default path), and the document's directory needs no entry because the compile runs with it (where the `.tex` is) as its working directory.
- **D31. Accessibility and pdf-standard:** requesting a PDF standard is in scope (normalization into `variables.pdfstandard`, precedence render then metadata then `QUARTO_PDF_STANDARD`, `pdf-standard-applied` metadata); the crate returns structured accessibility warnings; q2 words them. Validation with verapdf is deferred.

### Preview and shared sessions

- **D32. Every native preview mode works** (Gordon): the editor embed, static, viewer, `--join` and `--share`. The `--hub-url` mirror is out of scope (D48). The render path is the server route generalized from typst: a declared `pdf` resolves to a new artifact key `latex-pdf` (one key for every TeX-family PDF; the server re-dispatches from the document's resolved selection), the `typst_target` option generalizes into a requested-artifact option (`Pdf` or `Source`), and the embed's `PreviewRouter` sends any PDF artifact key to the PDF pane. **No fourth `FormatClass`**: the browser-only host reports `latex-pdf` as unavailable (a capability of the host, with the existing `neither` message naming the format), and a future `latex.wasm` host just reports it producible. Hub-scope (browser-only hub-client compile) is unplanned and left open. `q2 preview --static`, whose gate today admits only html, revealjs, dashboard and typst, is extended to TeX PDFs and follows `q2 render` behavior, not the preview rules of D33.
- **D33. Preview mechanics** (Gordon): the PDF route renders in place, as `q2 render` does and as Quarto 1's preview does (an ordinary render whose PDF is then served): intermediates and the final PDF live at their normal locations, with no per-request directory for TeX. A separate output directory was tried and dropped: `bibtex` and `makeindex` refuse to write outside the working directory under TeX Live's default `openout_any = p` (ran on a local TinyTeX), so a bibliography or index document in a subfolder would fail. Auto-install runs **with progress**. Builds are not forced cold: Quarto 1 and R clean the auxiliary files by default, and `latex-clean: false` keeps them. Preview ignores `latex-output-dir` and `keep-tex` (a document cannot name a host write location) and honors `latex-clean: false`. TeX builds run one at a time (D52). A preview render has ONE deadline for the whole compile, 600 seconds by default; the host sets it with the environment variable `QUARTO_PREVIEW_TEX_TIMEOUT` (whole seconds; `0` means no deadline; an invalid value stops `q2 preview` from starting), read once at server start. Time spent waiting for the compile lock does not count. Typst and Pandoc children keep `CHILD_DEADLINE` (120 seconds). A superseding request cancels a running engine, but `tlmgr` operations that change the installation (install, update, format rebuild) are not killed by it; the deadline still applies to them, so the replacement waits for them. `--static` follows `q2 render`: no deadline, and `keep-tex` and `latex-output-dir` are honored.
- **D34. Shared-session policy ("level 1").** With `--share`, the keys that choose or configure executables (`pdf-engine-opt(s)`, `latex-makeindex*`, `latex-tlmgr-opts`, `latex-input-paths`, `latex-auto-install`) are honored only from the **host's** runtime layer (`-M`), captured **server-side at startup** (a `host_tex_policy` like `host_record_sources`; request-supplied metadata is never trusted for them, because a guest could forge it); values from every lower layer (the document, the `_metadata.yml` chain and the project file `_quarto.yml`, which a guest with an editing session can change) are ignored with a notice. Auto-install is therefore **off by default in shared sessions**, reversing Quarto 1's default of true; the host allows it with `-M latex-auto-install:true` and the preview prints a startup warning like the `engine: auto` one. Shell escape falls out of the same rule (it is an engine option); TeX Live's default restricted shell escape is left alone (do not pass `-no-shell-escape`, which would break `epstopdf` conversions). The ceiling is session-wide, so even the host's own document cannot enable these without `-M`, as with `record-sources`. A guest needing a missing package gets the normal `tex` diagnostic naming it plus a line saying installation is off for shared previews. Level 2 (confining reads with `openin_any=p` and `openout_any=p`) is deferred (strand); it needs experiments. Until then these stay open to a guest and are documented as accepted: `\input` and `\includegraphics` of any path the TeX process can read, bibliography and CSL paths, remote image fetching (D43: the vendored Lua filter makes a request on the host's behalf for a guest, with no scheme, address or size limits yet), and tectonic's own bundle downloads (a `pdf-engine: tectonic` build fetches without `latex-auto-install`). `latex-output-dir` and `keep-tex` need no gate, because preview ignores them (D33). The compile's deadline and limits apply to TeX through the injected `Exec`. `pdf-engine` is not restricted: a guest-chosen `latexmk` reads a `latexmkrc` from the project directory, and with `--allow-edit` a guest can write one (accepted: live share is full trust). Builds run in place, so a guest's build writes its intermediates, and any file TeX writes with `\openout`, into the host's project directory (accepted). `q2 preview` accepts `-M` together with `--ui editor` for the host-policy keys only, which the server applies as the host policy (the other `-M` keys, `--to` and `--profile` stay refused there); `bd-y9t3phy4` asks whether to build the editor-side overlay so that any `-M` works in the editor. A `--share` host that can preview TeX gets a startup `note:` saying that guests' documents run TeX as the host. Live share is documented as a full-trust mode.
- **D35. Progress channel.** v1 is **polling**: the per-path slot (`PathSlot`) holds a progress snapshot (the serialized crate `Event`, or a waiting state while another build holds the compile lock, D52), and the pane polls a status endpoint every half second or so; moving to SSE later changes only the transport. In the browser, the `DownloadController` `working` status gains an optional progress field, throttled like its existing load progress. For `q2 render`, the same `Observer` events map onto q2's logging (Quarto 1 prints progress lines like "updating tlmgr" and "installing package").
- **D36. The cost of TeX in preview is a design matter, not something to hide** (Gordon): progress, diagnostics and a deadline are the answer; no hacks.

### The CLI

- **D37. `tinytex`** is the binary name (the R package is not an executable, so there is no `PATH` collision; Quarto 1's `kExeName` "tinitex" looks like a typo of it and is not carried over). One binary, subcommands mirroring the API modules: `compile <file.tex>`, `detect`, `tlmgr <op>`, `log <file.log>`; `install`, `uninstall`, `update` arrive with the installer milestone. Flags come from Quarto 1's `quarto-latexmk` (`--pdf-engine`, `--pdf-engine-opt`, `--bib-engine`, `--index-engine[-opt]`, `--min`, `--max`, `--output-dir`, `--no-clean`, `--no-auto-install`, `--tlmgr-opt`), plus `--pdf-file`, `--input-path`, `--tool name=path`, `--request`, `--print-request`, `--json`, `--events json`, `--timeout`. `--bib-engine` takes the program (`bibtex`, `biber`, `infer`, `skip`), not Quarto 1's citation method. `--no-auto-mk` is not a flag (Quarto 1's parser reads it and nothing uses it). There are no `latexmk`-style aliases (`-outdir`, `-pdf`, `-xelatex`, `-lualatex`): they would be a second spelling of flags that already exist, and they can be added if R's maintainers ask. The CLI is a thin layer: every flag sets exactly one `CompileRequest` or `Config` field; output is the library's serialized types; parity is tested through `--print-request` and a flag-coverage walk of the `clap` definition.
- **D38.** Stdout carries the result (JSON with `--json`, else the output path); stderr carries progress and diagnostics. Exit codes: 0 success, 1 LaTeX compile failure, 2 usage error, 3 environment problem (no TeX, tool not found), 4 cancelled or timed out. Every JSON output carries an integer `schema` field starting at 1, unstable until the first release R and Quarto 1 pin; error objects carry the stable error code. `--timeout <seconds>` is a whole-command deadline passed to the default `Exec`. Packaging: one package, library plus a `[[bin]] name = "tinytex"` behind a `cli` feature (`required-features`) so `clap` stays out of q2's dependency tree. The CLI is built after the q2 compile plans have exercised the API (a stable JSON shape before real use would freeze too early); its serialization groundwork lands with the compile module. q2 links the **library** and never runs the binary. R and Quarto 1 would wrap the binary; delivery is for their maintainers, which Gordon discusses out of band (no strand).

### knitr

- **D39. The knitr LaTeX lift is block 9** (Gordon; amended by D53). Its knitr part, plans 9.1 to 9.5, is independent of the other blocks: it touches `engine/knitr/` (routing, the R capture scripts and the record adapter `pieces_map.rs`), `presenter/` and the corpus, and none of the target, dispatch, template or compile code, and it depends on nothing in this epic to begin. Its items: one classification of the TeX output targets that feeds the route, the presenter and the R scripts (9.1); the presenter's `fig-pos='H'` default (Quarto 1 does it twice, in the knitr hooks and in the Jupyter path; it belongs in `presenter/options.rs` because the rule depends on chunk options), LaTeX sizes to percentages, the Quarto 1 display-data ranking with its shared fixture and TypeScript port, the `text/latex` and `application/pdf` writers, and the rule that fences raw TeX (9.2, D54); PDF figure files in the record adapter, raw LaTeX results, animated figures (an `{=latex}` block plus an `animate` dependency that rides the knitr includes channel), widget screenshots and the `tbl-` step (9.3); adding the four targets to `STRUCTURED_TARGETS` with corpus goldens, a stay-out rule for a target that cannot meet the parity bar (knitr decision 26: Identical and SyntaxLevel only), a drift test for the two copies of the `fig-pos` rule, which cache levels are recorded, and the retirement of the fallback diagnostic (9.4); the docs and the ConTeXt route, `bd-lo1cs7u5` (9.5). There is no table-dialect item: `kable` returns pipe tables under every Pandoc target. Three plans are not independent: 9.6 renders through the compile stage; 9.7 (Jupyter kernel setup, in `engine/jupyter/`) follows 9.2; 9.8 (Julia, `JULIA_PRESENTED_TARGETS` and the parity runner) needs blocks 3, 6 and 7.

### Process

- **D40. The early-resolution and `PandocTarget` refactors are part of this epic** (Gordon), with the following shape (the typst-gated seams outside `prepare()` are plan 3.8, D43). `PandocTarget` is an **enum** with one module per format and a table-driven `Generic` target for the roughly 35 trivial writers (not trait objects: the set of formats is closed, target-specific inputs stay typed, exhaustiveness forces handling when a format is added). It covers the seams of `prepare()`, the writer and invocation arguments, and the per-format forwarded-argument rules in `format_defaults.rs`; stage lists (finding B1: identifier-based) and the self-gating AST transforms are deliberately left alone, which makes the factoring acknowledged-partial. It keeps the existing order of side effects exactly (section numbering mutates metadata before the params builder reads it; the typst citation check mutates blocks), keeps the two-phase prestep (I/O) then pure `prepare`, stays wasm-pure, and attaches through **one constructor** used by every call site (the target is held on `Format` as `pandoc_target: Option<PandocTarget>`; `from_format_string` leaves it empty, and `prepare()` errors for a hybrid format that has none) (preview routes, wasm entries, book single-file render, the test runner), with a hybrid target a required input to `prepare()` so a missing site fails to compile or fails a test. The typst goldens and Pandoc recordings are the guard: any golden change means the refactor is wrong.
- **D41. Verification culture.** End-to-end rule from `AGENTS.md`: exercise features through the real binary and inspect output (a PDF can be inspected with the Read tool or the `quarto-test` PDF assertions). Snapshot changes are reported with counts. Windows is not in CI, so platform code is cross-checked (`cargo clippy ... --target x86_64-pc-windows-msvc`). Plan files render with `q2 render --strict`.

### Decisions of 2026-11-18 (the errata resolution)

Gordon decided D42 to D48; D49 was decided during the same review.

- **D42. Citations for the TeX family** (Gordon). Plan 3.7 owns them. `CiteprocDefaults` becomes per format; the `citeproc_resolved` boolean is computed for the `Bib` policy (no writer suffix exists for LaTeX); `cite-method` reaches Pandoc through the defaults path. `citation-location: margin` works with `cite-method: natbib` and `biblatex` in version one (the fixup stage rewrites `{?quarto-cite:key}`); with citeproc it produces a `tex` diagnostic (reserved code 9, "not supported yet") and renders ordinary citations. The gap is listed under differences from Quarto 1.
- **D43. Seams that branch on typst** (Gordon, with the route refinement). Plan 3.8. When a compile follows (route Ours), the TeX family takes the typst treatment only where it applies: the output-tree resource copy is skipped (the engine finds files beside the source, which is its working directory), images already beside the source are kept, and the `.tex` beside the source gets source-relative references. There is no Rust prefetch of remote images. Quarto 1 handles them for the PDF path in the vendored Lua filter `pdf-images.lua` (it fetches through `pandoc.mediabag` and the bytes land under `<stem>_files/mediabag/`), and q2 vendors that Lua; Pandoc downloads them itself on the Pandoc route. History: Pandoc's PDF path has downloaded remote images since 1.12 (2013); Quarto's recipe of writing a `.tex` and compiling it (2020) lost that, and Quarto added the Lua replacement in 2022. That filter runs for every TeX writer (`is_format("pdf")` is true for the writers `latex`, `beamer` and `pdf`, `_format.lua`), so a `format: latex` document gets the same treatment: the fetched bytes land under `<stem>_files/mediabag/` beside the kept `.tex`, which refers to them. For `format: latex` (route None) the output is a user-kept `.tex`, so other resources are treated as for a non-compiled format (relative resources are copied as for HTML).
- **D44. Build location and opt-ins: Quarto 1's** (Gordon, reversing a first design that built in a separate directory under `.quarto/`). The build happens in the document's directory with all artifacts there (`output-tex.ts`, `latexmk/pdf.ts`): Pandoc writes the `.tex` beside the source, the engine runs there, the PDF is renamed to the requested path, the `.tex` is deleted unless `keep-tex`, and the auxiliary files are cleaned unless `latex-clean: false`. Opt-ins use Quarto 1's vocabulary and invent no key: `latex-clean: false` keeps the auxiliary files and the log; `keep-tex: true` keeps the `.tex`; `latex-output-dir` names the engine's `-output-directory` (the PDF is moved to the requested path); `--debug` (which q2 parses but does not implement; Quarto 1 forces `keep-md`, `keep-tex` and `keep-typ` in `config/metadata.ts:129-134` and disables latexmk cleaning) implies `latex-clean: false` and `keep-tex: true` for TeX output, and the other keeps stay with `bd-pyxh7mit`. A failed compile keeps its log, and the message names it. Quarto 1's hazards are accepted and documented, not guarded: a hand-written `<stem>.tex` beside `<stem>.qmd` is overwritten and, without `keep-tex`, deleted, and `format: [latex, pdf]` on one document collides the same way; `bd-mfwe9mp4` (render several formats in one invocation) holds the note to do better when that feature exists. The separate-directory design failed for two concrete reasons (both ran on a local TinyTeX): TeX does not search `TEXINPUTS` for names that begin with `./` or `../`, and `bibtex` and `makeindex` refuse to write outside the working directory under `openout_any = p`.
- **D45. `latex-auto-install` default** (Gordon). On when the distribution is writable (`Distribution::is_writable`), off otherwise, with the diagnostic naming the missing package. An explicit `true` still tries. Quarto 1 defaults it on whenever TeX Live is present; R defaults it on only when writable (D5 prefers R below the `.tex`).
- **D46. Engine flags** (Gordon). `--pdf-engine X` and `--pdf-engine-opt Y` after `--` are mapped onto the runtime metadata layer, as Quarto 1's `flags.ts` does. General `pandoc_args` forwarding and the other flags that parse and do nothing stay with `bd-pyxh7mit`. The `--pdf-engine-opt` flags after `--` append to the document's `pdf-engine-opts`, as Quarto 1's `pdfEngine()` does (the `--latex-makeindex-opt` and `--latex-tlmgr-opt` flags are unsupported, D51); plan 6.6 implements it, and `bd-k8ui7n5m` is why repeated `-M` of one key still replaces.
- **D47. Extension formats are out of scope** (Gordon). The TeX family is built for the base format `pdf`. When Phase 5a is built, a format extension's `template-partials` go through plan 3.4's staging and its `format-resources` (`.cls`, `.sty`) must reach the compile through `TEXINPUTS`; plans 3.4 and 6.5a carry that note.
- **D48. Preview details** (Gordon). The "Download as" menu offers `latex` and `latex-pdf` through the native download route; a `latex` document gets a read-only `.tex` source view in the embed (the browser-only host reports it unavailable); the `--hub-url` mirror is out of scope for TeX preview, because it runs standalone with no project root and renders in the browser, so it behaves like the browser-only host.
- **D49. Interim states.** Plan 6.5a admits `Pdf` before the Pandoc route (6.9) and ConTeXt (7.3) exist, so it returns explicit `tex` "not yet implemented" errors for route Pandoc and the ConTeXt family, which those plans remove. External engines keep their "not supported" error permanently. Tectonic needs no interim rule: the crate short-circuit serves it from 6.5a and 6.10 verifies it. Between plans 3.2 and 3.7 a LaTeX document with `citation-location: margin` renders without resolved citations. Until plans 3.4, 3.5 and 4.2 to 4.5 land, `--to pdf` builds with Pandoc's stock template and leaves the fixup markers unresolved, and plan 6.5a's fixtures use citeproc and plain content. The integration branch is local, so these interims are accepted.

### Decisions of 2026-11-19 (the first review of the plans)

Gordon decided D50 and D51. The review also corrected D3, D13, D20, D21, D28 to D30, D33, D34, D37, D44 and D49 in place.

- **D50. `q2 render` has no deadline for a TeX build** (Gordon). Quarto 1 has none, and a new key would break D6. Ctrl-C is the only cancellation, and `tex` code 10 reports it. Preview keeps a deadline (D33: 600 seconds for the whole compile, set with `QUARTO_PREVIEW_TEX_TIMEOUT`), and `tinytex compile --timeout` (D38) is the crate's own.
- **D51. Quarto 1 metadata defaults for the TeX family** (Gordon). The TeX target adds three Quarto 1 defaults that the earlier plans missed: `colorlinks: true` and `linkcolor: blue` for LaTeX output that is not beamer, unless `documentclass` is `book` or `scrbook` or the user set them (`pandoc.ts:1279-1297` at v1.11.6); `number-depth` becoming the `secnumdepth` template variable (`defaults.ts:92-98`); and de-duplication of `classoption` by option name, keeping the last (`pandoc.ts:1478-1491`). Not supported, and listed on the differences page: writing the PDF to stdout (`--output -`), and the command-line flags `--natbib`, `--biblatex`, `--latex-makeindex-opt` and `--latex-tlmgr-opt` (the `-M` keys work; `bd-pyxh7mit`).

### Decisions of 2026-11-20 (the second review of the plans)

Gordon decided D52 and reversed the build location of D44 (it is now Quarto 1's). The review also rewrote D7, D20, D23, D27, D29, D30, D32 to D35, D40, D43, D46 and D50 in place.

- **D52. One TeX build at a time** (Gordon). A process-wide compile lock, held by q2's compile stage and `Exec` adapter (plan 6.7, not the crate, which keeps only its `tlmgr` lock, D26), serializes TeX builds across project-render Pass 2 and preview, including the Pandoc-built route and ConTeXt. It protects the files every build in a directory shares (`missfont.log`, `texput.log`, files written with `\openout`) and the first run of LuaLaTeX building its font database (D27), and it is what lets preview build in place (D33). Time spent waiting for the lock does not count against the preview deadline, and a waiting build is visible in the progress snapshot (D35). Parallel TeX is deferred.

### Decisions of the knitr block review

Gordon decided D53 to D55. D56 records plan-level choices made while folding the review in; Gordon has not reviewed them.

- **D53. Block 9 scope after the review** (Gordon). Julia admission leaves plan 9.4 and becomes its own late plan, 9.8, which needs the TeX writers (blocks 3, 6 and 7) and a TeX extractor in the parity runner; Quarto 1's Julia engine already follows `toLatex` on its own route, so nothing is lost for users meanwhile. Jupyter kernel setup for PDF output (`set_matplotlib_formats`, the pandas LaTeX representation) stays in block 9 as plan 9.7, after 9.2, because without it the ranking and writers of 9.2 never fire for a real kernel. D39's independence now covers the knitr flip (9.1 to 9.5) only.
- **D54. Raw TeX in records** (Gordon, on the recommendation). Quarto 1 writes bare LaTeX into the markdown and relies on Pandoc's `raw_tex`; q2's qmd has no `raw_tex` and rejects it. The R side tags a result `text/latex` where it carries a reliable signal; the presenter fences `text/latex` and any passthrough markdown that is entirely raw TeX as `{=tex}` (not `{=latex}`: the LaTeX writer accepts `tex` and `latex`, the ConTeXt writer `tex` and `context`) for the two TeX classes only. The whole-string test is a small hand-written scanner, a deliberate subset of Pandoc's parser-driven rule (`Readers/Markdown.hs:1165`, `Readers/LaTeX.hs:164`), with no parser dependency: q2 links tree-sitter grammars and no LaTeX grammar or PEG crate. Other targets keep today's behavior, and the migration page documents the difference.
- **D55. `pdf` with `pdf-engine: context` is accepted as a LaTeX target for engines** (Gordon, with the mitigation). Engines receive the plain format string `pdf` (plan 9.1), as in Quarto 1. Tables are unaffected (pipe tables). Accepted limitations: knitr animations are dropped silently by the ConTeXt writer, `fig-pos` is added and ignored, and a Jupyter DataFrame can fail the compile. Mitigation: plan 9.7 skips the pandas LaTeX representation where the explicit `pdf-engine: context` is reachable when the kernel starts. No diagnostic; nothing can happen before plan 7.3, because plan 6.5a refuses the ConTeXt family until then. Plan 9.5 documents it.
- **D56. Plan-level choices of the review** (not yet reviewed by Gordon). The knitr corpus fixtures set `fig-format: pdf` explicitly, so plan 9.4 does not depend on plan 3.3 (3.3 re-runs the corpus); a knitr target that cannot meet the parity bar stays on the fallback and the plan records it; the corpus run that reports `Fallback` is not evidence, so plan 9.3 uses an uncommitted local experiment; plan 9.6 owns the gated knitr and Jupyter end-to-end tests and plan 3.2 owns making engine header includes reach the preamble; the class type is `TexOutputClass`, unlike the dispatch's family, and the format-string spelling difference (`+smart` versus `-smart`) is pinned and left unchanged.

### Decisions of 2026-11-22 (the interface review and the smoke-test port)

Gordon decided D57 to D64 and D66. D65 records choices made while folding the review in; Gordon has not reviewed them. The crate design note ([`../designs/2026-09-30-tinytex-rs-api.md`](../designs/2026-09-30-tinytex-rs-api.md)) carries the details of D57 to D60.

- **D57. One rule for every R-versus-Quarto-1 difference in the crate** (Gordon). Where Quarto 1's behavior is what q2 users get today, it is q2's default and R's behavior is an option of the crate (an enum or a flag on `CompileRequest` or `Config`, reachable from the `tinytex` CLI). The crate and CLI default to R's behavior, as the R package is their natural baseline, and q2 sets Quarto 1's explicitly in plan 6.6. Where the two agree, or one is simply ahead in function, the better one is taken without an option (batch `tlmgr install`, R's error blocks, the all-three bibliography trigger).
- **D58. New crate options** (Gordon). `Driver::{Builtin, Latexmk}` (R's `emulation = FALSE` delegation; `Engine::Latexmk` keeps Quarto 1's meaning), `Recover::{FirstRun, EveryRun}`, `OnBibFailure::{Error, Warn}`, `Clean::{Never, OnSuccess, Always}`, `KeepLog::{OnFailure, OnWarnings, Always, Never}`, `TlmgrUpdate::{Auto, Never}`, `Output::{Pdf}` (`non_exhaustive`, so DVI is additive) and `Config.prefer`. q2 sets `on_bib_failure` `Warn`, `clean` `OnSuccess` and `keep_log` `OnFailure` (Quarto 1: a failed bibliography tool is a warning and the PDF is still built, auxiliary files stay after a failure, the `.log` goes after a success), which also removes plan 6.5b's post-hoc log deletion. q2 never sets `Driver::Latexmk` and exposes no key for it. R's `delete_texmf_user()` retry, its Ghostscript and `epstopdf` step, relocation and a working-directory field are not options: they are host-side recipes or not adopted (design note section 9.4 item 8).
- **D59. Baselines** (Gordon). The crate reads Quarto 1's latexmk driver, install code and `parse-error.ts` at **`v1.12.3`** (released 2026-11-17: the bibliography tool runs only when the `.aux` has `\citation`, `\bibdata` and `\bibstyle`, a missing `.bst` is now installed, and every warned hyphenation language is installed) and R at **commit `7818777`** (2026-09-17), with the post-baseline audit up to `e78c2f7` (2026-11-09) recorded in the design note section 3.3. The checkout of `external-sources/quarto-cli` is `v1.11.5-1` plus 34 commits, so both are read through `git show`. The **vendored resources and the fixup source keep their `v1.11.6` pin** until a vendoring refresh: between `v1.11.6` and `v1.12.3`, `latex.common`, `tables.tex` and `template.tex` under `src/resources/formats/pdf/pandoc/` and 19 files under `src/resources/filters/` also changed, and `cargo xtask vendored outdated` is where that refresh starts.
- **D60. Windows command wrapping** (Gordon). `fmtutil` and `updmap` are called by their short names with `--sys` (R's route for R #427), and `tlmgr.bat` is spawned directly. Quarto 1's temporary-script `cmd /c` indirection (`safeWindowsExec`) is not ported: `Distribution::command()` returns plain data, so a temporary file has no owner, and a mocked `Exec` would leak it.
- **D61. The crate repository is public before the tag q2 pins** (Gordon). `posit-dev/tinytex-rs` is private and empty while `quarto-dev/q2` is public, and fork pull requests and outside contributors cannot read a private git dependency. Plan 5.5 gates on it and plan 6.5a depends on that gate.
- **D62. Plan 5.4 is split** (Gordon): 5.4a (the request types and option enums, defaults, the rerun loop, recovery, cancellation, the `FakeTex` mock) and 5.4b (cleanup and log retention, output placement, the tectonic and `latexmk` engines, tool search, input paths, real-TeX tests, the crate CI job). M3 is both.
- **D63. The smoke-all harness gets a TeX gate, and Quarto 1's documents are ported as they are** (Gordon). A test key that renders a PDF (`pdf`, `beamer`) is gated: it skips with a visible reason without TeX and fails under `QUARTO_REQUIRE_TEX=1` (plan 6.1's rule); a `latex:` key runs everywhere. A `pdf:` key is not rewritten to `latex:` to avoid the compile. Plan 6.12 adds the gate, `latex_file_regex` and format-variant test keys, and an expected-failure tag (`expect-fail`, per format key, strict in both directions) so a document can land before the plan that makes it pass. Per-document environment variables are not expressible in smoke-all and stay a non-goal (plan 7.4 owns the `pdf-standard` variable test).
- **D64. New plans and the new documents** (Gordon). Plan 6.12 also lands the 34 new documents (Quarto 1-validated, for features Quarto 1 barely tests) tests first; plan 4.6 ports the 51 LaTeX-source documents and plan 7.5 the 11 PDF-text documents, with plan 7.4 depending on 7.5. The new documents stay q2-only for now: offering them to `quarto-cli` is outward-facing and has not been started. Every deliberate departure from Quarto 1 found in a ported document is recorded as a `difference` in the tier's manifest and listed by plan 10.3; the first known one is the regex dialect (q2 uses the Rust `regex` crate, with no lookaround).
- **D65. Choices of the review, not yet reviewed by Gordon.** The package-install policy is the merge of both upstreams (accept `tlmgr` exit 0 or 255, retry once after `update --self`, rerun after any attempt); both upstreams' `tlmgr update` is lazy, once per process (the "update already done" flag lives with the install lock, not per compile); the crate checks `interrupted()` first after any failed `Exec::run` (otherwise every kill surfaces as an I/O error); `TEXLIVE_PREFER_OWN` is set only for `tlmgr`, `fmtutil` and `updmap`; R's fatal-`babel`-language error path is adopted and its `prescan_packages` deferred; Rtools directories are removed from `PATH` for `tlmgr` on Windows; `CompileError::PackageInstall` carries a reason and `NoOutput` and `InvalidRequest` exist; the JSON envelope, the event lines and exit code 5 for a too-old TeX Live are specified in the design note section 5.1.
- **D66. How the epic is run** (Gordon). Three lane agents (A in `workspace-3`, B in `workspace-4`, C in `workspace-5`) and no orchestrator, with `feature/tex-output` checked out in `workspace-2`. A plan is claimed by creating its branch `plan/tex-<id>` (atomic, shared by every worktree), is done when its file on the integration branch says `status: done`, and lands by rebase and fast-forward under a lock, so history stays linear (no merge commits; this replaces the earlier "one merge commit per plan"). A session runs one plan, then prints a handoff to the console; nothing is written to disk for a handoff, no subagents do development, and nobody pushes. A lane takes its own ready plan first and may take another lane\'s ready plan when it has none. Agents run unattended and stop only for a serious design problem (asked with `AskUserQuestion`, then wait) or an implementation blocker. Details: [worker protocol](2026-11-18-tex-output-epic/worker-protocol.md).

## Glossary

- **TeX engine:** the program that turns one `.tex` file into one output file in a single pass: `pdflatex`, `xelatex`, `lualatex` (PDF), `latex` (DVI). They share TeX's command-line conventions (`-interaction=...`, `-halt-on-error`, `-output-directory=...`, the file last). `tectonic` is a self-contained engine with its own CLI that fetches its own packages.
- **Driver:** a program that runs an engine repeatedly until cross-references settle, runs bibliography and index tools between passes, and recovers from errors: real `latexmk`, `tinytex::latexmk()`, Quarto 1's `generatePdf`, Pandoc's internal loop (four runs), and the crate's `compile` module.
- **`latexmk`:** alone, the real Perl executable from TeX Live. **Emulation:** a driver that imitates it (`tinytex::latexmk(emulation = TRUE)`, the default). `Engine::Latexmk` means running that executable as the per-pass engine inside our driver.
- **Distribution:** a TeX tree plus its package manager (TeX Live and TinyTeX with `tlmgr`; MiKTeX has another manager and is engine-only here).
- **Family and route:** see D13.
- **Early resolution:** reading settings from the metadata layers before the pipeline runs (as opposed to the merge stage inside it).
- **Fixup stage:** the Rust reimplementation of Quarto 1's `.tex` postprocessor.
- **Wire cut:** the point in the pipeline where the AST is serialized for Pandoc (see the hybrid architecture design).
- **Cold and warm builds:** a cold build starts from no auxiliary files; a warm build reuses a previous run's `.aux`, `.toc` and so on.

## Architecture

### Stage lists after the epic

Stage lists stay identifier-based (finding B1). Names below are the new or changed parts; the shared prefix is unchanged.

```text
latex:   ... PandocWrite -> TexFixup
context: ... PandocWrite                     (format: context, no fixup: ConTeXt source)
pdf:     ... PandocWrite -> ResourceCopyFlush -> TexFixup -> TexCompile
beamer:  ... PandocWrite -> ResourceCopyFlush -> TexFixup -> TexCompile
```

`TexFixup` runs only for the Latex family and only when the route is not Pandoc. `TexCompile` branches on the resolved selection: the crate for the Latex family (route Ours); a single `context` run for ConTeXt; pass-through when Pandoc already built the PDF (as `TypstCompileStage` passes through when the intermediate equals the final path) or when `output-ext` is not `pdf`.

### Settings flow

```text
CLI -M / document / _metadata.yml / project
   |  early::resolve  (EarlyMetadata, once per document)
   v
EarlySettings { output-ext, pdf-engine, latex-auto-mk, ... }  ->  Format
   |                                                              |
   | TexDispatch::resolve (pure)                                  | merged metadata (MetadataMergeStage, includes extensions)
   v                                                              v
TexTarget { family, route, writer, artifact key }      engine name, options, latex-* keys, cite-method (read by TexCompile)
   |                                                              |
   +--> PandocWriteStage hooks (writer, template, defaults) ------+--> mismatch check: early family/route vs merged value
```

### Components

- **Early resolution** (block 1): `EarlyMetadata` with typed fields; fields added by this epic are `pdf-engine` and `latex-auto-mk` (block 2); `output-ext` is the first user.
- **Per-format targets** (block 1): the `PandocTarget` enum with `TexTarget` (block 3) carrying the dispatch result.
- **Template tree and defaults** (block 3): vendored resources, override-by-name staging, KOMA and heading shift, format defaults, params keys (`cite-method` and `pdf-engine` reach `QUARTO_FILTER_PARAMS` and so Lua's `quarto.doc.cite_method()` and `quarto.doc.pdf_engine()`), the Pandoc-defaults forwarding allow-list (`pdf-standard`, `cite-method`, `citation-location`, `code-annotations`, and the caption-location keys are the five still missing), and the `TinyTexBinDir` Lua param.
- **`TexFixupStage`** (block 4): framework with named processor slots in Quarto 1's order (so the processor plans do not collide) and the second pass.
- **The crate** (block 5): modules `exec`, `config`, `log`, `detect`, `tlmgr`, `compile`, and later `install` and `cli`; the design note is the contract.
- **`TexCompileStage` and the `Exec` adapter** (block 6): the hand-off `TexJob`, the output plan, config mapping, diagnostics, progress, the Pandoc route, tectonic and no-`tlmgr` handling.
- **Citations and seams** (plans 3.7 and 3.8): per-format citeproc defaults, `cite-method` forwarding, and the typst-gated transform seams decided for the TeX family.
- **Preview** (block 8): server route and policy, retention guard, progress endpoint, the hub-client plans, and the download menu and `.tex` view.

### Verification surfaces

- Hermetic crate tests (log parsing from the union of both upstream test corpora, mocked `Exec` sequences), q2 unit tests, golden `.tex` snapshots (insta, normalized for paths and any random identifiers), `quarto-test` smoke tests with PDF assertions gated like typst's L-tier, hub-client unit and e2e tests (including the live-share and q2-preview-spa e2e workflows), the knitr corpus runner, and a final end-to-end fixture matrix ported from Quarto 1's `tests/docs/latexmk/*.Rmd`.

## The blocks

Each plan document lists what must be complete first ("Depends on"), its scope, and a coherent end state ("Done when"). Where a plan edits a hot file, the dependency order is what keeps work from colliding.

### Block 1: Foundations (early resolution and per-format targets)

**Purpose.** Two refactors that every later block uses and that benefit every format: a general way to read settings before the pipeline runs, and a per-format target abstraction that replaces the `if is_typst` branches in `PandocWriteStage`. Both are behavior-preserving; the existing goldens, recordings and tests are the guard.

**Boundary with other blocks.** Block 2 and block 3 consume 1.1 and 1.6. Plans 1.2 and 1.3 collide on hot files with 1.6, 2.2 and block 8 (`format_resolution.rs`, `render_to_file.rs`, the preview and wasm call sites), so run them right after 1.1; plan 1.7 is off the critical path.

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [1.1](2026-11-18-tex-output-epic/01.1-early-metadata-core.md) | Early metadata core | nothing. |
| [1.2](2026-11-18-tex-output-epic/01.2-port-format-selection.md) | Port format selection and book scope | [1.1](2026-11-18-tex-output-epic/01.1-early-metadata-core.md). |
| [1.3](2026-11-18-tex-output-epic/01.3-port-record-sources.md) | Port record sources | [1.1](2026-11-18-tex-output-epic/01.1-early-metadata-core.md). |
| [1.4](2026-11-18-tex-output-epic/01.4-pandoc-target-writer-and-args.md) | `PandocTarget`: writer, arguments and per-format rules | nothing. |
| [1.5](2026-11-18-tex-output-epic/01.5-pandoc-target-prepare-hooks.md) | `PandocTarget`: `prepare()` hooks and prestep | [1.4](2026-11-18-tex-output-epic/01.4-pandoc-target-writer-and-args.md). |
| [1.6](2026-11-18-tex-output-epic/01.6-attach-target-one-constructor.md) | Attach the target through one constructor | [1.1](2026-11-18-tex-output-epic/01.1-early-metadata-core.md), [1.5](2026-11-18-tex-output-epic/01.5-pandoc-target-prepare-hooks.md), [1.2](2026-11-18-tex-output-epic/01.2-port-format-selection.md). |
| [1.7](2026-11-18-tex-output-epic/01.7-requested-artifact-option.md) | Requested-artifact option | [1.1](2026-11-18-tex-output-epic/01.1-early-metadata-core.md). |

### Block 2: TeX vocabulary (error subsystem, dispatch, identifiers)

**Purpose.** Decide once, in a pure function, what a TeX-family document is and what must happen to it, and create the error vocabulary the later blocks use. No user-visible rendering yet.

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [2.1](2026-11-18-tex-output-epic/02.1-tex-error-subsystem.md) | The `tex` error subsystem | nothing. |
| [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md) | Engine dispatch, formats and the hub key | [1.1](2026-11-18-tex-output-epic/01.1-early-metadata-core.md), [1.2](2026-11-18-tex-output-epic/01.2-port-format-selection.md), [1.4](2026-11-18-tex-output-epic/01.4-pandoc-target-writer-and-args.md), [2.1](2026-11-18-tex-output-epic/02.1-tex-error-subsystem.md). |

### Block 3: Templates and the `latex` writer

**Purpose.** `format: latex` end to end, built as a thin slice first and then enriched. After this block `q2 render --to latex` produces Quarto-quality `.tex` apart from the fixups (block 4).

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [3.1](2026-11-18-tex-output-epic/03.1-vendor-latex-template-tree.md) | Vendor the latex template tree | nothing. |
| [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md) | `--to latex`, thin slice | [1.6](2026-11-18-tex-output-epic/01.6-attach-target-one-constructor.md), [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md). |
| [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md) | TeX format defaults and params | [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md). |
| [3.4](2026-11-18-tex-output-epic/03.4-template-staging-override-by-name.md) | Template staging (override-by-name) | [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [3.1](2026-11-18-tex-output-epic/03.1-vendor-latex-template-tree.md). |
| [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md) | KOMA defaults, `scrbook` and heading shift | [3.4](2026-11-18-tex-output-epic/03.4-template-staging-override-by-name.md), [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md). |
| [3.6](2026-11-18-tex-output-epic/03.6-pdf-standard-normalization.md) | `pdf-standard` normalization | [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [3.4](2026-11-18-tex-output-epic/03.4-template-staging-override-by-name.md), [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md). |
| [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md) | Citation handling for the TeX family | [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md), [1.5](2026-11-18-tex-output-epic/01.5-pandoc-target-prepare-hooks.md). |
| [3.8](2026-11-18-tex-output-epic/03.8-typst-gated-seams.md) | Typst-gated seams for the TeX family | [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md). |

### Block 4: The `.tex` fixup stage

**Purpose.** Reimplement Quarto 1's `pdfLatexPostProcessor` (`format-pdf.ts:387-470`, executed through `render.ts:260-264` on whatever file Pandoc wrote) as a Rust stage. The vendored Lua filters emit marker comments and a text pass resolves them, so "the Lua is vendored" is true only for what the Lua renders; the marker protocol's other half lives here. The processors are independent of each other apart from their shared registration order, which is why this block is one framework plan, four processor plans, and one plan that ports Quarto 1's own assertions about their output (4.6).

**Shared rules.**

- The stage is a plain text transform over the `.tex` file with no subprocess and no native-only gating (it must compile for wasm so a browser host could produce a `.tex` one day). It sits after `PandocWriteStage` for every format that writes a LaTeX `.tex` and is skipped when the route is Pandoc (nothing to fix; Quarto 1 applies its processors to the PDF file, which we do not copy).
- New transforms follow the bucket rules in `pipeline.rs` (see the notes for plan authors): a TeX-specific AST transform that must run before the cut for Pandoc is **B3**, as `editorial-marks-typst` is, and it is gated on the family, never on the `Pdf` identifier.
- Faithful port first (D21). For each processor the plan evaluates, and records, whether an earlier AST transform in the `Finalization` phase (gated on family, not on the `Pdf` identifier) is simpler. Float-hold for callouts and sidenote conversion are the candidates; anything reacting to Pandoc's own LaTeX writer output (longtable caption syntax, `Verbatim` annotation markers) stays a text pass.
- Golden tests are plain-text insta snapshots of the `.tex` source. The fixture layout is the shared corpus of plan 6.3a. The GUIDs the Lua emits for `%quarto-define-uuid:` are deterministic (a fixed UUID plus a counter, `floatreftarget.lua`), so snapshots need no normalization.
- Each processor plan re-verifies that the Lua that feeds it is reachable and emits the marker as expected (plan 3.2 proved the protocol in general).

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md) | Fixup framework | [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md), [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md). |
| [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md) | Floats and crossrefs | [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md), [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md). |
| [4.3](2026-11-18-tex-output-epic/04.3-fixup-bibliography-citations.md) | Bibliography and citations | [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md), [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md). |
| [4.4](2026-11-18-tex-output-epic/04.4-fixup-margin-sidenotes-captions.md) | Margin, sidenote and caption handling | [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md), [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md), [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md). |
| [4.5](2026-11-18-tex-output-epic/04.5-fixup-code-annotations.md) | Code annotations | [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md), [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md), [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md). |
| [4.6](2026-11-18-tex-output-epic/04.6-port-latex-source-smoke-tier.md) | Port the LaTeX-source smoke tier | [6.12](2026-11-18-tex-output-epic/06.12-smoke-all-latex-predicates-and-tex-gate.md), [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md), [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md), [4.3](2026-11-18-tex-output-epic/04.3-fixup-bibliography-citations.md), [4.4](2026-11-18-tex-output-epic/04.4-fixup-margin-sidenotes-captions.md), [4.5](2026-11-18-tex-output-epic/04.5-fixup-code-annotations.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md), [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md). |

### Block 5: The `tinytex-rs` crate and CLI

**Purpose.** Build the TeX compile driver as a standalone library in its own repository, `posit-dev/tinytex-rs`, with a `tinytex` binary over the same API. **The design note is the contract**: [`../designs/2026-09-30-tinytex-rs-api.md`](../designs/2026-09-30-tinytex-rs-api.md) holds the public API, the feature inventory, the row-by-row merge tables between the R package and Quarto 1, the testing plan and the milestones (M0 to M6). This block is the work breakdown. The crate has no dependency on `quarto-core`, `quarto-pandoc-types` or anything Quarto-specific, which also makes it independently testable (log parsing against literal `.log` text, `tlmgr` and compile flows through a mocked `Exec`).

**The longest chain.** Plans 5.1 to 5.5 followed by plan 6.5a are the epic's critical path; start this block first and run the q2 foundations in parallel. The plans are tracked in q2's `claude-notes/plans/` (the epic map stays in one place) and executed in the crate repository; each ends with a pushed commit or tag that later q2 plans pin. Block 5 is two visits: 5.1 to 5.5 early, and 5.6 after plan 6.8b. These plans run in the crate repository, not under q2's `cargo xtask verify`, and end in a tag, not a merge.

**Behavior baseline (D5).** The R package (pinned at commit `7818777`, D59) is the structural baseline (it is maintained, and its install and `tlmgr` behavior is what the published bundles are tested against); Quarto 1's TypeScript (at `v1.12.3`, D59) contributes a clearly separated additional layer: luaotfload fallback detection, PDF/UA accessibility warnings, `marginnote` rerun detection, hyphenation detection, the `latex-input-paths` handling, Ghostscript hints. Differences adopted from R: error extraction as one bounded block per `!` line; cleanup deletes only files the run created; batch `tlmgr install`; lazy `tlmgr update` (both upstreams are lazy). Differences adopted from Quarto 1: max-runs reached is a warning in the returned diagnostics, not an error; the `Engine::Latexmk` meaning; `input_paths` to both `TEXINPUTS` and `BSTINPUTS`; total-run counts. Where the two disagree and Quarto 1's behavior is what q2 users get, it is q2's default and R's is an option (D57, D58): a failed bibliography tool warns and the build continues, auxiliary files stay after a failure, recovery runs after the first engine run only. Defects not ported: Quarto 1's never-true Windows `.bib`-strip guard (`pdf.ts:396`, an `async` function that is never awaited).

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [5.1](2026-11-18-tex-output-epic/05.1-crate-repository-bootstrap.md) | Repository bootstrap (M0) | Gordon creating `posit-dev/tinytex-rs` (a human step; public, or private with access for the agents). |
| [5.2](2026-11-18-tex-output-epic/05.2-crate-log-module.md) | The `log` module (M1) | [5.1](2026-11-18-tex-output-epic/05.1-crate-repository-bootstrap.md). |
| [5.3a](2026-11-18-tex-output-epic/05.3a-crate-exec-config-detect.md) | Execution, configuration and detection (M2, first half) | [5.1](2026-11-18-tex-output-epic/05.1-crate-repository-bootstrap.md), [5.2](2026-11-18-tex-output-epic/05.2-crate-log-module.md). |
| [5.3b](2026-11-18-tex-output-epic/05.3b-crate-tlmgr-and-lock.md) | `tlmgr` and the install lock (M2, second half) | [5.1](2026-11-18-tex-output-epic/05.1-crate-repository-bootstrap.md), [5.3a](2026-11-18-tex-output-epic/05.3a-crate-exec-config-detect.md), [5.2](2026-11-18-tex-output-epic/05.2-crate-log-module.md). |
| [5.4a](2026-11-18-tex-output-epic/05.4a-crate-compile-types-and-loop.md) | The `compile` module: types and the rerun loop (M3, first half) | [5.2](2026-11-18-tex-output-epic/05.2-crate-log-module.md), [5.3a](2026-11-18-tex-output-epic/05.3a-crate-exec-config-detect.md), [5.3b](2026-11-18-tex-output-epic/05.3b-crate-tlmgr-and-lock.md). |
| [5.4b](2026-11-18-tex-output-epic/05.4b-crate-compile-outputs-and-engines.md) | The `compile` module: outputs, engines and real-TeX tests (M3, second half) | [5.4a](2026-11-18-tex-output-epic/05.4a-crate-compile-types-and-loop.md). |
| [5.5](2026-11-18-tex-output-epic/05.5-crate-docs-first-tag.md) | Documentation and first tagged revision (M4) | [5.4b](2026-11-18-tex-output-epic/05.4b-crate-compile-outputs-and-engines.md). |
| [5.6](2026-11-18-tex-output-epic/05.6-tinytex-cli.md) | The `tinytex` command-line interface (M6) | [5.5](2026-11-18-tex-output-epic/05.5-crate-docs-first-tag.md), [6.8b](2026-11-18-tex-output-epic/06.8b-tex-warnings.md) (scheduled after the q2 compile plans have exercised the API). |

### Block 6: Test infrastructure and the compile stage

**Purpose.** Everything between a `.tex` file and a PDF in q2: CI that has TeX, a shared fixture corpus, binary discovery, and the stage plans that make `format: pdf` real. After this block `q2 render doc.qmd --to pdf` works for the Latex family and ConTeXt remains for block 7.

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [6.1](2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md) | TeX in CI and dev tooling | nothing. |
| [6.2](2026-11-18-tex-output-epic/06.2-context-in-ci.md) | ConTeXt in CI | [6.1](2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md). |
| [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md) | TeX fixture corpus: layout and rules | nothing (schedule it early: the fixup plans consume its layout). |
| [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md) | TeX fixture corpus: initial documents | [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md), [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [6.1](2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md), [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md). |
| [6.4](2026-11-18-tex-output-epic/06.4-tinytexbindir-and-discovery.md) | `TinyTexBinDir` and discovery | [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md) (which pins the crate and discovers the engines). |
| [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md) | `TexCompileStage`, success path; `Pdf` admitted | [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md), [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md), [3.8](2026-11-18-tex-output-epic/03.8-typst-gated-seams.md), [4.1](2026-11-18-tex-output-epic/04.1-fixup-framework.md), [5.5](2026-11-18-tex-output-epic/05.5-crate-docs-first-tag.md), [6.1](2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md). |
| [6.5b](2026-11-18-tex-output-epic/06.5b-output-opt-ins.md) | Output opt-ins (`keep-tex`, `latex-output-dir`, `latex-clean`, `--debug`) | [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md). |
| [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md) | Configuration mapping | [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md), [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [6.5b](2026-11-18-tex-output-epic/06.5b-output-opt-ins.md). |
| [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md) | The `Exec` adapter, locking and progress | [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md). |
| [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md) | Diagnostics: codes and failures | [6.5b](2026-11-18-tex-output-epic/06.5b-output-opt-ins.md), [2.1](2026-11-18-tex-output-epic/02.1-tex-error-subsystem.md), [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md). |
| [6.8b](2026-11-18-tex-output-epic/06.8b-tex-warnings.md) | Diagnostics: success warnings | [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md). |
| [6.9](2026-11-18-tex-output-epic/06.9-pandoc-built-route.md) | The Pandoc-built route | [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md), [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md). |
| [6.10](2026-11-18-tex-output-epic/06.10-tectonic-and-no-tlmgr.md) | Tectonic and engines without `tlmgr` | [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [3.4](2026-11-18-tex-output-epic/03.4-template-staging-override-by-name.md), [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md), [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md). |
| [6.11](2026-11-18-tex-output-epic/06.11-tex-in-e2e-workflows.md) | TeX in the e2e workflows | [6.1](2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md), [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md). |
| [6.12](2026-11-18-tex-output-epic/06.12-smoke-all-latex-predicates-and-tex-gate.md) | Smoke-all LaTeX predicates and the TeX gate | [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [6.1](2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md). |

### Block 7: Beamer, ConTeXt and end-to-end verification

**Purpose.** The two remaining formats, which reuse the machinery of blocks 3 to 6, and the end-to-end matrix that proves the whole TeX family (Latex family, beamer and ConTeXt).

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [7.1](2026-11-18-tex-output-epic/07.1-vendor-beamer-template-tree.md) | Vendor the beamer template tree | [3.1](2026-11-18-tex-output-epic/03.1-vendor-latex-template-tree.md). |
| [7.2](2026-11-18-tex-output-epic/07.2-beamer.md) | Beamer | [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md), [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md), [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [7.1](2026-11-18-tex-output-epic/07.1-vendor-beamer-template-tree.md). |
| [7.3](2026-11-18-tex-output-epic/07.3-context.md) | ConTeXt | [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [6.2](2026-11-18-tex-output-epic/06.2-context-in-ci.md), [7.2](2026-11-18-tex-output-epic/07.2-beamer.md), [6.5b](2026-11-18-tex-output-epic/06.5b-output-opt-ins.md), [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md). |
| [7.4](2026-11-18-tex-output-epic/07.4-end-to-end-fixture-matrix.md) | End-to-end fixture matrix | [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md), [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md), [4.3](2026-11-18-tex-output-epic/04.3-fixup-bibliography-citations.md), [4.4](2026-11-18-tex-output-epic/04.4-fixup-margin-sidenotes-captions.md), [4.5](2026-11-18-tex-output-epic/04.5-fixup-code-annotations.md), [6.3b](2026-11-18-tex-output-epic/06.3b-fixture-corpus-documents.md), [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md), [6.9](2026-11-18-tex-output-epic/06.9-pandoc-built-route.md), [6.10](2026-11-18-tex-output-epic/06.10-tectonic-and-no-tlmgr.md), [6.11](2026-11-18-tex-output-epic/06.11-tex-in-e2e-workflows.md), [7.2](2026-11-18-tex-output-epic/07.2-beamer.md), [7.3](2026-11-18-tex-output-epic/07.3-context.md), [6.8b](2026-11-18-tex-output-epic/06.8b-tex-warnings.md), [7.5](2026-11-18-tex-output-epic/07.5-port-pdf-text-smoke-tier.md). |
| [7.5](2026-11-18-tex-output-epic/07.5-port-pdf-text-smoke-tier.md) | Port the PDF-text smoke tier | [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.12](2026-11-18-tex-output-epic/06.12-smoke-all-latex-predicates-and-tex-gate.md), [3.6](2026-11-18-tex-output-epic/03.6-pdf-standard-normalization.md), [6.8b](2026-11-18-tex-output-epic/06.8b-tex-warnings.md). |

### Block 8: Preview

**Purpose.** Make PDFs work in every native `q2 preview` mode (editor embed, `--static`, `--ui viewer`, `--join`, `--share`), with diagnostics, progress and the shared-session policy. The browser-only host (pandoc.wasm, no native server) cannot run TeX and keeps reporting it unavailable; the `--hub-url` mirror runs standalone with no project root and renders in the browser, so it behaves the same way (D48); a future `latex.wasm` host is left open (D32).

**Live share.** The tunnel splices raw bytes, so `/api/preview/pdf` and the progress endpoint cross it unchanged; the host's own TeX does the work, which is why the policy in D34 matters.

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md) | The `latex-pdf` route | [1.7](2026-11-18-tex-output-epic/01.7-requested-artifact-option.md), [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md), [3.8](2026-11-18-tex-output-epic/03.8-typst-gated-seams.md), [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md). |
| [8.2](2026-11-18-tex-output-epic/08.2-preview-in-place-and-watchers.md) | Preview builds in place: watch policy and build files | [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md). |
| [8.3](2026-11-18-tex-output-epic/08.3-progress-endpoint.md) | Progress endpoint | [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md), [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md). |
| [8.4](2026-11-18-tex-output-epic/08.4-shared-session-policy.md) | Shared-session policy | [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.7](2026-11-18-tex-output-epic/06.7-exec-adapter-locking-progress.md), [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md), [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md), [8.3](2026-11-18-tex-output-epic/08.3-progress-endpoint.md). |
| [8.5a](2026-11-18-tex-output-epic/08.5a-host-capability-for-latex-pdf.md) | Host capability for `latex-pdf` | [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md). |
| [8.5b](2026-11-18-tex-output-epic/08.5b-hub-client-router-rule.md) | Hub-client router rule and strings | [8.5a](2026-11-18-tex-output-epic/08.5a-host-capability-for-latex-pdf.md). |
| [8.6](2026-11-18-tex-output-epic/08.6-hub-client-diagnostics-pane.md) | Hub-client diagnostics pane | [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md), [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md). |
| [8.7](2026-11-18-tex-output-epic/08.7-hub-client-progress-ui.md) | Hub-client progress UI | [8.3](2026-11-18-tex-output-epic/08.3-progress-endpoint.md). |
| [8.8](2026-11-18-tex-output-epic/08.8-preview-modes-verification.md) | Preview modes verification | [6.11](2026-11-18-tex-output-epic/06.11-tex-in-e2e-workflows.md), [8.2](2026-11-18-tex-output-epic/08.2-preview-in-place-and-watchers.md), [8.3](2026-11-18-tex-output-epic/08.3-progress-endpoint.md), [8.4](2026-11-18-tex-output-epic/08.4-shared-session-policy.md), [8.5b](2026-11-18-tex-output-epic/08.5b-hub-client-router-rule.md), [8.6](2026-11-18-tex-output-epic/08.6-hub-client-diagnostics-pane.md), [8.7](2026-11-18-tex-output-epic/08.7-hub-client-progress-ui.md), [8.9](2026-11-18-tex-output-epic/08.9-download-as-and-tex-view.md). |
| [8.9](2026-11-18-tex-output-epic/08.9-download-as-and-tex-view.md) | "Download as" and the `.tex` source view | [8.1](2026-11-18-tex-output-epic/08.1-latex-pdf-route.md), [8.5b](2026-11-18-tex-output-epic/08.5b-hub-client-router-rule.md). |

### Block 9: The knitr LaTeX lift

**Purpose.** Present knitr output (and, through plans 9.7 and 9.8, Jupyter and Julia output) for LaTeX targets from structured records instead of knitr's finished markdown, so the fallback in `engine/knitr/target_route.rs` can go. **The knitr flip, plans 9.1 to 9.5, is independent of every other block** (D39): it touches `engine/knitr/` (routing, the R capture scripts under `resources/rmd/` and the record adapter), `presenter/` and the knitr corpus, and nothing in the target, dispatch, template or compile code. It can start on day one and nothing waits for it. Three plans are not independent (D53): plan 9.6 needs the compile stage, plan 9.7 follows 9.2 and touches `engine/jupyter/`, and plan 9.8 needs blocks 3, 6 and 7 because a Julia parity case needs the TeX writers.

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [9.1](2026-11-18-tex-output-epic/09.1-consolidate-latex-target-predicate.md) | Consolidate the LaTeX-target classification | nothing. |
| [9.2](2026-11-18-tex-output-epic/09.2-presenter-latex-defaults.md) | The presenter for LaTeX targets | [9.1](2026-11-18-tex-output-epic/09.1-consolidate-latex-target-predicate.md). |
| [9.3](2026-11-18-tex-output-epic/09.3-r-capture-latex-targets.md) | knitr capture for LaTeX targets | [9.1](2026-11-18-tex-output-epic/09.1-consolidate-latex-target-predicate.md). |
| [9.4](2026-11-18-tex-output-epic/09.4-flip-latex-targets.md) | Flip the knitr targets | [9.2](2026-11-18-tex-output-epic/09.2-presenter-latex-defaults.md), [9.3](2026-11-18-tex-output-epic/09.3-r-capture-latex-targets.md). |
| [9.5](2026-11-18-tex-output-epic/09.5-knitr-docs-and-context-route.md) | knitr documentation for LaTeX targets and the ConTeXt route | [9.4](2026-11-18-tex-output-epic/09.4-flip-latex-targets.md). |
| [9.6](2026-11-18-tex-output-epic/09.6-knitr-to-pdf-end-to-end.md) | knitr and Jupyter to PDF end to end | [9.4](2026-11-18-tex-output-epic/09.4-flip-latex-targets.md), [9.7](2026-11-18-tex-output-epic/09.7-jupyter-kernel-setup-latex.md), [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.3a](2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md). |
| [9.7](2026-11-18-tex-output-epic/09.7-jupyter-kernel-setup-latex.md) | Jupyter kernel setup for LaTeX targets | [9.2](2026-11-18-tex-output-epic/09.2-presenter-latex-defaults.md). |
| [9.8](2026-11-18-tex-output-epic/09.8-julia-latex-targets.md) | Julia on the LaTeX targets | [9.4](2026-11-18-tex-output-epic/09.4-flip-latex-targets.md), [3.2](2026-11-18-tex-output-epic/03.2-to-latex-thin-slice.md), [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [7.2](2026-11-18-tex-output-epic/07.2-beamer.md), [7.3](2026-11-18-tex-output-epic/07.3-context.md). |

### Block 10: Documentation and closeout

**Purpose.** The user documentation (the formats, installing TeX, and the differences from Quarto 1) and the closeout that reconciles every plan against what landed.

#### Plans in this block

Each plan is its own document, with a checklist (tests first), its scope from this epic, details and acceptance.

| Plan | Title | Depends on |
|---|---|---|
| [10.1](2026-11-18-tex-output-epic/10.1-user-docs-for-formats.md) | User documentation for the formats | [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md), [3.6](2026-11-18-tex-output-epic/03.6-pdf-standard-normalization.md), [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.9](2026-11-18-tex-output-epic/06.9-pandoc-built-route.md), [7.2](2026-11-18-tex-output-epic/07.2-beamer.md), [7.3](2026-11-18-tex-output-epic/07.3-context.md), [8.8](2026-11-18-tex-output-epic/08.8-preview-modes-verification.md), [9.5](2026-11-18-tex-output-epic/09.5-knitr-docs-and-context-route.md), [6.8b](2026-11-18-tex-output-epic/06.8b-tex-warnings.md). |
| [10.2](2026-11-18-tex-output-epic/10.2-tex-installation-guide.md) | TeX installation guide | [6.4](2026-11-18-tex-output-epic/06.4-tinytexbindir-and-discovery.md), [6.5a](2026-11-18-tex-output-epic/06.5a-tex-compile-stage-success-path.md), [6.8a](2026-11-18-tex-output-epic/06.8a-tex-diagnostics.md). |
| [10.3](2026-11-18-tex-output-epic/10.3-differences-from-quarto-1.md) | Differences from Quarto 1 | [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md), [3.5](2026-11-18-tex-output-epic/03.5-koma-defaults-scrbook-heading-shift.md), [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md), [6.6](2026-11-18-tex-output-epic/06.6-tex-config-mapping.md), [6.9](2026-11-18-tex-output-epic/06.9-pandoc-built-route.md), [6.10](2026-11-18-tex-output-epic/06.10-tectonic-and-no-tlmgr.md), [8.4](2026-11-18-tex-output-epic/08.4-shared-session-policy.md), [6.8b](2026-11-18-tex-output-epic/06.8b-tex-warnings.md). |
| [10.4](2026-11-18-tex-output-epic/10.4-closeout.md) | Closeout | everything. |

## Dependency index

Every dependency is a whole completed plan. `6.3a` and `6.3b` are the two halves of the fixture-corpus plan.

```text
1.1: -    1.2: 1.1    1.3: 1.1    1.4: -    1.5: 1.4    1.6: 1.1, 1.5, 1.2    1.7: 1.1
2.1: -    2.2: 1.1, 1.2, 1.4, 2.1
3.1: -    3.2: 1.6, 2.2, 6.3a    3.3: 3.2    3.4: 3.2, 3.1    3.5: 3.4, 3.3    3.6: 3.2, 3.4, 3.3    3.7: 3.3, 1.5    3.8: 3.2, 2.2, 3.7
4.1: 3.2, 6.3a, 6.3b    4.2: 4.1, 6.3a, 6.3b    4.3: 4.1, 3.7, 6.3a, 6.3b    4.4: 4.1, 3.3, 6.3a, 6.3b    4.5: 4.1, 3.3, 6.3a, 6.3b    4.6: 6.12, 4.1, 4.2, 4.3, 4.4, 4.5, 3.7, 3.5
5.1: (Gordon)    5.2: 5.1    5.3a: 5.1, 5.2    5.3b: 5.1, 5.3a, 5.2    5.4a: 5.2, 5.3a, 5.3b    5.4b: 5.4a    5.5: 5.4b    5.6: 5.5, 6.8b
6.1: -    6.2: 6.1    6.3a: -    6.3b: 6.3a, 3.2, 6.1, 3.7, 3.3    6.4: 6.5a    6.5a: 2.2, 3.2, 3.7, 3.8, 4.1, 5.5, 6.1    6.5b: 6.5a    6.6: 3.3, 3.7, 6.5a, 6.5b    6.7: 6.5a    6.8a: 6.5b, 2.1, 6.7    6.8b: 6.8a    6.9: 6.5a, 6.6, 6.7, 6.8a    6.10: 6.6, 3.4, 3.5, 6.8a    6.11: 6.1, 6.5a    6.12: 3.2, 6.1, 6.3a
7.1: 3.1    7.2: 3.3, 3.5, 6.5a, 7.1    7.3: 6.2, 6.5a, 6.5b, 6.7, 7.2    7.5: 6.5a, 6.6, 6.12, 3.6, 6.8b    7.4: 3.5, 4.2, 4.3, 4.4, 4.5, 6.3b, 6.6, 6.8a, 6.9, 6.10, 6.11, 7.2, 7.3, 6.8b, 7.5
8.1: 1.7, 2.2, 3.8, 6.5a, 6.7    8.2: 8.1    8.3: 8.1, 6.7    8.4: 6.6, 6.7, 6.8a, 8.1, 8.3    8.5a: 8.1    8.5b: 8.5a    8.6: 6.8a, 8.1    8.7: 8.3    8.8: 6.11, 8.2, 8.3, 8.4, 8.5b, 8.6, 8.7, 8.9    8.9: 8.1, 8.5b
9.1: -    9.2: 9.1    9.3: 9.1    9.4: 9.2, 9.3    9.5: 9.4    9.6: 9.4, 9.7, 6.6, 6.3a    9.7: 9.2    9.8: 9.4, 3.2, 6.5a, 7.2, 7.3
10.1: 3.5, 3.6, 6.6, 6.8b, 6.9, 7.2, 7.3, 8.8, 9.5    10.2: 6.4, 6.5a, 6.8a    10.3: 2.2, 3.5, 3.7, 6.6, 6.8b, 6.9, 6.10, 8.4    10.4: every plan
```

**Critical path:** 5.1 to 5.5, then 6.5a, then 6.6 and 6.8a, then 7.4 and block 8. Start block 5 first (plan 5.1 is a human step: ask early) and run blocks 1 to 4 beside it. Plans 1.2 and 1.3 run right after 1.1 because of the hot files they share with 1.6, 2.2 and block 8. Plans 9.1 to 9.5, 1.7, 3.1, 6.1 to 6.3a and 7.1 are off the critical path and have no or few dependencies; plans 9.6 to 9.8 come late (9.6 needs the compile stage, 9.7 follows 9.2, 9.8 needs blocks 3, 6 and 7). Plans that are independent run in parallel in the three lane worktrees and land on the integration branch by rebase and fast-forward (the [worker protocol](2026-11-18-tex-output-epic/worker-protocol.md)).

**Hot files and their sequencing.** `format.rs` and `format_defaults.rs`: 1.4, then 2.2, then 3.2, 3.3 and 7.2 (and 7.3). Plans 1.6, 1.7 and 2.2 also share `render_to_file.rs`, `quarto-test`\'s runner and `pandoc_request/formats.rs`: run 1.6, then 1.7, then 2.2. `pandoc_write.rs` `prepare`: 1.5, then 3.2 to 3.5 and 3.7 (the `citeproc_resolved` expression), then 6.5a and 6.9. `pipeline.rs` stage lists: 3.2 (`latex`), 4.1 (the `TexFixupStage` entry of the `latex` list), 6.5a (`pdf`), 7.2 (`beamer`), 7.3 (`context`). The hub-client and viewer panes (`PdfPreviewPane.tsx`, `PdfPane.tsx`, `downloadController.ts`, `DownloadAsControl.tsx`): 8.5b, then 8.6, 8.7 and 8.9 (Gordon\'s order line; the `hub-client-panes` chain). `stage/stages/user_filters.rs`: 1.5, 3.7, 3.8. Prefetch, resource collector and link rewrite: 3.8 only. The error catalog and `docs/errors/tex/`: 2.1 (codes 1 to 3), 3.7 (9), 6.8a (4 to 8 and 10). `pandoc_request/formats.rs`: 1.2, then 2.2, then 8.1. `presenter/` (`cell.rs`, `inline.rs`, `options.rs`, `figures.rs`): 9.2, then 9.7 (reads them) and 9.8. `engine/knitr/pieces_map.rs` and `resources/rmd/`: 9.3 only. `engine/ts_record.rs` and `opr-parity/manifest.toml`: 9.8, which also meets the one-presenter epic's plans on those files (rebase on what has landed and record the commit). The knitr corpus manifest and goldens: 9.3 (fixtures), then 9.4 (goldens).

## Accounting of the earlier plans

Every item in the plans this document replaces, and where it went.

| Earlier item | Now |
|---|---|
| Epic Rev 7: blocked on the writer-hybrid epic | Resolved: the epic is on `main` (facts section) |
| Epic Decisions 1 to 8 (crate name and repo, `scrbook` typo, marker pairs as a Rust port, beamer separate, `Bib` policy, blocking API, installer later, crate behavior choices) | D25, D8, D21, D4 (reversed: beamer is in scope), D24, D26, D2, D5 |
| Epic review B1 (compile stage gated on `Pdf` only) | Kept: 6.5a; the stage branches internally (D13) |
| Epic review B2 (`Pdf` inert) | Fact in the starting point; flips in 6.5a |
| Epic review B3 (R baseline, Quarto 1 layer; confirm with the `tinytex` maintainers) | D5; the maintainer conversation is Gordon's, out of band |
| Epic review B4 (`Q-*` mapping in the stage; subsystem choice deferred) | D28: a new `tex` subsystem (and the old "pandoc/18" label was wrong) |
| Epic review B5 (citeproc plus explicit bib engine error) | 6.6, D24 |
| Epic out of scope: book support, section numbering, crossref options, verapdf validation, `q2 install`, DVI, `quarto-latexmk` CLI, ConTeXt and HTML-print engines, journal extensions | D2, D3; ConTeXt moved in (7.3); the old `quarto-latexmk` CLI becomes the flag vocabulary of the new CLI (D37) |
| Epic inbound: knitr execution records (`latex`, `beamer`, `pdf` fallback) | Block 9 |
| P1: `FormatIdentifier::Latex`, CLI gate | 2.2 (defined), 3.2 (admitted); `Pdf` in 6.5a |
| P1: `PandocWriteStage` `output_path` and `is_intermediate` arms | 1.5 (`output_plan` hook), 3.2 and 6.5a (the TeX plan) |
| P1: invocation builder (`--to latex`, `standalone`, `variables`, `default-image-extension: pdf`, `pdf-engine: lualatex`, `block-headings`, execute defaults) | 3.3 |
| P1: KOMA, heading shift, `scrbook`, `srcbook` | 3.5 |
| P1: `pdf-standard` normalization | 3.6 |
| P1: forwarding allow-list keys, `cite-method` and `pdf-engine` into `QUARTO_FILTER_PARAMS` | 3.3 (audit of the allow-list), 3.7 (`cite-method`, `pdf-engine` params) |
| P1: math delivery Route N | 3.2 |
| P1: engine-output block (`fig-pos='H'`, sizes, animate, raw LaTeX results, PDF figures, Jupyter mime priority and kernel setup, target detection; the table dialect turned out to be pipe tables everywhere) | 9.1 to 9.3, 9.7 |
| P1: one-presenter items (fallback diagnostic, Julia, cached chunks, parity bar, other targets) | 9.4, 9.5, and 9.8 for Julia |
| P1: Lua reachability list | 3.2 |
| P1: 23-file template vendoring, override-by-name staging, lint bookkeeping, embed pattern | 3.1, 3.4 |
| P1: six marker pairs and about eight line processors, AST-or-text evaluation, golden methodology | 4.1 to 4.5 |
| P2: M0, M1, M2, M3, M4 checklists | 5.1, 5.2, 5.3a, 5.3b, 5.4a, 5.4b, 5.5 |
| P2: out of scope (install, DVI, relocation, cancellation) | D2; cancellation is solved by the injected `Exec` (D26) |
| P2: the `tinytex` CLI (M6) | 5.6 |
| P3: crate dependency pinned, native-only | 6.5a |
| P3: stage after `PandocWriteStage`, `Pdf` gating, wasm gating | 6.5a |
| P3: `BinaryDependencies` (engine discovery), `TinyTexBinDir` | 6.5a, 6.4 |
| P3: config-key mapping, citeproc validation error, `keep-tex` | 6.6, 6.5b |
| P3: diagnostics, accessibility messages, no-installation message | 6.8a |
| P3: end-to-end fixtures | 7.4 |
| P4: docs pages, TeX distribution section | 10.1, 10.2 |
| P4: Pandoc-bug audit | 4.1 |
| P4: full verification | every plan's gate, 10.4 |
| Beamer sketch: identifier and defaults, resource tree, compile-leg check, end to end, docs | 7.2, 7.1, 7.2, 7.2, 10.1 |
| Design note: sections 1 to 8 (crate) | Block 5; amendments applied in this session (see below) |
| Research note open question: tectonic mechanism | Recorded in the facts; the decision departs from Quarto 1 (D17) |
| Research note: PDF preview "out of scope" (`bd-x8ft1hvi`) | Reversed: block 8 |
| Errata batches 1 to 3 (20 corrections, the omissions, the open threads) | folded into Rev 9: new plans 3.7, 3.8, 6.11 and 8.9, 6.3 split in two, D42 to D49 |

## Deferred work (strands filed)

Decided and filed on 2026-11-17 (see "Filed strands"): strands for work that falls outside every plan. No strand for the `tinytex-rs` maintainer conversation (out of band) or for verifying Quarto 1's `latex-auto-mk: false` behavior.

| Title | Type, priority | Scope |
|---|---|---|
| External PDF engines: design for `wkhtmltopdf`, `weasyprint`, `prince`, `pagedjs-cli`, `pdfroff` | feature, P3 | Quarto 1 hands these to Pandoc; q2 gives "not supported yet" after this epic; a better design than the dispatch is wanted |
| Book projects: LaTeX and PDF (`book-latex`) | feature, P3 | One book PDF as in Quarto 1: the `book-latex` directory, `keep-tex` index rename, manuscript bundle; reuse the typst and epub single-file merge |
| verapdf validation for PDF/A, UA and X | feature, P3 | Requesting a standard is in scope; validation is deferred |
| LaTeX preview: measure cold versus warm builds | task, P3 | Preview builds in place (D33), so a warm build is `latex-clean: false`; measure whether preview should default to keeping the auxiliary files |
| LaTeX errors: map line numbers back to the `.qmd` | feature, P4 | Needs marker comments in the `.tex`; Quarto 1 does not |
| Shared preview: confine guest file reads for TeX | task, P3 | `openin_any=p` and `openout_any=p`; needs experiments; level 2 of D34 |
| Cross-process `tlmgr` lock | task, P3 | Advisory file lock behind the guard type |
| PDF progress: replace polling with SSE | task, P4 | |
| LaTeX PDF in the browser-only hub (`latex.wasm`) | feature, P4 | Depends on the `latex-pdf` key design; left open on purpose |
| DVI and XDV output (`--no-pdf`, the `latex` engine) | feature, P4 | R supports it; the crate reserves it; no q2 consumer |
| `-M` with `--ui editor` for every key | question, P3 | D34 allows host-policy keys only; the editor-side overlay is the open part (`bd-y9t3phy4`) |
| Several formats of one document in one invocation | feature, P3 | The `format: [latex, pdf]` collision (D44) is noted there (`bd-mfwe9mp4`) |
| TeX docs: simplify the array-valued `-M` guidance | docs, P4 | When repeated `-M` keys combine (`bd-u457m5l4`, related to `bd-k8ui7n5m`) |

Decided during the errata resolution: no strand for Phase 5a (format extensions) and none for the `--hub-url` mirror's unfinished "hide the local-disk routes" item.

Existing strands to comment on (not duplicate): `bd-6s1fi9c7` (the crate's install milestone and the `tinytex install` subcommands depend on it), `bd-pyxh7mit` (this is why `--pdf-engine` is unusable), `bd-k8ui7n5m` (`pdf-engine-opt` repeats), `bd-zgj7nfuv` (already filed).

## Verification items still open

Settled during the errata resolution (ran or read): the `-citations` suffix (typst-only), the `%quarto-define-uuid:` GUIDs (deterministic), `QUARTO_TEXLIVE_BINPATH` (installer only), `TinyTexBinDir` (no vendored Lua calls it), Pandoc with `-t latex -o x.pdf --pdf-engine=<absolute path>` (works with a TinyTeX engine; a missing engine gives Pandoc's "not found" message), the template file counts (23 and 22), and what `--hub-url` is. Still open, each assigned to a plan:

- That the native executor inherits the parent environment (it builds `Command::new(pandoc).envs(request.env)` with no `env_clear`, by reading) \[6.9\].
- Whether the e2e workflows can host TeX, and which of them need it \[6.11\].
- That a remote image renders through route Ours (Quarto 1's Lua filter `pdf-images.lua`; what `quarto.doc.is_format("pdf")` sees in q2's shim when the writer is `latex`; where `mediabag-dir` points) \[6.5a, 6.11\].
- The behavior of a real `tlmgr` on a batch install with an unknown package, whether it guards concurrent writers (assumed not), `max_print_line` in the engine environment, and `Prefer::System` semantics \[5.3\].
- How to provide ConTeXt in CI (TinyTeX probably lacks it; none is installed on the development machine) \[6.2\].
- Whether Quarto's templates work under tectonic (untested; none is installed on the development machine) \[6.10\].
- That the knitr includes channel carries LaTeX dependencies for `animate` \[9.3\], and that the TeX template writes engine header includes (`ctx.includes.header_includes`, appended to the rendered `header` slot by `include_resolve.rs`) into the preamble \[3.2, confirmed by 9.6\].
- What a `kable(format = "latex")` or `kableExtra` result carries after `knit_print` (the `format` attribute may not survive), what the structured path yields for an animated chunk, and whether a widget under a LaTeX target arrives as a PNG \[9.3\].
- Whether the explicit `pdf-engine` is reachable when the Jupyter kernel starts \[9.7\].
- Whether `pdf-engine` reaches the merged metadata and `QUARTO_FILTER_PARAMS` (it is in neither today) \[3.7\].
- That the options the earlier plan listed as allow-list keys (`pdf-standard`, `citation-location`, `code-annotations`, the caption-location keys) reach Lua and the template through the serialized metadata \[3.3\].
- Whether Quarto 1's `latex-auto-mk: false` runs its postprocessor on the PDF file (by reading the code; never run) \[not pursued; D15 already says we do not copy it\].
- The claims about TeX Live's restricted shell escape allowing `epstopdf`, `openin_any` defaults, and `-cnf-line` setting kpathsea variables are from memory \[deferred with the level-2 strand\].
- Whether adding the `Latex`, `Beamer` and `Context` variants breaks matches elsewhere: only `format.rs` and `format_defaults.rs` list identifiers exhaustively (measured), but the plan must confirm at compile time \[2.2\].
- Settled in the knitr block review (ran or read): `kable` returns a pipe table under `rmarkdown.pandoc.to` of `latex` and of `context` (knitr `table.R:280-295`; `knitr.kable.force.latex` is set nowhere); q2's qmd rejects bare `\begin{tabular}`, `\newpage` and `\textbf{x}` with `Q-2-41` and accepts a `{=latex}` fence; the ConTeXt writer accepts `tex` and `context` raw blocks and ignores `latex`; `image()` in the knitr record adapter returns `None` for a `.pdf` file; the presenter's cell path has no `text/latex` or `application/pdf` branch.
- Whether other sessions have in-flight changes to the presenter, the knitr engine, `format.rs` or `pandoc_write.rs` \[conflict risk at merge\].

## Risks

- **The crate chain is the long pole** (5.1 to 5.5 before 6.5a). Start it first; the q2 foundations run in parallel.
- **Plan 1.5 is the largest regression surface** (the extraction touches a working, tested format). The goldens and recordings are the guard; the rule is behavior-preserving only.
- **A repository that must exist and be fetchable.** q2 pins a git revision of `tinytex-rs`; if the repository is private, any CI that builds q2 needs credentials, and release builds use `--locked`. Gordon creates it (5.1).
- **Template fit for tectonic** is untested (6.10).
- **Block 9 meets the one-presenter epic** on `ts_record.rs`, `presenter/` and the parity manifest (plans 9.2 and 9.8). Rebase on what has landed before starting either, and record the commit.
- **Plan size.** About 73 plans; blocks 6 and 8 are the heaviest. Merge plans only if two of them prove inseparable in practice.
- **wasm verification cost.** Plans that change code compiled into wasm run `npm run build:wasm`; the full hub-client verification is limited to 8.1, 8.5, 8.9, the block boundaries and the closeout.
- **Format extensions are unsupported** (D47), so a journal template such as `acm-pdf` will not work with the TeX family until Phase 5a is built; the docs say so.
- **Builds in place leave files in the source tree** (Quarto 1's behavior): the `.log` and auxiliary files after a failure, a `<stem>.tex` that overwrites a hand-written one, `<stem>_files/mediabag/`. The docs say so (10.1, 10.3), and static preview's watch policy ignores them (8.2).
- **One TeX build at a time** (D52) makes a long build block other previews and project renders. Parallel TeX is deferred.
- **Long-lived branch drift.** One integration branch will diverge from `main` over a long period (the branch that this document sits on had 1811 commits to absorb in one rebase). Rebase or merge `main` at block boundaries.

## Sources

**q2 (paths as of `a3cb3e2de`).** `crates/quarto-core/src/format.rs`; `.../pandoc_filters/{mod,bundle,harness,params,format_defaults,typst_params}.rs`; `.../stage/stages/{pandoc_write,typst_compile,pandoc_prepare}.rs`; `.../pipeline.rs` (stage lists around line 825, transform buckets); `.../render_to_file.rs`; `.../output_ext.rs`, `metadata_layers.rs`, `format_resolution.rs`, `record/source_key.rs`; `.../pandoc_request/{formats,render,typst_pdf}.rs`; `.../preview_out.rs`; `.../child_runner.rs`; `.../project/book/{scope,single_file_render}.rs`; `.../engine/knitr/{target_route,format,hash_rule}.rs` and `resources/rmd/`; `.../presenter/{inline,options,cell}.rs`; `crates/quarto-preview/src/{pdf_preview,render_helper,join_frontend}.rs` and `static_mode/`; `crates/quarto/src/commands/render.rs`, `main.rs`; `hub-client/src/components/render/{PdfPreviewPane,PreviewRouter}.tsx`, `hub-client/src/pandoc/{downloadController,nativeRender}.ts`, `components/DownloadAsControl.tsx`; `.github/workflows/test-suite.yml`; `resources/pandoc-filters/` (filters, `typst-template`); `crates/pampa/tests/` for the wasm Lua rules.

**Quarto 1** (`external-sources/quarto-cli`): `src/format/pdf/format-pdf.ts` (`createPdfFormat`, `latexFormat` at line 91, `formatExtras` at 147 to 386, `pdfLatexPostProcessor` at 387 to 470, the processors through 1271); `src/command/render/{output,output-tex,render,pandoc,template,render-contexts}.ts`; `src/command/render/latexmk/{latexmk,pdf,latex,parse-error,pkgmgr,texlive,types,quarto-latexmk}.ts`; `src/config/{pdf,constants}.ts`; `src/core/tex.ts`; `src/resources/formats/{pdf,beamer}/pandoc/`; `src/resources/schema/{document-latexmk,document-options,document-pdfa}.yml`; `src/resources/filters/` (latex-conditional Lua) and `src/resources/pandoc/datadir/_format.lua`; `tests/unit/latexmk/`, `tests/docs/latexmk/`, `tests/smoke/render/render-pdf*.test.ts`. Tags `v1.11.3`, `v1.11.6` (the q2 pin), `v1.11.9`.

**tinytex (R)** (`external-sources/tinytex`, read from `main` with `git show main:R/latex.R`): `R/latex.R` (`latexmk`, `latexmk_emu`, `show_latex_error`, `latex_warning`, `needs_rerun`), `R/tlmgr.R`, `R/install.R`, `tests/test-cran/` and `tests/test-ci/`.

**Pandoc** (`external-sources/pandoc`): `src/Text/Pandoc/PDF.hs` (`makePDF`, `runTeXProgram`, `tectonic2pdf`), `src/Text/Pandoc/App/CommandLineOptions.hs` (the engine list).

**Plans and notes:** `claude-notes/plans/2026-10-15-format-resolution-epic.md` and `2026-10-15-fr-f2-metadata-layers.md`; `2026-10-30-knitr-execution-records-epic.md`; `2026-11-07-one-presenter-path-epic.md` (on the branch `feature/riu-follow-up-review`); `2026-08-03-q2-preview-live-share-iroh.md`; `2026-08-13-live-share-local-spa-assets.md`; `2026-08-20-pandoc-hybrid-epic.md`; `claude-notes/designs/{pandoc-hybrid-architecture,transform-pipeline-phases,path-resolution-model}.md`; `docs/guides/projects/preview.qmd` (the Sharing section).

## Conventions for the plans

- One plan document per numbered plan, in `claude-notes/plans/2026-11-18-tex-output-epic/` as `NN.M-slug.md` (a deliberate exception to the dated-name convention, so that the 73 plans stay together): overview, a checklist with the tests as the first phase, details, and the verification gate. Cite this epic, name the plans it depends on, and say what "done" means.
- Gate per plan: `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo nextest run -p <crate>` (never pipe nextest through `tail`), plus the Windows cross-check when the plan adds `cfg` gates or platform code (`cargo clippy -p <crate> --all-targets --target x86_64-pc-windows-msvc -- -D warnings`); `cargo xtask lint`; a full `cargo xtask verify` at block boundaries and after plans that touch wasm-shared code.
- Report snapshot changes with counts and a summary, and list the files; run the plan file through `q2 render --strict` before any push.
- Plans that touch `hub-client/` follow the changelog two-commit workflow and `npm run build:all`; plans that change code compiled into wasm run `npm run build:wasm` (a manual `q2 preview` check also needs `cargo xtask build-q2-preview-spa` and `cargo build --bin q2`); plans that change `docs/` refresh the embedded docs with `cargo xtask build-agents-docs`.
- Do not open braid strands for work that belongs to a plan. Do not push without Gordon's approval.

### Closeout record (plan 10.4, 2026-11-20)

What the plans answered, for the items above that were open:

- The native executor inherits the parent environment: confirmed by reading and by the end-to-end render \[plan 6.9\].
- E2E workflows hosting TeX: plan 6.11 added TeX to them; a real Playwright run passed (not skipped) with TinyTeX found under `~/Library/TinyTeX`.
- A remote image through route Ours: **not verified.** No network-gated fixture exists; the code path is the vendored `pdf-images.lua` through the mediabag. Carried forward under plan 6.5a's "Deferred to Gordon". Route Pandoc-built fetches the image itself (plan 6.9).
- Real `tlmgr` behavior and `Prefer::System`: plans 5.3a and 5.3b built the wrapper against a fake `Exec` and the development TinyTeX; the cross-process lock stays the strand `bd-sgmdpjrw`.
- ConTeXt in CI: plan 6.2 chose `tlmgr install context` on the CI runners and added a gated recipe test; the CI run has not happened (no pushes) and no `context` binary is on the development machine, so the ConTeXt tests skip here (Gordon: first CI run, listed in plan 6.2).
- Tectonic: the gated fixture exists (plan 6.10) and has **not run** (no `tectonic` on the development machine); carried forward under plan 6.10's "Deferred to Gordon".
- The knitr questions (`kable` attributes, `animate`, widgets) and the Jupyter `pdf-engine` question: answered in plans 9.3 and 9.7. `knit_print.knitr_kable` loses the `format` attribute, so there is no R-side signal for raw LaTeX tables.
- `pdf-engine` reaching the merged metadata and `QUARTO_FILTER_PARAMS`, and the allow-list keys: plans 3.3 and 3.7 added the contributor and tests.
- The `output_dir` limit for `biber` and `context`: unchecked (broken `biber` in the development TinyTeX, no ConTeXt); plan 5.4b's "Deferred to Gordon".
- Not pursued, as decided earlier: `latex-auto-mk: false` postprocessor behavior; the level-2 TeX Live restricted-shell claims (strand `bd-53ghs702`).
- In-flight conflicts with other sessions' work: handled at each landing by the protocol's rebase and regate.

Strand state at closeout (checked with `braid show`): every strand named in this document resolves and is open, except `bd-lo1cs7u5` and `bd-4y5scdhp`, which plan 9.5 closed. `bd-x8ft1hvi` (static-mode PDF viewer and reveal.js IDE bridge) stays open: block 8 made `--static` serve TeX PDFs and gave the viewer and hub-client PDF panes, but neither the pdf.js static viewer nor the `reveal-*` bridge is in this epic. `bd-6gs0u0n1` stays open as the measurement task only (its persistent-directory half is moot). Both received a comment.

## Filed strands (2026-11-17)

The deferred-work strands listed above were filed on 2026-11-17. The epic text above is unchanged; this section only records the references.

| Strand | Title |
|---|---|
| `bd-5dbl3tfm` | External PDF engines: design for `wkhtmltopdf`, `weasyprint`, `prince`, `pagedjs-cli` and `pdfroff` |
| `bd-lpqbea8c` | Book projects: LaTeX and PDF output (`book-latex`) |
| `bd-ejvwhtiz` | verapdf validation of PDF/A, PDF/UA and PDF/X output |
| `bd-6gs0u0n1` | LaTeX preview: measure cold versus warm builds, then consider a persistent build directory (the second half is moot since Rev 11: preview builds in place) |
| `bd-rkfz1p3y` | LaTeX errors: map line numbers back to the `.qmd` source |
| `bd-53ghs702` | Shared preview: confine guest file reads for TeX (level 2 policy) |
| `bd-sgmdpjrw` | Cross-process `tlmgr` lock for the `tinytex-rs` crate |
| `bd-j639bp7b` | PDF preview progress: replace polling with SSE |
| `bd-022y4l47` | LaTeX PDF in the browser-only hub (`latex.wasm` host) |
| `bd-3gzfms7b` | DVI and XDV output (`--no-pdf`, the `latex` engine) in `tinytex-rs` and q2 |

Filed during the second review (2026-11-20): `bd-y9t3phy4` (`-M` with `--ui editor` for every key), `bd-mfwe9mp4` (render several formats of one document in one invocation) and `bd-u457m5l4` (simplify the array-valued `-M` docs).

Existing strands that received a comment pointing at this epic: `bd-6s1fi9c7` (installer), `bd-pyxh7mit` (`pandoc_args` ignored), `bd-k8ui7n5m` (repeated `-M` keys). `bd-zgj7nfuv` (extensions in early resolution) was filed earlier in the design session.

## Notes for plan authors

Background that the plans assume. Facts here were checked in the repository unless marked otherwise.

**Repository rules every plan applies.** The plans do not restate them.

- New integration tests go in `crates/<crate>/tests/integration/<name>.rs`, registered in that directory's `main.rs`; never a new top-level `tests/<name>.rs` (`.claude/rules/integration-tests.md`).
- Read string-valued metadata keys (`pdf-engine`, `documentclass`, `classoption`, `papersize`, and so on) with `as_plain_text()`, never `as_str()` (the `metadata-as-str` lint); a bare YAML string is `PandocInlines`.
- The crate builds the `TEXINPUTS` and `BSTINPUTS` lists from the paths q2 passes (Quarto 1's `;`-joined form with a trailing `;`); q2 code never joins path lists with a literal separator.
- A line number cited from Quarto 1 names the tag it was read at: `v1.11.6` for the vendored resources and the fixup source, `v1.12.3` for the latexmk driver, the TinyTeX install code and `parse-error.ts` that the crate ports (D59); lines on `main` differ. Read both through `git show`, never the working tree.


**A TeX primer.**

- A LaTeX build turns `doc.tex` into `doc.pdf` and leaves auxiliary files: `.aux` (cross-reference and citation data), `.toc`, `.lof` and `.lot` (lists of contents), `.idx` (index entries, which `makeindex` turns into `.ind`), `.bcf` and `.bbl` and `.blg` (bibliography files for `biblatex` with `biber`, and for `bibtex`), `.out`, `.fls`, and the `.log`. A build needs several engine passes because one pass writes data that later passes read; the `.log` says "Rerun to get cross-references right" when another pass is needed.
- Bibliographies: with citeproc (resolved by Pandoc or q2) no TeX tool runs. With `natbib`, `bibtex` reads the `.aux`; with `biblatex`, `biber` reads the `.bcf`. The `cite-method` key selects between them.
- A missing package shows up in the log as a missing file (for example, a `foo.sty` that cannot be found). `tlmgr search --file --global` maps a file to a package, and `tlmgr install` installs it. Missing fonts are recorded in `missfont.log`.
- TeX Live is a full distribution; TinyTeX is a small TeX Live tree that installs packages on demand; MiKTeX has its own package manager (not `tlmgr`). The engine finds files through `TEXINPUTS` and related variables; `-output-directory` redirects the outputs; `-interaction=batchmode -halt-on-error` make an engine non-interactive.
- The marker protocol, with two illustrative examples (not exact Quarto 1 output). The Lua emits a definition and a later reference, and the fixup substitutes one for the other:

  ```text
  %quarto-define-uuid: GUID1
  \label{tbl-x}
  %quarto-end-define-uuid
  ...
  \caption{A table GUID1}
  ```

  becomes `\caption{A table \label{tbl-x}}`. A bare `%bib-loc-124C8010` line (where the bibliography div sat) becomes `\printbibliography[heading=none]` for `biblatex`.
- First runs are slow: LuaLaTeX builds a font database the first time, and `fmtutil` rebuilds formats after some installs. Expect minutes on a fresh machine; this is why preview shows progress.

**Developer workflow.**

- A dev machine needs a TeX installation (TinyTeX or TeX Live) for the gated tests; plan 6.1 documents the exact steps and the variable or tier that enables them.
- While the crate is being built in the other repository, use a local path dependency or a Cargo `[patch]` override in a working copy; the committed `Cargo.toml` pins a git revision or tag. Anything that builds q2 (CI, release) needs read access to that repository.
- Read Quarto 1 at a tag without moving the clone (it is a working checkout; do not switch its branch): `git -C external-sources/quarto-cli show v1.11.6:src/format/pdf/format-pdf.ts`. Read R at its pinned commit: `git -C external-sources/tinytex show 7818777:R/latex.R` (D59; `main` has moved, and the checkout is a feature branch). Never reference `external-sources/` from compiled code or tests; copy what you need and register vendored assets in `resources/vendored.toml`.
- The Pandoc recordings are captured Pandoc invocations kept as fixtures (`crates/quarto-core/tests/fixtures/pandoc-recordings/`, captured with `cargo xtask capture-pandoc-recordings`); the typst goldens are the typst tests under `crates/quarto-core/tests/`. Plans 1.4 to 1.6 must leave both unchanged.

**Jargon used above without definition.**

- **Finding B1** (from the earlier review of this epic): the compile stage is gated purely on `FormatIdentifier::Pdf` in the stage-list builder, with no render config threaded into the builder and no config-dependent stage list; the stage itself branches. Not related to the transform buckets below, despite the name.
- **Transform buckets B1 to B4** (`pipeline.rs`, `claude-notes/designs/pandoc-hybrid-architecture.md`): B1 is the format-neutral semantic core (before the Pandoc cut, shared by every format); B2 is format-family scaffolding (before the cut, per family, dropped at the cut); B3 is a shared post-core service that crosses the cut and runs for Pandoc too (resource staging, link rewriting, `editorial-marks-typst`); B4 is format presentation (dropped at the cut). Only B1 and B3 survive the cut.
- **Phases** (`Normalization`, `Crossref`, `Navigation`, `Finalization`): the rank order every transform in the pipeline must respect; a format-specific presentation transform that consumes floats, captions, numbers or resolved references belongs in `Finalization`, after `crossref-render` (`claude-notes/designs/transform-pipeline-phases.md`).
- **Wire cut:** where the AST is serialized for Pandoc. **Route R and Route N** are the Lua shim's two dispatch routes; see the hybrid architecture design.
- **KNR-3 decision 8:** the output format is a flat option on each structured knitr unit and is part of its hash. **Knitr decision 26:** the corpus parity bar is Identical and SyntaxLevel only. **OPR-0:** the one-presenter-path epic's measurements of what Julia and knitr do for each target today. **F1 to F8:** the plans of the format-resolution epic (`claude-notes/plans/2026-10-15-fr-f*`).
- **L-tier tests:** typst tests that need a real `typst` binary and skip when it is absent; the TeX gating tier copies the idea.
- **`Q-5-33`:** "Format Not Supported by Book Projects", the error a whole-book render gets for a format other than `html`, `typst` and `epub`. (The notice "Book scope does not apply to this format" carries no code.)
- **"Pass 1" and "Pass 2"** mean three different things in this document: q2's project passes (Pass 1 parses and checks, Pass 2 renders, in parallel), the fixup stage's two line-processing passes, and the engine's repeated passes. Context says which.

**Existing code the epic did not mention.**

- `crates/quarto-core/src/engine/execute_info.rs` already forwards Quarto 1's list of render keys to engines, and that list includes every `latex-*` key (`latex-auto-mk`, `latex-auto-install`, `latex-min-runs`, `latex-max-runs`, `latex-clean`, `latex-input-paths`, `latex-makeindex[-opts]`, `latex-tlmgr-opts`, `latex-output-dir`, `latex-tinytex`) and `pdf-standard`; `ts-packages/quarto-api` mirrors it. Engines already receive these keys, so do not duplicate that path, and keep the key vocabulary identical.
- Not checked: whether q2 has YAML schema or editor-completion data for the new keys (a repository search found none outside that list).


**Illustrative sketches from the design session (not binding; the plans decide).**

```rust
// Early resolution (plan 1.1)
struct EarlyMetadata { layers: Vec<MetadataLayer>, format_key: String }
impl EarlyMetadata { fn get<T>(&self, field: &Field<T>, format_key: Option<&str>, include_runtime: bool) -> Option<Resolved<T>>; }  // plan 1.1

// Per-format targets (plans 1.4 to 1.6); held as Format.pandoc_target: Option<PandocTarget>
enum PandocTarget { Generic(GenericTarget), Typst(TypstTarget), Epub(EpubTarget),
                    Docx(DocxTarget), Tex(TexTarget) /* + Beamer, Context variants */ }
// hooks: prestep, prepare_ast, param_contributors, pre_write_checks,
//        extra_args_and_files, output_plan, resource_needs
enum TargetInputs { None, Typst(TypstPrepInputs) }  // the TeX family needs no typed prestep input

// Dispatch (plan 2.2), a pure function
enum Family { Latex, Context, External }
enum Route { Ours, Pandoc, None }
struct TexDispatch { family: Family, route: Route, writer: &'static str, artifact_key: String }

// Hand-off to the compile stage (plan 6.5a)
struct TexJob { tex_path: PathBuf, final_path: PathBuf, keep_tex: bool,
                citeproc_resolved: bool, bibliography_files: Vec<PathBuf>, engine: EngineSelection }
struct OutputPlan { intermediate: Option<PathBuf>, final_path: PathBuf, is_intermediate: bool }
```


**TeX domain gotchas not written down.**

- TeX Live freezes yearly. A pinned TinyTeX in CI stops being able to install packages once the next TeX Live is released (`tlmgr` reports that the local TeX Live is older than the remote repository), so auto-install tests start failing on a calendar date. Plan 6.1 should pin the package repository to a historic mirror as well as the TinyTeX version.
- Tests that install packages depend on the network and on CTAN mirrors; most tests should disable auto-install and a few dedicated ones should install.
- PDFs are not byte-reproducible (creation dates, document IDs); assert on text and metadata with the `quarto-test` PDF assertions. The vendored template has a `pdf-trailer-id` hook.

**A tool the epic never named: `rsvg-convert`.** The vendored `quarto-post/pdf-images.lua` converts SVG images for LaTeX output by calling `pandoc.pipe("rsvg-convert", ...)` by bare name, and fails the render with "Please ensure that rsvg-convert is available on the path" if it is missing (the option `use-rsvg-convert` turns the conversion off). So a document with an SVG image needs `rsvg-convert` on `PATH` for the TeX family. Plans 6.1 and 6.11 (CI), 7.4 (the SVG fixture), 10.2 (the installation guide) and the preview host all need it. q2 already knows the tool in one place (`RasterizeSvgImagesStage`, only for docx and pptx in the browser, because pandoc.wasm lacks it). Also note the epic's own doc: the failure surfaces as a Pandoc error (`Q-20-3`), not a `tex` code.

**How the hybrid leg calls Pandoc.** Plan authors will need the shape: Pandoc reads the document as JSON (`-f json`) with the merged metadata inside it, and the argument vector is roughly `-f json -t <writer> --data-dir <share>/pandoc/datadir -L <share>/filters/main.lua --resource-path <doc_dir> -o <output>` plus format arguments (typst adds `--standalone --wrap none --default-image-extension svg`), with the filter parameters passed as a base64 blob in the `QUARTO_FILTER_PARAMS` environment variable (`pandoc_filters/params.rs`). This is why most Quarto keys reach Lua and the template without any forwarding.

**Quick-start examples.** For orientation (illustrative):

```yaml
format:
  pdf:
    pdf-engine: xelatex          # or lualatex (the default), pdflatex, latexmk, tectonic, context
    cite-method: natbib          # or biblatex; the default is citeproc
    latex-auto-install: false    # do not install missing packages
    keep-tex: true               # keep the intermediate .tex
```

Command line: `q2 render doc.qmd --to pdf -M pdf-engine:xelatex` (the supported way to choose the engine; `--to latex` stops at the `.tex`).

**Checked and fine.** q2 already pins git dependencies (`typst-gather`, `runtimelib`, `pdf-extract`) and has no `deny.toml`, so pinning `tinytex-rs` by revision is normal and needs no policy change. The release workflow's `--locked` build is compatible with it.
