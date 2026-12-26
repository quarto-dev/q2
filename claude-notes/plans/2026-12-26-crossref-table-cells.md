---
title: 'Resolve cross-references in table cells'
date: 2026-12-26
description: 'Cross-references in table cells and table captions resolve like the ones in paragraphs, with or without a bibliography.'
status: done
braid:
  strand: bd-8zoufm6u
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1786>

`resolve_block` in `crates/quarto-core/src/transforms/crossref_resolve.rs`
skipped `Block::Table`, so a reference such as `@sec-methods` in a cell stayed
a `Cite`. HTML showed the raw text. With a bibliography, citeproc then looked
the id up and wrote "(**sec-methods?**)" in every format.

Now the resolver walks a table's caption and every cell (head, intermediate
body heads, bodies, foot). `render_block` in `crossref_render.rs` skipped
tables too. It needs the same walk, or HTML output would keep unrendered
`CrossrefResolvedRef` nodes. Both use a small shared iterator,
`ast_walk::table_cells_mut`.

A labelled table's own caption is moved to the float before resolution, so a
missing target in it still warns once.

Two effects follow from the walk:

- A cell reference to a missing target now gives the "unresolved crossref"
  warning and placeholder, as in a paragraph. One research note quoted such an
  id in a table cell; it is now in a code span.
- A captioned figure block in a cell gets the same `quarto-figure` wrapper in
  HTML as a figure elsewhere. An image in a cell is not normally promoted to a
  figure, so this affects few documents.

## Work items

- [x] Integration tests that fail before the fix
- [x] Walk tables in `crossref_resolve.rs` and `crossref_render.rs`
- [x] Check HTML, LaTeX, EPUB and docx output with the `q2` binary
