---
title: 'LaTeX fix plans: plans'
date: 2026-12-06
description: 'The individual plans of the LaTeX fix plans, by block, with their dependencies.'
status: draft
---

The plans of the [LaTeX fix plans](../2026-12-05-latex-fix-plans-overview.md). The overview holds the decisions, the owner of every expected-failure document, and the shared gate; each plan below holds its own checklist (tests first), scope, details, and acceptance. Every dependency is a whole completed plan. These plans are the original ten fix plans cut finer on 2026-12-06 so that a dependency runs from the end of one plan to the beginning of another: the cross-reference plan became [1.1](01.1-xref-classifier-arms.md), [1.2](01.2-xref-latex-ref-form.md), and [1.3](01.3-xref-join-and-close.md); the float plan became 2.1 to 2.4; the margin plan became [3.1](03.1-margin-citeproc.md), [3.2](03.2-margin-table.md), and part of [5.1](05.1-harness-and-test-only-fixes.md); the book plan became [4.1](04.1-book-latex-pdf-render.md) and [4.2](04.2-book-chapter-references.md); the harness and images plans merged into 5.1, and the harness's later work is the closeout [5.2](05.2-closeout.md).

Plans that share hot files, in the order they should land: 1.1, 2.2, and 2.4 edit `crates/quarto-core/src/transforms/float_ref_target.rs` (run 1.1 first, then 2.2, then 2.4). 1.2, 3.4, and 3.6 edit `resources/pandoc-filters/README.md`, and 1.2 and 3.6 edit `quarto2-shim.lua` (run 1.2 first). 2.1 and 3.3 edit `crates/quarto-core/src/pandoc_filters/tex_params.rs` (either order, rebase the second). 1.2 and 3.3 regenerate three of the same golden snapshots (1.2 first). 3.5 touches many readers of the format string: land it early. 3.4 and 3.5 both edit `crates/quarto-core/src/pandoc_target/tex.rs` (the include fold and the format-name fold; either order). Many plans edit `manifest.toml` `expect-fail` entries under `crates/quarto/tests/smoke-all/tex/`; those conflicts are textual. 3.1 changes `pampa`, which the WASM build and many crates depend on. 4.1 edits `Q-5-33` docs and `docs/guides/formats/pdf/differences-from-quarto-1.qmd`, which 3.1 also edits, and 3.1 and 4.1 both touch `crates/quarto-error-catalog/error_catalog.json`.

## Block 1: Cross-reference form

| Plan | Title | Depends on |
|---|---|---|
| [1.1](01.1-xref-classifier-arms.md) | Classifier arms and shared float helper | nothing. |
| [1.2](01.2-xref-latex-ref-form.md) | LaTeX cross-reference form in the Lua shim | nothing. |
| [1.3](01.3-xref-join-and-close.md) | Join the cross-reference halves and close `bd-7sv0izmz` | [1.1](01.1-xref-classifier-arms.md), [1.2](01.2-xref-latex-ref-form.md). |

## Block 2: Float and table options

| Plan | Title | Depends on |
|---|---|---|
| [2.1](02.1-float-params-blob.md) | Document-level `fig-pos` and `fig-env` in the filter params | nothing. |
| [2.2](02.2-float-caption-and-subfloat.md) | Subfloat options and the caption read in `convert_div` | [1.1](01.1-xref-classifier-arms.md). |
| [2.3](02.3-longtable-column-widths.md) | Longtable column widths for a kable table | nothing. |
| [2.4](02.4-kable-raw-latex-fixups.md) | Kable raw LaTeX fixups | [1.1](01.1-xref-classifier-arms.md), [1.2](01.2-xref-latex-ref-form.md). |

## Block 3: Independent defect families

| Plan | Title | Depends on |
|---|---|---|
| [3.1](03.1-margin-citeproc.md) | Margin citations under q2's citeproc | nothing. |
| [3.2](03.2-margin-table.md) | Margin table as `margintable` | [1.2](01.2-xref-latex-ref-form.md). |
| [3.3](03.3-code-highlighting.md) | Syntax highlighting and code listings | nothing. |
| [3.4](03.4-metadata-includes.md) | Author metadata and body includes | nothing. |
| [3.5](03.5-format-modifiers.md) | Format variants and modifiers | nothing. |
| [3.6](03.6-pdf-standard-accessibility.md) | pdf-standard messages, image alt text, and PDF/UA | nothing. |

## Block 4: Book projects

| Plan | Title | Depends on |
|---|---|---|
| [4.1](04.1-book-latex-pdf-render.md) | Render a book through LaTeX and PDF | nothing. |
| [4.2](04.2-book-chapter-references.md) | Book chapter references and closing `bd-lpqbea8c` | [1.2](01.2-xref-latex-ref-form.md), [4.1](04.1-book-latex-pdf-render.md). |

## Block 5: Harness, test-only fixes, and closeout

| Plan | Title | Depends on |
|---|---|---|
| [5.1](05.1-harness-and-test-only-fixes.md) | Harness and test-only fixes | nothing. |
| [5.2](05.2-closeout.md) | Closeout | all plans. |

## Block 6: Strands left after the closeout

Added 2026-12-06 after [5.2](05.2-closeout.md) landed. Neither plan depends on 5.2 (a plan that depended on a `depends-on: all` closeout would be a cycle), and the two touch different files, so they run in parallel. Each is **discovered from** 5.2 instead: the closeout found the gap, recorded it as a strand, and a plan then closed it. That is an informational edge, recorded in each plan's "Discovered from" section and in the table below; `epic.toml` does not read it. Neither plan depends on the other, so 6.2 is discovered from 5.2, not from 6.1.

| Plan | Title | Depends on | Discovered from |
|---|---|---|---|
| [6.1](06.1-language-filter-params.md) | Language terms as top-level filter params (`bd-tmedsrt6`, `bd-dttay6dq`) | nothing. | [5.2](05.2-closeout.md) |
| [6.2](06.2-jupyter-cell-float-options.md) | Jupyter cell float options (`bd-5xu1nkxf`) | nothing. | [5.2](05.2-closeout.md) |
