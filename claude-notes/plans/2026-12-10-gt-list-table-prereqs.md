---
title: "List-table prerequisites for gt: cell attrs, footer rows, table sections"
date: 2026-12-10
description: "q2 side of letting gt print its tables as list-tables: cell attributes, a footer-rows attribute, and the HTML writers' handling of intermediate heads and section attrs."
status: in-progress
---

Epic: `bd-uwzmh53d`. The gt side of the work is planned on gt's
`feature/quarto2-list-tables` branch
(`claude-notes/plans/2026-12-10-quarto2-list-tables.md` in the gt repo).

## Overview

gt will print tables as list-tables instead of raw HTML, because q2's
native pipeline has no HTML-table reader. A hand-written gt-shaped
list-table (title row, spanners, stub, group row, source note) showed
three gaps:

1. **Cell attributes were dropped** (`bd-ujmhufrf`). `extract_cell_attrs`
   read only `colspan`/`rowspan`/`align` from the cell's leading empty
   span. Now the span's id, classes and other kvs go on `Cell.attr`,
   with the source sidecar filtered in step, as pandoc-ext/list-table
   does. The qmd writer writes them back in the same span, and a cell
   attr makes the writer choose a list-table over a pipe table.
2. **No foot rows** (`bd-j3azqw1a`). New `footer-rows="N"` (default 0;
   a q2 extension) moves the last N rows into `TableFoot`. Too large a
   count means no foot, like `header-rows`. The qmd writer emits it, and
   a table with a foot is never written as a pipe table, which had lost
   the foot.
3. **HTML writer sections** (`bd-v0ad7g2v`). `TableBody.head` rows were
   never written. They now open their `<tbody>` with `<th>` cells and no
   stripe class (as Pandoc and Q1 do), outside the odd/even cycle. The
   head, body and foot attrs go on `<thead>`/`<tbody>`/`<tfoot>`. The
   preview's `Table.tsx` already wrote intermediate heads (with
   `class="header"`) and body attrs; it now matches the writer (no
   class) and writes head/foot attrs.

End to end (`q2 render`): cell classes and styles reach `<th>`/`<td>`.
In Typst, the vendored CSS-property filter turns them into
`table.cell(fill: …)` / `#set text(fill: …)`, and `footer-rows` becomes
`table.footer(…)`.

## Work items

- [x] Reader: cell attrs on `Cell.attr` (+ sidecar); tests in
      `tests/integration/test_list_table_cell_attrs.rs`.
- [x] Reader: `footer-rows`; tests in
      `tests/integration/test_list_table_footer_rows.rs`.
- [x] qmd writer: cell attrs, `footer-rows`, pipe-table fallback.
- [x] HTML writer: intermediate heads, section attrs; unit tests in
      `writers/html.rs`.
- [x] Preview `Table.tsx` parity + integration test.
- [x] Docs: `docs/guides/authoring/tables.qmd` (`footer-rows`,
      `header-cols`, cell attributes).

## Not done here (noted)

- The qmd writer still flattens a body's intermediate head rows into
  ordinary rows, since list-tables have no syntax for them. That is
  `bd-qvn49405` (Q2-4).
- The preview's `Table.tsx` ignores `rowhead_columns` (`header-cols`),
  so row-head cells are `<td>` in the preview and `<th>` in render. This
  predates this change.
- Foot rows get a bare `<tr>`. Q1's `quarto-post/html.lua` adds
  odd/even to foot rows too. Left as is (bd-12fpz chose this).
