---
title: 'BibTeX journal names keep their capitals (bd-ztqgoe5n)'
date: 2026-12-25
description: 'The BibTeX reader no longer converts journal names to sentence case.'
status: done
braid:
  strand: bd-ztqgoe5n
---

Issue: <https://github.com/quarto-dev/q2/issues/1759>

## Overview

`biblatex_entry_to_reference` (`crates/pampa/src/citeproc_filter.rs`) builds the
CSL container title from `journaltitle`, `journal` or `booktitle`.

- **Before:** all three, and `shortjournal`, were converted to sentence case
  for English entries. "Transportation Research Part A" became "Transportation
  research part a", and the style's title case could not restore the "A".
- **After:** `journaltitle`, `journal` and `shortjournal` keep their case.
  Braced text still becomes a `nocase` span. `booktitle` is still converted.

This matches pandoc 3.13, for both its `biblatex` and `bibtex` readers.

## Work items

- [x] Failing tests: article, `@misc`, `shortjournal`, and unchanged `booktitle`
- [x] Read journal names without the sentence-case conversion
- [x] Render the issue's example with `q2 render`
