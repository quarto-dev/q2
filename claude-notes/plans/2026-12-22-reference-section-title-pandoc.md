---
title: 'reference-section-title heads the bibliography in Pandoc-writer formats (bd-p684d8lu)'
date: 2026-12-22
description: 'Without a refs div, docx and the other formats Pandoc writes dropped the heading that reference-section-title asks for.'
status: done
braid:
  strand: bd-p684d8lu
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1674>

## Overview

**Before.** Only the HTML appendix (`crates/quarto-core/src/transforms/appendix.rs`) read `reference-section-title`. Commit `8bd346a5a` (the #1314 fix) made formats written by Pandoc skip that code, so a docx without a `#refs` div got its bibliography with no heading.

**After.** When Q2's citeproc appends the `#refs` div itself, it puts a heading with that title before it. The heading matches the one Pandoc's citeproc writes (checked with Pandoc 3.13): level 1, id `bibliography`, class `unnumbered`, inline markup kept.

No heading is added when:

- the format is HTML or revealjs, which Q2 writes itself (the HTML appendix writes its own heading)
- the author placed a `#refs` div
- `suppress-bibliography` is set, or nothing is cited
- the title is blank, which the HTML appendix also treats as unset (Pandoc writes an empty heading here)

The change is in `apply_citeproc_filter_with` (`crates/pampa/src/citeproc_filter.rs`), so it also covers books merged into a single file, which call the same filter.

## Work items

- [x] Failing tests: unit tests in `citeproc_filter.rs`, and docx renders in `crates/quarto-core/tests/integration/docx_reference_section_title.rs`
- [x] Add `reference_section_heading` and call it before `insert_bibliography`
- [x] Render the issue's document to docx, LaTeX, Typst, and HTML, and a docx book, and inspect the output
