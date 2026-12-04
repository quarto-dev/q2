---
title: 'LaTeX fix plans: overview and ownership'
date: 2026-12-05
description: 'The nine fix plans and one follow-up plan written by plan 3.6 of the LaTeX test audit, with the owner of every expected-failure document and the order to run them in.'
status: open  # plans only; nothing is fixed
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). On 2026-12-05 the tex tier had 221 documents: 149 pass, 61 expected failures, 11 skipped, 0 failed. Every one of the 61 tagged documents is owned by exactly one of the plans below. The audit made no fix, opened no strand and pushed nothing.

## The plans

| Plan | Documents | Reopens | Depends on |
|---|---:|---|---|
| [Cross-reference form (bd-7sv0izmz)](2026-12-05-latex-fix-crossref-form.md) | 24 | TeX 4.2 | nothing |
| [Book projects (bd-lpqbea8c)](2026-12-05-latex-fix-book-projects.md) | 3 | TeX D2, D3; audit 3.8 | crossref form (chapter references) |
| [Float and table options](2026-12-05-latex-fix-float-table-options.md) | 8 | TeX 3.3, 4.2 | nothing |
| [Margin citations, margin tables, table footnotes](2026-12-05-latex-fix-margin-citations.md) | 4 | TeX 4.4, 3.7 (D42) | crossref form for one assertion of `compute-table-margin` |
| [Syntax highlighting and code listings](2026-12-05-latex-fix-code-highlighting.md) | 7 | TeX 4.5, 3.3, 4.2 | crossref form for one assertion of `code-listings-package` |
| [Author metadata, body includes, brand shortcode](2026-12-05-latex-fix-metadata-includes-brand.md) | 4 | TeX 3.3; audit 3.2 | nothing |
| [Format variants and modifiers](2026-12-05-latex-fix-format-modifiers.md) | 2 | TeX 2.2 | nothing |
| [pdf-standard messages, image alt text, PDF/UA](2026-12-05-latex-fix-pdf-standard-accessibility.md) | 6 | TeX 3.6, D2 | nothing (a wording decision) |
| [Image options and SVG messages](2026-12-05-latex-fix-images-svg.md) | 3 | TeX 4.2, 3.8 | nothing (starts with a measurement on Quarto 1) |
| [Harness divergences and test gaps](2026-12-05-latex-audit-harness-and-test-gaps.md) | 0 | audit 3.5, 3.7 | nothing |

Order: the cross-reference plan first (it changes six golden snapshots and touches the most documents); the other seven are independent and can run in parallel branches; the book plan after the cross-reference plan. The follow-up plan is a list of decisions and can be read at any time.

## Owner of every expected-failure document

Paths are relative to `crates/quarto/tests/smoke-all/tex/`. The current tag names a TeX-epic plan or this audit's plan 3.6; retag in the commit that fixes the document. The machine-readable form is `claude-notes/research/2026-12-04-latex-test-audit/data/fix-plan-ownership.json`, checked by `python3 -I scripts/fix_plan_ownership.py` in that directory (it fails when a tagged document has no owner or two).

| Document | Owner | Tag now |
|---|---|---|
| `new/callout-crossref-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/hyperlinks-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/lang-babel-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/math-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/pdf-crossref-section-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 3.6 |
| `new/pdf-theorem-ref-number-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 3.6 |
| `new/ported/figure-div-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/subfigures-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/tables-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/theorems-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 3.6 |
| `new/toc-lists-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/2023/11/02/7262-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/2024/09/26/issue-10894-3-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/2025/03/31/383-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 3.6 |
| `q1/2026/02/04/issue-13992-figure-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/2026/02/04/issue-13992-listing-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-1-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-2-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-3-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-4.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-5.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-raw-table-env-1.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-raw-table-env-2.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 4.2 |
| `new/pdf-text-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-crossref-form.md) | plan 3.3 |
| `book/chapters-parts/index.qmd` | [book-projects](2026-12-05-latex-fix-book-projects.md) | plan 3.6 |
| `book/crossref-bib/index.qmd` | [book-projects](2026-12-05-latex-fix-book-projects.md) | plan 3.6 |
| `book/pdf-book/index.qmd` | [book-projects](2026-12-05-latex-fix-book-projects.md) | plan 3.6 |
| `new/fig-env-front-matter-latex-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `new/fig-pos-front-matter-latex-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `new/knitr-figure-latex-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `q1/2023/03/01/issue-4568-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `q1/2023/11/21/7655-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `q1/2023/12/19/7045.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `q1/2026/06/30/14575-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 3.6 |
| `q1/latex/table-captions-bottom-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-float-table-options.md) | plan 4.2 |
| `new/citation-margin-latex-xfail.qmd` | [margin-citations](2026-12-05-latex-fix-margin-citations.md) | plan 3.6 |
| `new/footnotes-latex-xfail.qmd` | [margin-citations](2026-12-05-latex-fix-margin-citations.md) | plan 4.4 |
| `new/pdf-citation-margin-latex-xfail.qmd` | [margin-citations](2026-12-05-latex-fix-margin-citations.md) | plan 3.6 |
| `q1/article-layout/tables/compute-table-margin.qmd` | [margin-citations](2026-12-05-latex-fix-margin-citations.md) | plan 4.4 |
| `new/code-blocks-latex.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 4.5 |
| `new/code-listings-package-latex-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 4.2 |
| `new/ported/highlight-vimdark-pdf.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 3.3 |
| `new/syntax-highlighting-none-key-latex-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 3.6 |
| `new/syntax-highlighting-none-latex-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 3.6 |
| `q1/2026/02/03/syntax-highlighting-none-code-annotations-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 4.5 |
| `q1/latex/syntax-highlighting/idiomatic.qmd` | [code-highlighting](2026-12-05-latex-fix-code-highlighting.md) | plan 3.3 |
| `new/brand/brand-latex-xfail.qmd` | [metadata-includes-brand](2026-12-05-latex-fix-metadata-includes-brand.md) | plan 3.6 |
| `new/includes-latex-xfail.qmd` | [metadata-includes-brand](2026-12-05-latex-fix-metadata-includes-brand.md) | plan 3.2 |
| `new/pdf-metadata-latex-xfail.qmd` | [metadata-includes-brand](2026-12-05-latex-fix-metadata-includes-brand.md) | plan 3.3 |
| `new/title-block-latex-xfail.qmd` | [metadata-includes-brand](2026-12-05-latex-fix-metadata-includes-brand.md) | plan 3.3 |
| `q1/2025/12/09/13775-beamer-variants.qmd` | [format-modifiers](2026-12-05-latex-fix-format-modifiers.md) | plan 2.2 |
| `q1/2025/12/09/13775-latex-variants.qmd` | [format-modifiers](2026-12-05-latex-fix-format-modifiers.md) | plan 2.2 |
| `q1/pdf-standard/caption-not-alt-ua-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-pdf-standard-accessibility.md) | plan 3.6 |
| `q1/pdf-standard/latex-ua1-filtered-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-pdf-standard-accessibility.md) | plan 3.6 |
| `q1/pdf-standard/latex-unsupported-warning-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-pdf-standard-accessibility.md) | plan 3.6 |
| `q1/pdf-standard/ua-image-alt-text-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-pdf-standard-accessibility.md) | plan 3.6 |
| `q1/pdf-standard/ua-math-with-alt-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-pdf-standard-accessibility.md) | plan 3.6 |
| `q1/pdf-standard/ua-missing-title-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-pdf-standard-accessibility.md) | D2 |
| `new/images-latex-xfail.qmd` | [images-svg](2026-12-05-latex-fix-images-svg.md) | plan 4.2 |
| `new/ported/svg-with-rsvg-with-pdf-xfail/index.qmd` | [images-svg](2026-12-05-latex-fix-images-svg.md) | plan 3.8 |
| `new/ported/svg-without-rsvg-no-pdf-xfail/index.qmd` | [images-svg](2026-12-05-latex-fix-images-svg.md) | plan 3.8 |

Counts by owner: book-projects 3, format-modifiers 2, pdf-standard 6, images-svg 3, code-highlighting 7, metadata-includes-brand 4, margin-citations 4, float-table-options 8, crossref-form 24. Total 61.

## Corrections found while reading the generated `.tex`

- `pdf-text-latex-xfail` is owned by the cross-reference plan, not the metadata plan: its author part of the tag is stale (the author line is present).
- `latex-float-4`, `latex-raw-table-env-1` and `-2` fail for a different cause from the reference form: q2 does not index the target (an image with an id inside a link; a raw `\begin{table}` with a label).
- `images-latex-xfail` has every option the tag names; the regex fails on a line that Pandoc wrapped. It may be a test bug.
- `new/code-blocks-latex.qmd`'s "codelisting float missing" part is stale.
- Decisions that need Gordon: the table-cell footnote form (Pandoc 3.13 against 3.10), the `--wrap` default for LaTeX, the unsupported-standard wording, veraPDF (D2), and the margin-citation design under citeproc (D42).
