---
title: 'LaTeX audit follow-up: harness divergences and test gaps'
date: 2026-12-05
description: 'What plan 3.6 found that is not a product gap: differences between the q2 and Quarto 1 smoke harnesses, stale tags, and the weak or missing tests the rerun reviewers list. It owns no expected-failure tag.'
status: open  # written by plan 3.6 of the LaTeX test audit; nothing is changed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). Nothing here is a q2 product defect. It owns no `expect-fail` tag, so the ownership check does not list it.

## Harness divergences (q2 harness against Quarto 1's)

Found by audit plans 3.5 and 3.7. Each can make a document pass on one harness and fail on the other.

1. **Text-position boxes.** `ensurePdfTextPositions` in q2 (`crates/quarto-test/src/assertions/`, using `pdf_extract`) reports a whole text line as one box; Quarto 1 reports words. A "right of this word" check passes on Quarto 1 and cannot be written on q2. Measured on the margin-citation document: 103.2 pt right of the text line on Quarto 1 and about 22 pt on q2, so its `byMax` is 150. Decide whether q2 should split lines into words.
2. **A `/Rotate 90` page.** For a PDF made by `pdflscape` the two harnesses give opposite `leftOf` results (pdftotext shows the two paragraphs stacked). The audit dropped `pdf-landscape-page-latex` for this. A portable check needs the page rotation read explicitly.
3. **The Julia gate.** `required_engine_unavailable` in `crates/quarto-test/src/runner.rs` asks the default engine registry, which holds `markdown`, `knitr` and `jupyter`; Julia is a bundled extension engine, so a document with `requires: [julia]` is skipped on every machine. No document needs it today (audit plan 3.4 removed the one that did). Optional and unscheduled.
4. **A file-name-dependent message check.** `q1/pdf-standard/caption-not-alt-ua-xfail` passes Quarto 1's message check only under a file name of 18 characters or fewer. Cause undetermined (a wrapped TeX log line is suspected). Recorded in `q1/manifest.toml`; it affects how the q2 test is judged (see the [pdf-standard plan](2026-12-05-latex-fix-pdf-standard-accessibility.md)).
5. **`printsMessage` level.** Quarto 1 compares the level exactly (`tests/verify.ts`, `output.levelName === level`). The two SVG documents expect INFO for a message that the vendored filter emits as a warning; the [images plan](2026-12-05-latex-fix-images-svg.md) measures Quarto 1's level.
6. **Implicit no-warnings check.** The tier fails a document whose render warns. `latex-float-5` asserts an unresolved reference on purpose; the [cross-reference plan](2026-12-05-latex-fix-crossref-form.md) decides whether Quarto 1's default check is looser.

## Stale or inaccurate tags and strand text

- The reason of `new/pdf-text-latex-xfail.qmd` says `\author{}` is empty; the `.tex` and the PDF show the author (checked 2026-12-05). `bd-xq04dzru` and the reasons of `pdf-metadata-latex-xfail` and `title-block-latex-xfail` say the same; only the `pdfauthor` separator is wrong.
- `new/code-blocks-latex.qmd` says the codelisting float is missing; the float works (the document fails because Pandoc rejects `highlight-style: github`).
- `latex-float-5`'s tag names the `\hyperref` form but its assertions are about an unresolved reference.
- `bd-lpqbea8c` says a TeX book renders per page with the `Q-5-39` notice; it fails with `Q-5-33`.
- Every `expect-fail` reason that begins `plan 4.2`, `plan 4.4`, `plan 4.5`, `plan 3.3`, `plan 3.8`, `plan 2.2`, `plan 3.6` or `D2` names a TeX-epic plan or this audit's plan 3.6, not the fix plan that now owns the document. When a fix plan lands, retag in the same commit; the table in the [overview](2026-12-05-latex-fix-plans-overview.md) says which plan owns each document.
- The audit's coverage rating changed with the rerun (see below): the earlier "none" for `fig-pos`, theorems and `fig-align` is out of date.

## Test gaps from the rerun reviewers (recommendations, not written)

The four group reviewers reran on 2026-12-05 against the 221-document tier (Sonnet agents; their JSON is in `claude-notes/research/2026-12-04-latex-test-audit/data/group-*.json`). Coverage over 54 features: 19 strong, 27 adequate, 5 weak, 3 none (before: 5 strong, 19 adequate, 18 weak, 9 none over 51). The weak and none features:

| Feature | Rating | What is missing |
|---|---|---|
| Brand YAML for LaTeX | weak | Quarto 1 has no LaTeX-specific brand code; only the shortcode is testable (owned by the [metadata plan](2026-12-05-latex-fix-metadata-includes-brand.md)) |
| Fonts and PDF engines | weak | `xelatex` fonts (`fontspec`, `\setmainfont`), `lualatex`, tectonic |
| Book projects | weak | three fixtures, all expected failures, no passing control ([book plan](2026-12-05-latex-fix-book-projects.md)) |
| Longtable counter fix (DeepWiki 22) | none | stale: v1.11.9 no longer decrements the counter; check before writing a test |
| Table sidenote handling (DeepWiki 23) | none | pinned only by a `quarto-core` golden, nothing in `smoke-all` |
| `tbl-pos` and table float options | none | Quarto 1's `10001`, not ported ([float plan](2026-12-05-latex-fix-float-table-options.md)) |
| Custom float types and crossref option overrides | weak | no q2 document; Quarto 1's `8174` not ported |
| Unresolved cross-reference output | weak | assert `?@fig-nope` and no `\ref{fig-nope}` ([cross-reference plan](2026-12-05-latex-fix-crossref-form.md)) |

Tests that can pass with the feature broken (a false-pass risk), from the reviewers:

- `q1/crossrefs/float/latex/latex-listings-1`: its only assertion is `[Shaded]`, a character class that matches almost any `.tex`. `new/code-listings-package-latex` asserts only `\newfloat{codelisting}`, present for any captioned listing.
- `new/pdf-heading-shift-latex`: the unshifted PDF text reads `0.1 HSHIFTONE`, and `\b1\s+HSHIFTONE` matches its tail; no must-not catches the unshifted form. `issue-14982-level-two` is the strong test. No document covers the no-shift cases; Quarto 1's `2025/01/10/issue-11835-b` is not ported.
- `q1/article-layout/margin-citations/citation-margin-citeproc`: an empty must-match list; the PDF checks pass for an inline citation. The natbib and biblatex ports check `bibentry{}` and `fullcite{}` but not the margin placement, and `pdf: noErrors` ignores LaTeX warnings, so an undefined citation passes.
- `new/pdf-margin-position-*` use a hand-written `\marginnote`, so they do not exercise `citation-location` (they are the positive control for the margin-citation document).
- `q1/crossrefs/float/latex/latex-float-2` and `-3` assert only that a label exists; `issue-4568` has only a must-not; `10091` checks only the word `hfill`.
- `new/pdf-toc-lof-latex`: `Contents` also matches the document title.
- `pdf-standard`: the negated `printsMessage` checks pass vacuously; PDF/X, `lang=` and `tablesignature` have no test.
- `new/pdf-crossref-numbers-latex` passes although `Equation~\ref` is missing (the PDF numbers are right); that is intended, but the reviewer could not confirm it passes for the right reason.

Quarto 1 tests not ported: `7265` (solution environment), `10001` (`tbl-pos`), `10324` (subtable subcaption), `theorem-1` and `theorem-2`, `8174` (custom float), `code-annotation-false` and `code-annotations-none` (no `\circled`), `2025/01/10/issue-11835-b`. Also untested: `code-block-bg` with a color, cell stderr, warning and message options, `results: asis`, tectonic, Pandoc table `colspan` and `rowspan`, and `tablesignature`.

## Checklist

- [ ] Decide, per divergence above, whether the q2 harness changes (items 1, 2, 5, 6), the Quarto 1 side is the oddity (item 4), or nothing changes (item 3).
- [ ] Correct the stale tags and strand texts when the fix plan that owns each document lands (not before: a tag edit alone changes nothing).
- [ ] Write the recommended tests, in the order the owning fix plans need them. Each is a new smoke document first confirmed on Quarto 1 v1.11.9 (audit plan 3.5's procedure).
- [ ] When a harness change lands, rerun the tex tier and report the delta against the live baseline (221 documents, 149 pass, 61 expected-fail, 11 skipped, 0 failed on 2026-12-05).

## Acceptance

Each divergence has a decision recorded in this file; each recommended test is written, or recorded as deliberately not written.
