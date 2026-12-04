---
title: 'LaTeX fix plan: float and table options'
date: 2026-12-05
description: 'Document-level fig-pos and fig-env, fig-pos on a layout cell, longtable column widths, and the lost caption of a cell-output table; owns eight expected-failure documents.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plans [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md) (the filter-params contributor) and [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md) (bottom captions).

## Overview

Four defects, found by audit plans 3.3 and 3.4. Causes are read from the generated `.tex` and the source unless marked as a hypothesis.

1. **Document-level `fig-pos` and `fig-env` are ignored.** A per-figure `fig-pos="t"` works (`new/fig-pos-element-latex` passes), a document-level one does not: the figure keeps a bare `\begin{figure}`. Quarto 1's `quarto-pre/figures.lua` reads `param("fig-pos")` and `param("fig-env")` and copies them onto each figure. q2's filter-params blob is built key by key (`FilterParamsBuilder::build`, `crates/quarto-core/src/pandoc_filters/params.rs:186`, plus the contributors), and `TexFilterParamsContributor` (`tex_params.rs`) carries `pdf-engine`, `reference-location`, `citation-location`, `text-highlighting`, `code-annotations`, `cite-method` and the beamer numbering, not `fig-pos` or `fig-env`. A search of `pandoc_filters/` for either key finds nothing. This is the likely cause for four documents (the two front-matter documents, `issue-4568`, the knitr figure); confirm in phase 0 by printing the blob.
2. **`fig-pos` on a cell whose output is a layout.** `q1/2023/12/19/7045.qmd`: the outer `\begin{figure}` of a `layout-ncol` cell has no `[t]` although the cell sets `fig-pos: t` (the subfigures are `[H]`). Quarto 1 copies `fig-pos` and `fig-env` from a subfloat to its parent (`quarto-pre/parsefiguredivs.lua:155-159`, issue 7045). Cause unread: check whether q2 runs that Lua or reimplements float parsing in Rust (`float_ref_target.rs`, `layout_panel.rs`), and where the attributes are dropped.
3. **A longtable without column widths.** `q1/2023/11/21/7655-xfail.qmd`: the knitr `kable` table is written `\begin{longtable}[]{@{}lrrrrrrrr@{}}`; Quarto 1 writes a `p{}` column spec and a `\begin{minipage}[b]{\linewidth}\raggedleft` header. Pandoc writes those only for a table whose AST carries column widths, so the difference is in the `Table` the writer receives (Quarto 1's `modules/tablecolwidths.lua`, or the pipe-table width rule: a row longer than `--columns`). Cause not determined; phase 0 finds it.
4. **The caption text is lost for a table in a cell output.** Three documents show `\caption{\label{id}}` with the caption text missing:
   - `q1/2026/06/30/14575-xfail.qmd` cases 4 to 6: a div float with a `tbl-cap` attribute, bare or wrapped in `.cell-output-display`. The placement is right (`\caption{}` sits before `\endlastfoot`); only the text is empty.
   - `q1/latex/table-captions-bottom-xfail.qmd`: a knitr `kable(format = "latex", longtable = TRUE, caption = "T7 HELLO CARS")`; the output has `\caption{\label{tbl-cars}}` and no `T7`.
   Hypothesis: the caption set by `tbl-cap` (or by kable) is not moved into the float's caption before the writer runs. The audit's reason for 14575 ("not given its bottom caption") describes the missing assertion, not the cause.

## Quarto 1 reference

- `src/resources/filters/quarto-pre/figures.lua:6-22` (`forward_pos_and_env`: document `fig-pos` and `fig-env` default onto each figure; `fig-pos: false` is removed).
- `src/resources/filters/quarto-pre/parsefiguredivs.lua:155-159` (subfloat to parent, issue 7045).
- `src/resources/filters/layout/latex.lua:121` (where `fig-pos` becomes the float option), `:633` (`figure*`), and `customnodes/floatreftarget.lua:394` (`figEnv = "figure*"`).
- `src/resources/filters/quarto-pre/table-captions.lua` (the `tbl-cap` attribute) and `modules/tablecolwidths.lua:79-102` (column widths).
- Tests: `tests/docs/smoke-all/2023/03/01/issue-4568.qmd`, `2023/11/21/7655.qmd`, `2023/12/19/7045.qmd`, `2026/06/30/14575.qmd` at `v1.11.9`.

## Failing documents (the first-phase tests)

Paths are relative to `crates/quarto/tests/smoke-all/tex/`. All pass on Quarto 1 v1.11.9 (audit plan 3.5).

- Defect 1: `new/fig-pos-front-matter-latex-xfail.qmd`, `new/fig-env-front-matter-latex-xfail.qmd`, `q1/2023/03/01/issue-4568-xfail.qmd` (a knitr cell with document-level `fig-env: figure*` and `fig-pos: htb`; needs knitr), `new/knitr-figure-latex-xfail.qmd` (a knitr cell with `fig-pos: t` writes a bare `\begin{figure}`; needs knitr).
- Defect 2: `q1/2023/12/19/7045.qmd` (needs Jupyter; the whole document is tagged, and its other assertions hide behind the tag: split it per audit plan 3.2's convention first).
- Defect 3: `q1/2023/11/21/7655-xfail.qmd` (needs knitr).
- Defect 4: `q1/2026/06/30/14575-xfail.qmd`, `q1/latex/table-captions-bottom-xfail.qmd` (needs knitr; its tag text says plan 4.2, but the table-caption cause here is the same one).

Environment for the engine documents: `claude-notes/instructions/engine-test-env.md`.

## Checklist

### Phase 0: diagnose

- [ ] Print the filter-params blob for `new/fig-pos-front-matter-latex-xfail.qmd` and confirm `fig-pos` is absent. Then find the Rust consumer of `fig-pos`/`fig-env` for floats that is *not* the Lua (the per-figure path works, so something reads the attribute).
- [ ] For 7045, find where the subfloat's `fig-pos` is dropped before the outer figure is written.
- [ ] For 7655, compare the `Table` AST q2 sends to Pandoc with the one Quarto 1 sends (look for `ColWidth`); name the producer.
- [ ] For the lost caption, dump the AST at the `Table` for `14575-xfail` case 4 and find where `tbl-cap` should become the caption.

### Phase 1: tests first

- [ ] Run the eight documents; confirm each fails for its listed reason.
- [ ] Add unit tests next to `tex_params.rs`: a document with `fig-pos` and `fig-env` yields both keys in the blob; `fig-pos: false` yields none (Quarto 1 removes it).
- [ ] Recommended new tests from the audit reviewers (not written by the audit): `tbl-pos` (Quarto 1's `10001`, a table float environment option), `fig-pos: false`, a `figure*` per figure inside a layout, and the longtable counter case (features 22 and 23 of the audit are stale or orphaned: v1.11.9 no longer decrements the counter, so check before writing a test for it).

### Phase 2: fix

- [ ] Contribute `fig-pos` and `fig-env` to the params blob (`TexFilterParamsContributor::from_meta` and `contribute`), as Quarto 1 forwards them. Keep the value types (`fig-pos` may be a string or `false`).
- [ ] Fix the 7045 propagation, the 7655 column widths and the lost caption at the producers phase 0 names. One commit per defect.
- [ ] Remove the tags of the documents that now pass; split `7045` first if it still mixes live and failing assertions.

### Phase 3: gate

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, the tex tier with the engines on (Jupyter, pinned R 4.6.2), `cargo xtask verify --skip-hub-build`, `npm run build:wasm`.
- [ ] End to end: render `new/fig-pos-front-matter-latex-xfail.qmd` with `q2 render --to latex` and `--to pdf`; read the `.tex` and the PDF; record the commands and the lines found.

## Acceptance

All eight documents pass without their tags, or a document that still fails has a narrower tag and a new owner recorded in the [overview](2026-12-05-latex-fix-plans-overview.md).

## Notes

- A float option on a figure in a callout interacts with the callout float-hold of plan 4.2 (`[H]` inside `tcolorbox`); check it in phase 3.
