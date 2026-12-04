---
title: 'LaTeX fix plan: book projects with latex and pdf (bd-lpqbea8c)'
date: 2026-12-05
description: 'Let a book project render to latex and pdf as one book, as Quarto 1 does; owns the three book fixtures that audit plan 3.8 added.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** decisions D2 and D3 of [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md) (book projects for the TeX family were deferred) and audit plan [3.8](2026-12-04-latex-test-audit-epic/03.8-book-projects.md).

## Overview

`q2 render` rejects a book project whose format is `latex` or `pdf` with `Q-5-33` ("Format Not Supported by Book Projects"). `is_supported_format` (`crates/quarto-core/src/project/book/project_type.rs:38`) allows `html`, `typst` and `epub` only. Quarto 1 builds one book through LaTeX. The strand `bd-lpqbea8c` says a TeX book "renders per page with the Q-5-39 notice"; that is wrong, measured on 2026-12-05 it is the error `Q-5-33`. Correct the strand text when it is next touched.

What Quarto 1 does, and what to reproduce:

- Each chapter's Pandoc run uses `documentclass: scrreprt`, `papersize: letter` and `top-level-division: chapter`, so chapters are `\chapter`, not `\section` (`src/project/types/book/book.ts:247-258`).
- The chapters merge into one `.tex` and one PDF. A `latex` book writes `_book/book-latex/Test-Book.tex`; a `pdf` book writes `_book/Test-Book.pdf` (measured by audit plan 3.5 on v1.11.9).
- Parts become `\part{...}`, an appendix starts at `\appendix` and numbers with letters, cross-chapter references are `\ref{...}` into the one document, and one bibliography ends the book.

The typst and epub single-file merge already exists (`single_file_render.rs`, which anticipates `Pdf` for `top-level-division`) and is the model.

## Failing documents (the first-phase tests)

Under `crates/quarto/tests/smoke-all/tex/book/`. Each index carries `render-project: true` and an `expect-fail` tag naming `bd-lpqbea8c`. The nine chapter and appendix files are skipped by the harness ("no test specifications found") and are not tagged; they are inputs.

- `book/chapters-parts/index.qmd` (`latex`): `\chapter`, `\part`, `\appendix`, no `\section` for a chapter.
- `book/crossref-bib/index.qmd` (`latex`): a cross-chapter `\ref`, one bibliography, no `quarto-cite` residue.
- `book/pdf-book/index.qmd` (`pdf`): the PDF text shows the part, chapter numbers (`1 First chapter`, `2 Second chapter`, `A Extra`; no "Chapter N" prefix, as Quarto 1 prints), the appendix letter and a resolved cross-chapter reference.

Quarto 1 confirmation (audit plan 3.5, v1.11.9): `pdf-book` passes there; for the two `latex` books Quarto 1 writes the `.tex` under `_book/book-latex/`, not at the path its own verifier reads, so its run reports a missing file; every regex was checked against the kept file by hand and all hold. When the q2 harness reads a book's `.tex`, it must look where q2 writes it: decide that location in phase 0 and say whether it matches Quarto 1's.

## Quarto 1 reference

- `src/project/types/book/book.ts:247-258`: the `latex` branch of `formatExtras` (`scrreprt`, `letter`, `chapter`).
- `src/project/types/book/book.ts:149-153`: `isSupportedFormat` is true for any format with `extensions.book`; `latex` and `pdf` have it.
- The merge, output directory and `keep-tex` rename: read `src/project/types/book/` and `src/command/render/` at `v1.11.9` in phase 0 and list the exact files and lines in this plan (they were not read for the audit).

## Checklist

### Phase 0: diagnose

- [ ] Read how `typst` and `epub` merge chapters (`crates/quarto-core/src/project/book/single_file_render.rs`, `format_consolidates_book`) and write down which parts transfer to the TeX family and which are Typst-specific.
- [ ] Decide the output paths (`_book/book-latex/<title>.tex`, `_book/<title>.pdf`) and the harness lookup for a book's kept `.tex`; record where it differs from Quarto 1.
- [ ] Settle D3's text: whole-book scope renders one book; a chapter or a named file still renders as a standalone document (the existing rule). Say how `Q-5-33` changes (it stays for docx and pptx).
- [ ] Decide how the crossref numbers come out. The [cross-reference plan](2026-12-05-latex-fix-crossref-form.md) makes LaTeX count; a merged book needs `\label` and `\ref` to be unique across chapters (chapter anchors, section ids).

### Phase 1: tests first

- [ ] Run the three fixtures and confirm each fails with `Q-5-33` (they do; plan 3.8 measured it).
- [ ] Add the recommended controls (the reviewers flagged the three fixtures as the only book coverage and all xfail): a `typst` book that still renders, a `latex` book rendered for one chapter only (the standalone-chapter rule), and a docx book that still gets `Q-5-33`.
- [ ] Unit-test `is_supported_format` for `Latex`, `Pdf` and `Beamer` (beamer is not a book format in Quarto 1; check and pin whatever Quarto 1 does).

### Phase 2: fix

- [ ] Admit `latex` and `pdf` in `is_supported_format`; set `scrreprt`, `letter` and `top-level-division: chapter` as `book.ts:247-258` does.
- [ ] Merge the chapters into one document and run the TeX writer and compile stage once. Parts, the appendix and the single bibliography follow the typst merge.
- [ ] Write the output where phase 0 decided; keep `keep-tex` working for books.
- [ ] Remove the three tags and run the tier.

### Phase 3: gate and close

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, then the tex tier (`SMOKE_FILTER=tex/book/ cargo nextest run -p quarto -E 'binary(integration) & test(smoke_all::)' --no-capture`, TinyTeX on PATH).
- [ ] `cargo xtask verify --skip-hub-build`; `npm run build:wasm` (the crate is in the WASM build).
- [ ] End to end: `q2 render <book dir> --to pdf`, read the PDF text with `pdftotext -layout`, record the invocation and the output. Also try `q2 preview` on a book only if preview supports TeX books at all; otherwise say so.
- [ ] Close `bd-lpqbea8c` with the commit named, once the tests pass.

## Acceptance

- The three book fixtures pass without tags.
- A `latex` book and a `pdf` book render as one book with the structure above; a docx book still fails with `Q-5-33`.

## Notes

- This is the largest of the fix plans and the only one that changes project orchestration. It depends on the cross-reference plan for correct chapter references, and on nothing else.
- Part of the book's `expect-fail` coverage is thin on purpose: a failing project render hides every other assertion, so list per-assertion twins only after the render works.
