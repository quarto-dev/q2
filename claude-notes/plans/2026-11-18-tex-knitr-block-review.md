---
title: 'TeX output plans: knitr block review'
date: 2026-11-18
description: 'Record of the review of block 9 (the knitr LaTeX lift): two independent reviewers, what the lead verified, what Gordon decided, what changed in the plans, and what stays open.'
status: complete  # folded into the epic as Rev 12 and into plans 9.1 to 9.8; the open list below is the remainder
---

Record of the review of block 9 of the [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) (plans 9.1 to 9.6 as written in Rev 11, see the [plan index](2026-11-18-tex-output-epic/index.md)). The earlier reviews looked at the whole epic and touched block 9 only for naming; this one read the block against Quarto 1, Pandoc and knitr, and against the code as it stands.

## Method

Two read-only Sonnet reviewers with different questions. One reviewed the design: what Quarto 1 does for LaTeX targets that the plans omit, the split of work between the R scripts, the presenter and the `.tex` fixups, the target classification, the Julia admission, and whether the claim that the block is independent holds. The other reviewed implementability: every file, line, symbol, command and test name the plans cite, whether the claimed current behavior holds, whether each checklist can be executed as written, dependencies and shared files, plan size, and drift since the plans were written (checked at `9a1569d64`; `origin/main` was 17 commits ahead and none touched these paths). The lead then checked the claims that changed a plan by running knitr, running `q2 render`, and reading the sources of knitr, Quarto 1 and Pandoc (3.11-371), and the open design questions were decided with Gordon.

## Verified by the lead (ran or read)

- `kable` returns a pipe table when `rmarkdown.pandoc.to` is `latex` and when it is `context` (ran knitr 2026-11-18); `kable_format` returns `latex` only when `knitr.kable.force.latex` is set (`table.R:280-295`), and nothing in Quarto 1's R resources, q2's R scripts or the rmarkdown tree sets it. `is_latex_output()` is true for `latex` and `beamer` alone (`utils.R:443-445`).
- q2's qmd rejects a bare `\begin{tabular}{ll}`, `\newpage` and `\textbf{x}` with `Q-2-41` and accepts a `{=latex}` fence (the design reviewer ran `q2 render --to native`).
- Quarto 1 fences only what it generates (the animation block, `hooks.R:712-724`; Jupyter `text/latex` as `{=tex}`, `jupyter.ts:2099`) and fences HTML by pattern (`patch.R:99-140`); bare LaTeX works through Pandoc's `raw_tex`.
- Pandoc decides raw TeX with its LaTeX parser behind a backslash-plus-letter gate (`Readers/Markdown.hs:1165-1176`, `Readers/LaTeX.hs:164-180`); the result is tagged `tex`. The LaTeX writer accepts `tex` and `latex`; the ConTeXt writer accepts `tex` and `context` (`ConTeXt.hs:245`, `:652`).
- q2 links tree-sitter grammars and no LaTeX grammar; `pest` is in `Cargo.lock` only through `insta`.
- `image()` in `engine/knitr/pieces_map.rs` maps PNG, JPEG and SVG and returns `None` otherwise, and the `Plot` and `ImagePaths` arms propagate it with `?`.
- `display_data_mime_type` uses `extend` (`inline.rs:112`); Quarto 1 uses `unshift` (`display-data.ts:79`); the shared fixture `display-data-precedence.json` and the TypeScript port (`display-data.ts:113`) encode the old order. The cell path has no `text/latex` or `application/pdf` branch.
- The corpus records a LaTeX target as `Fallback` and counts it `not_compared` (`knitr_corpus_gate.rs:280-285`); `KNR_DIRECT=1` presents as HTML.
- OPR-7e is complete: a `cache=TRUE` hit is a record cell; levels 1 and 2 stay out of the record. Its run did not try `pdf` after `html`.
- `jupyter_setup_code(language, vars)` is the per-document kernel setup hook (`execute_info.rs:568`, called from `text_execute.rs`) and sets only environment values; no q2 code sets Matplotlib formats or the pandas LaTeX representation.
- The parity runner compares four formats and extracts three more (`opr_parity_runner.rs:84-93`); `JULIA_PRESENTED_TARGETS` excludes `pdf` and says `latex` and `beamer` never reach an engine.
- Every file and line citation of plans 9.1 to 9.6 was correct except the manifest line ranges and the `frozen_path` description (the implementability reviewer; Quarto 1 lines checked against `v1.11.6`).

## Findings and what changed

| Finding | Severity | Where it went |
|---|---|---|
| `.pdf` figures cannot be recorded (`image()`), so after plan 3.3 nearly every figure chunk falls back | blocking for the flip | Plan 9.3 (adapter arm), plan 9.2 (presenter image), fixtures with explicit `fig-format: pdf` (9.3, 9.4) |
| The presenter has no `text/latex` or `application/pdf` writer; the ranking fix alone presents nothing; the shared fixture and TypeScript port change with it | blocking | Plan 9.2 (rewritten) |
| Raw LaTeX cannot be written as bare markdown in qmd | should-fix (narrow: kable is pipe tables) | D54; plan 9.2 (scanner, `{=tex}` writer), plan 9.3 (R-side tag), plan 9.5 (migration page) |
| The corpus cannot show a LaTeX target before the flip | blocking for 9.2 and 9.3's verification | Plan 9.3 (local experiment, R-side capture tests) |
| Julia admission cannot be independent: no TeX identifiers, no TeX extractor | blocking for 9.4's Julia half | D53; new plan 9.8; plan 9.4 loses Julia |
| Jupyter is never set up for PDF output | should-fix | D53; new plan 9.7 |
| The cache text in 9.4 and 9.5 was stale | blocking (wrong statement) | Plans 9.4 and 9.5; engine-level cache test across formats |
| The block is not independent of plan 3.3 (figure format) or of header includes | should-fix | 9.4 sets the format explicitly; plan 3.3 re-runs the corpus; plan 3.2 gets a header-includes item; plan 9.6 confirms in the `.tex` |
| `pdf` with `pdf-engine: context` is presented as LaTeX | should-fix | D55 (accepted, with the Jupyter mitigation); plans 9.1, 9.5, 9.7, 7.3 |
| `context` is not a TeX target for tables (the regex picks the figure device only) | should-fix | Plan 9.1 Overview and Details; plan 9.5 |
| The R unit test in 9.1 cannot call `is_pandoc_latex_output`; the new bool has three construction sites; the class type name clashes with the dispatch family | should-fix | Plan 9.1 |
| Document-level `fig-pos` has no source; the rule lives in two places | should-fix | Plan 9.2 (source), plan 9.4 (drift test) |
| `tbl-` with a raw-LaTeX table has no q2 step; widgets have no PDF path; the animation design was "confirm"; `pdfcrop` on the R `PATH` | should-fix | Plan 9.3 (fixtures first; file a strand where a gap has no owner in the block) |
| Plan 9.6 named no crate, test file or filter; lacked 6.3a; `knitr` and the R and Jupyter gates missing from 6.3a | should-fix | Plans 9.6 and 6.3a |
| 9.2 and 9.4 had no end-to-end check | should-fix | Each states that plan 9.6 is its proof |
| The animate fixture already exists; `frozen_path` includes the group in `name`; the manifest line numbers; `texinfo`, `pdf-smart` and `acm-pdf` strings | nit | Plans 9.1, 9.3, 9.4 |

## Decided with Gordon

1. **Raw TeX (D54):** use an R-side signal where one exists, fence as `{=tex}` in the presenter, add a small scanner for whole-string raw TeX in passthrough markdown, and add no parser dependency.
2. **Julia and Jupyter (D53):** Julia admission becomes plan 9.8, after the writers; Jupyter kernel setup stays in block 9 as plan 9.7.
3. **`pdf` with the ConTeXt engine (D55):** accept the limitations, with the mitigation of skipping the pandas LaTeX representation where the explicit engine is known.

D56 lists the plan-level choices the lead made while folding this in; Gordon has not reviewed them.

## Not verified

- That Quarto 1 really produces the same wrong output for `pdf` with `pdf-engine: context` (inferred from its classification of the plain format string; not run).
- What `kable(format = "latex")`, `kableExtra` and an animated chunk yield under capture; plan 9.3 measures them first.
- Whether the explicit `pdf-engine` is reachable when the Jupyter kernel starts (plan 9.7, Phase 1).
- That `hooks.R:915-926` and the presenter agree on `fig-pos` (plan 9.4's drift test).
- That the TeX template consumes the rendered `header` slot (plan 3.2).
- The cell-path line numbers (`cell.rs:969`, `:1828`) and `capture.R:144` come from the reviewers; the lead read the function and the setup, not every cited line.

## Open

- A possible defect outside this epic: Quarto 1 sets the Matplotlib format for every target, so `fig-format: svg` in an HTML Jupyter document gives SVG, and q2 appears to give PNG (no setup exists). Plan 9.7 deliberately leaves HTML alone. Confirm and report it separately.
- Whether `-smart` extension spellings (`pdf-smart`) should be classified like `pdf+smart`: pinned, unchanged (plan 9.1).
