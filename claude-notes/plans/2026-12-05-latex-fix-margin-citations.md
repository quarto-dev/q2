---
title: 'LaTeX fix plan: margin citations, margin tables and table footnotes'
date: 2026-12-05
description: 'citation-location: margin under citeproc, a table in the margin written as margintable, and the footnote form for a note in a table cell; owns four expected-failure documents.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plans [4.4](2026-11-18-tex-output-epic/04.4-fixup-margin-sidenotes-captions.md) (margin, sidenotes, captions; its tag on `footnotes-latex-xfail` says "no open plan owns it") and [3.7](2026-11-18-tex-output-epic/03.7-citation-handling-tex-family.md) (citation handling, decision D42).

## Overview

Three separate defects.

1. **`citation-location: margin` is ignored under citeproc.** q2 reports `Q-28-9` ("Margin citations are not supported with citeproc", `crates/quarto-core/src/stage/stages/user_filters.rs:150`) and leaves the citation inline: `(Anonymous 1738)` in the text, no margin text. This was a deliberate scope cut (D42: margin citations work with `cite-method: natbib` and `biblatex` in version one, where the fixup stage rewrites `{?quarto-cite:key}`; with citeproc it is "not supported yet" and the gap is listed under differences from Quarto 1). The hint tells the user to pick `cite-method: natbib` or `biblatex`. Quarto 1 does support the key under citeproc. It writes `\marginpar{\begin{footnotesize}...Smith...}` **and keeps the inline `(Smith 2020)`** (measured by audit plan 3.5 on v1.11.9; an earlier draft of the test forbade the inline citation, which was wrong).
2. **A table in the margin is not a `margintable`.** `compute-table-margin.qmd` has a knitr cell with `#| column: margin` and `tbl-cap`; the output is a plain `longtable` and no `\begin{margintable}`. Margin figures work (`latex-margin-figure` passes), so this is specific to a table float in a margin column. The document's other assertion, `Table~\ref{tbl-cars}`, needs the [cross-reference plan](2026-12-05-latex-fix-crossref-form.md); it stays red until both land. Split the document first if the two do not land together.
3. **A note inside a table cell.** q2 writes `cell with note.\footnotemark{} \\` and a `\footnotetext{...}` after the table; the spec (and Quarto 1) expects `\footnote{...}` in the cell. The q2 build runs Pandoc 3.13; the audit's Quarto 1 reference ran the dist's Pandoc 3.10. The difference may be a Pandoc version change and not a q2 or Quarto 1 gap. The audit reviewer could not tell either (it flagged this as undetermined). Phase 0 decides it. This is a decision for Gordon if it is a Pandoc change: accept Pandoc's form and record the difference in the migration docs, or post-process to the old form.

## Quarto 1 reference

- `src/resources/filters/layout/cites.lua:1-60`, `:95-165`: the margin-citation pass. The placeholder is `\marginpar{\begin{footnotesize}{?quarto-cite:<id>}\vspace{2mm}\par\end{footnotesize}}` (`:160`); a later step fills `?quarto-cite:<id>` with the formatted reference. It also covers captions (`:19-60`) and footnotes.
- `src/resources/filters/layout/meta.lua:106-117` (loads `marginnote` and sets the geometry when margin citations are on), `:241` (`marginCitations()`).
- `src/resources/filters/layout/latex.lua:648` (`margintable` for a table float in the margin) and `src/resources/filters/quarto-post/latex.lua:252` (the comment "marginnote doesn't work well with margintable").
- `src/format/pdf/format-pdf.ts:754`, `:1276` (margin-table geometry in the template).
- Tests: `tests/docs/smoke-all/article-layout/margin-citations/` and `article-layout/tables/compute-table-margin.qmd` at `v1.11.9`.

## Failing documents (the first-phase tests)

Paths are relative to `crates/quarto/tests/smoke-all/tex/`. All pass on Quarto 1 v1.11.9 (audit plan 3.5).

- `new/citation-margin-latex-xfail.qmd`: `citation-location: margin` with citeproc; expects `\marginpar` holding the citation.
- `new/pdf-citation-margin-latex-xfail.qmd`: the same on the PDF: the citation text sits right of the text block (`rightOf`, `byMin: 5`, `byMax: 150`; Quarto 1's harness measures the word, 103.2 pt right of the line, q2's measures the line, about 22 pt; the audit widened the bound).
- `q1/article-layout/tables/compute-table-margin.qmd` (needs knitr): `margintable`, the caption and label inside it, `\end{margintable}%`.
- `new/footnotes-latex-xfail.qmd`: the table-cell note form.

A positive control exists: `new/pdf-margin-position-latex.qmd` uses a hand-written `\marginnote` and passes, so the PDF assertion can pass.

## Checklist

### Phase 0: diagnose

- [ ] Citations: read D42 in [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md) and `citeproc_defaults` / `margin_handled_elsewhere` in `user_filters.rs`; write down the cheapest design that keeps q2's citeproc and produces Quarto 1's output (the vendored `cites.lua` writes the placeholder; something must fill it with the citeproc result). Two candidate designs: (a) run the vendored pass and fill the `?quarto-cite:` placeholder after citeproc, as the fixup stage already does for natbib and biblatex; (b) write `\marginpar` directly from the Rust citeproc result. Decide with Gordon before building.
- [ ] Margin table: dump the float for `compute-table-margin` after the layout step; find where the table float with `.column-margin` stops being a margin float (the vendored `layout/latex.lua:648` is reachable for figures).
- [ ] Table-cell note: run `pandoc` 3.13 and the Pandoc that Quarto 1 ships (3.10 per audit plan 3.5) on the same JSON and compare. Report which side changed.

### Phase 1: tests first

- [ ] Confirm the four documents fail for the reasons above.
- [ ] Add a unit test for `Q-28-9` going away once the margin path exists (the existing tests in `tex_goldens/citations.rs` check it is absent for natbib and biblatex).
- [ ] Recommended new tests (the reviewers' `new_test_spec`): natbib and biblatex margin citations that assert the margin placement (the ported documents check `bibentry{}` and `fullcite{}` but not that the citation is in a margin); a margin figure caption with a citation (`cites.lua:19-40`); `pdf: noErrors` ignores LaTeX warnings, so the natbib and biblatex PDF documents cannot catch an undefined citation: add a log check or a PDF text check for `?`.
- [ ] The wide-column `table*` case was dropped by audit plan 3.5 because Quarto 1 also writes a plain longtable for `.column-screen`; do not add it back.

### Phase 2: fix

- [ ] Implement the citation design chosen in phase 0; keep `Q-28-9` for combinations that stay unsupported (say which).
- [ ] Write a margin table as `margintable` (phase 0 names the producer); keep the caption and label inside it.
- [ ] Table-cell notes: act on Gordon's decision. If the decision is to keep Pandoc's form, change the spec and the expectation in `new/footnotes-latex.qmd`'s twin and record the difference in `docs/guides/authoring/migrating-markdown.qmd` only if it is user-visible.
- [ ] Remove the tags of documents that pass; split `compute-table-margin.qmd` if it still needs the cross-reference plan.

### Phase 3: gate

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, the tex tier, `cargo xtask verify --skip-hub-build`, `npm run build:wasm`.
- [ ] End to end: `q2 render <doc> --to pdf` for `new/citation-margin-latex-xfail.qmd`; read the `.tex` for `\marginpar` and the PDF with `pdftotext -bbox-layout` for the citation's x position. Record both.

## Acceptance

The four documents pass without tags (or the footnote document has a recorded decision and an updated spec); `Q-28-9` is raised only for the combinations that stay unsupported.

## Notes

- Quarto 1 keeps the inline citation when it adds the margin note. A q2 implementation that moves the citation out of the text would differ from Quarto 1 and fail the audit's tests.
- This plan and the [cross-reference plan](2026-12-05-latex-fix-crossref-form.md) both touch `compute-table-margin.qmd`; see the split note above.
