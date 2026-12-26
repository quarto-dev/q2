---
title: 'Pipe table cell-count mismatch is an error'
date: 2026-12-26
description: 'A pipe table whose header and delimiter rows have different numbers of cells now reports Q-2-68 at the header row, instead of silently becoming a paragraph.'
status: done
braid:
  strand: bd-vk63h0ar
---

Issue: <https://github.com/quarto-dev/q2/issues/1464>

## Overview

**Before:** the scanner starts a pipe table only when the header and delimiter
rows have the same number of cells (`pipe_table_header_ahead` in `scanner.c`).
Otherwise the block is an ordinary paragraph, with no diagnostic. If a caption
follows, the only diagnostic is Q-2-54 (definition lists) on the caption, which
points away from the problem.

**After:** the reader reports Q-2-68, an error, at the header row, with both
counts, with or without a caption. The caption no longer gets a warning.

## Design

- `check_pipe_table_cell_counts` in
  `crates/pampa/src/pandoc/treesitter_utils/pipe_table.rs` runs on each
  `pandoc_paragraph` node. It looks at the first two lines only and counts
  header cells the way the scanner does, so a `|` in a code span counts too.
- `postprocess.rs` skips the caption warning when the block before the caption
  was reported.

Out of scope: body rows with extra cells, pipe lines in the middle of a
paragraph, and a plain `---` under a line that contains a `|`.

## Work items

- [x] Tests in `test_pipe_table_cell_count.rs`, seen failing first
- [x] Detection and error; caption warning suppressed
- [x] Catalog entry, error page, sidebar entry, guide pages
- [x] Fix the one note in `claude-notes/` that had such a table (it rendered as text)
- [x] End-to-end check with `q2 render`
