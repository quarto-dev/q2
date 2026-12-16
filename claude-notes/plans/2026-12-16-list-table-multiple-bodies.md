---
title: "List-tables: multiple table bodies"
date: 2026-12-16
description: "Read and write list-tables with several table bodies, each with its own attributes, row-head columns and intermediate head rows: pandoc-ext/list-table's syntax (and Quarto 1's), plus the parts it drops."
status: in-progress
---

Strand: `bd-qvn49405` (Q2-4 of the gt epic `bd-uwzmh53d`). Issue:
[#1334](https://github.com/quarto-dev/q2/issues/1334). Folds in
`bd-ao03uwvm` (the pipe-table check ignores body head rows). Needed
before gt's Phase 2 (gt repo, branch `feature/quarto2-list-tables`,
`claude-notes/plans/2026-12-10-quarto2-list-tables.md`); target release
q2 v2.0.54.

## Overview

A Pandoc `Table` has a list of `TableBody` values. Each has its own
attributes, its own count of row-head columns, and its own *intermediate
head* rows (`TableBody.head`, header rows inside that body). HTML writes a
body as a `<tbody>`. q2's list-table reader builds exactly one body, so a
list-table can't express any of this.

Two needs meet here:

- **#1334** (EwoutH) asks for the syntax of pandoc-ext/list-table, which
  Quarto 1 bundles as `modules/listtable.lua`: a row that *is* a table
  starts a new body. q2 rejects it today with Q-2-35.
- **gt** writes row groups. In gt's HTML each group is a run of rows
  under a full-width group-heading row (`<th colspan scope="colgroup">`),
  and gt styles the body (`<tbody class="gt_table_body">` draws the rule
  above the footnotes). The faithful model is one `TableBody` per group,
  with the heading as the body's intermediate head and gt's classes on
  the body.

So #1334 and Q2-4 are the same workstream. pandoc-ext's syntax covers
body attributes, but it has no way to write intermediate heads, which
gt needs. The design below adopts pandoc-ext's syntax and behaviour, and
extends it only where pandoc-ext silently drops what the author wrote.

The rest of the pipeline already handles several bodies:
- the HTML writer writes each body's attributes and intermediate head
  rows (#1597);
- the preview renderer does the same (`Table.tsx`);
- Pandoc covers Typst, LaTeX and docx.

The work is the reader, the qmd writer, and docs.

## What pandoc-ext/list-table (and Quarto 1) do

From `list-table.lua` (pandoc-ext/list-table @ `5f6d1a8`, 2024-05-05).
Quarto 1's `modules/listtable.lua` has the same body logic.

1. A row item whose single block is a `Table` starts a new body. That
   table is either a nested `.list-table-body` or `.list-table` div
   (converted first, because Pandoc filters run bottom-up) or a pipe or
   grid table. Its rows go into the new body, and its attributes become
   the body's attributes.
2. `.list-table-body` is `.list-table` with `header-rows` defaulting to
   0. Outside a list-table it is converted into a table of its own.
3. Rows that come **after** a nested table stay in **that** body. They
   do not start a new anonymous body.
4. The table's `header-rows` are taken from the front of the first body,
   which holds the rows before the first nested table. A body left empty
   is dropped.
5. The nested table's **head rows are dropped silently**. Only its body
   rows are used, so `header-rows="1"` on a nested `.list-table` loses
   that row.
6. `header-cols` applies to the **first body only**. The source says
   `-- XXX this should be a body property`.
7. A nested table must not have a caption (error) or several bodies
   (error). Its `aligns`/`widths` are ignored. A row-attribute span
   before a nested table is accepted and then ignored.

## Proposed design

### Reading

Desugaring runs top-down in q2 (`desugar_div`): the outer `.list-table`
div is seen before anything inside it. So the outer transform converts
its nested `.list-table-body`/`.list-table` divs itself, with the same
code, rather than relying on bottom-up order. Pipe and grid tables are
already `Table` blocks by then.

- **R1. A table row starts a body.** A row item consisting of one
  `Table` block, or one Div with class `list-table-body` or
  `list-table`, starts a new body (pandoc-ext 1). The body's attributes
  are the nested table's attributes. Only the `list-table`/
  `list-table-body` class and the list-table keys (`header-rows`,
  `header-cols`, `footer-rows`, `aligns`, `widths`) are removed. The
  body's `source_info` and `attr_source` come from the nested block.
- **R2. Rows after a body join it** (pandoc-ext 3). See question Q1.
- **R3. Head and empty bodies** as in pandoc-ext 4: `header-rows` comes
  off the front of the rows before the first nested table, and a body
  left empty is dropped. As today, a count larger than the rows there
  means no head.
- **R4. `footer-rows` (q2's own)** comes off the end of the **last**
  body.
- **R5. Intermediate heads (extension of pandoc-ext 5).** The nested
  table's head rows become the body's intermediate head
  (`TableBody.head`), instead of being dropped. For a nested
  `.list-table-body` that means its `header-rows` (default 0). For a
  pipe or grid table it is its header row; q2's reader, like Pandoc's,
  already drops an all-empty pipe header, as in pandoc-ext's README
  example. See questions Q2 and Q3.
- **R6. Row-head columns per body (fixes pandoc-ext 6).** Every body's
  `rowhead_columns` is the outer `header-cols`, unless the nested table
  sets its own. See question Q4.
- **R7. Errors.** These keep Q-2-35, with a new reason and a location
  inside the nested table:
  - a nested table with a caption;
  - a nested table with several bodies (only possible from a nested
    multi-body `.list-table`);
  - a nested table with a foot (`footer-rows`).

  These are warnings and are otherwise ignored:
  - `aligns` or `widths` on a nested table (columns belong to the
    table);
  - a row-attribute span before a nested table (a new warning code: "put the
    attributes on the `.list-table-body` div"). See question Q6.
- **R8. Standalone `.list-table-body`** (pandoc-ext 2) is read as a
  list-table whose `header-rows` defaults to 0. See question Q5.

Example: gt's row groups.

```markdown
::: {.list-table header-rows="1" header-cols="1" aligns="l,r,r"}
- - Model
  - year
  - hp
- ::: {.list-table-body .gt_table_body header-rows="1"}
  - - []{.gt_group_heading colspan="3"} United States
  - - GT
    - 2017
    - 647
  - - Viper
    - 2017
    - 645
  :::
- ::: {.list-table-body header-rows="1"}
  - - []{.gt_group_heading colspan="3"} Italy
  - - 458 Speciale
    - 2015
    - 597
  :::
:::
```

This gives one `<thead>` and then two `<tbody>` elements. Each opens
with its heading row, written with `<th>` cells by the HTML writer
(intermediate head, #1597), and its rows get `<th>` stub cells (R6).

### Writing (qmd)

- **W1. When.** A table needs the multi-body form when any of these
  holds:
  - it has more than one body;
  - a body has attributes;
  - a body has intermediate head rows;
  - a body's `rowhead_columns` differ from the first body's.

  Otherwise the output is unchanged. In particular, a one-body table
  stays byte-identical, so existing round-trip snapshots don't move.
- **W2. How.** Write the head rows as outer rows, as today. Then write
  each body as a row holding a `.list-table-body` div. The div carries
  the body's attributes, `header-rows` when the body has an intermediate
  head, and `header-cols` when it differs from the outer value. Then
  write the foot rows as outer rows with `footer-rows`; under R2 they
  join the last body and R4 moves them back out. A first body with no
  attributes, no head and the default `header-cols` can be written as
  plain outer rows, as today.
- **W3. Pipe format.** `table_can_use_pipe_format` returns false for
  any table that needs W1. It also checks `TableBody.head` cells, which
  fixes `bd-ao03uwvm`.
- **W4. Round trip.** For any table the reader can produce,
  `read(write(T)) == T`. This holds for the examples here, the #1334
  repro and pandoc-ext's README example.

### Out of scope

- Attributes on `TableHead` and `TableFoot`. Neither pandoc-ext nor gt
  needs them; gt's `<thead>` and `<tfoot>` carry no classes. If they are
  needed later, a `.list-table-head`/`.list-table-foot` row (by analogy
  with R1) would fit.
- Quarto 1's other changes in `modules/listtable.lua` (the class matched
  anywhere, not just first; a caption *after* the list). These are
  unrelated to bodies; they'd be a separate strand if wanted.

## Decisions

Settled 2026-12-16: all six as recommended. For any further decision the
guide is "match Quarto 1 and pandoc-ext whenever possible".

- **Q1. Rows after a nested body.** Should they join that body (pandoc-ext,
  Quarto 1), or start a new anonymous body (arguably more intuitive)?
  *Recommend joining.* Documents written for Quarto 1 then render the
  same, and the writer (W2) works either way.
- **Q2. Intermediate heads from `header-rows` on a nested body (R5).**
  This is new behaviour: pandoc-ext drops those rows. It's what gt needs,
  and no existing document can depend on rows that vanish. *Recommend
  yes.*
- **Q3. A nested pipe table's non-empty header row.** Quarto 1 drops it;
  under R5 it would become the body's intermediate head. That changes
  how such Quarto 1 documents render: a row that was silently lost now
  shows. *Recommend yes* (data loss is the bug), with a line in the
  docs.
- **Q4. `header-cols` for every body (R6).** Quarto 1 applies it to the
  first body only, so later bodies' first columns are `<td>`. Applying
  it everywhere changes such documents, but pandoc-ext's own source calls
  the current behaviour a bug, and gt needs the stub in every group.
  *Recommend applying it to every body.*
- **Q5. Standalone `.list-table-body` (R8).** It's cheap compatibility
  with Quarto 1. *Recommend supporting it.*
- **Q6. Row-attribute span before a nested table.** pandoc-ext ignores
  it silently. *Recommend a warning*, since a span there has nowhere to
  go. Merging it into the body's attributes is the alternative.

## Work items

- [x] Settle Q1–Q6 (review, 2026-12-16).
- [x] Reader: validation accepts table rows (`validate_list_table_div`,
      recursive for nested divs); `build_list_table` builds bodies per
      R1–R6; Q-2-35 per R7 (caption, body in a body, foot), new Q-2-65
      (catalog entry and `docs/errors/markdown/Q-2-65.qmd`) for the
      ignored options; standalone `.list-table-body` per R8. Q-2-61 now
      also searches nested bodies and rows with a row-attribute span.
- [x] qmd writer: W1–W3 (`write_list_table`, `write_list_table_body`,
      `body_needs_nested_form`, `table_can_use_pipe_format`); fixes
      `bd-ao03uwvm` (a body with head rows never takes the pipe form).
- [x] Tests:
  - [x] `crates/pampa/tests/integration/test_list_table_bodies.rs`, one
        test per rule rather than separate reader unit tests (the
        \#1334 repro, pandoc-ext's README example, the gt example
        above, the error and warning cases, HTML output);
  - [x] qmd round trip (structure compared without source locations);
  - [x] `crates/quarto/tests/smoke-all/markdown/list-table-multiple-bodies.qmd`,
        rendered to HTML and Typst.
- [x] Check the other `bodies` consumers on multi-body input:
      `writers/incremental.rs`, `writers/qmd_prepass.rs` and the preview
      renderer (`Table.tsx`) already walk `TableBody.head` and body
      attributes; no change needed.
- [x] Docs: a "Multiple bodies" section in
      `docs/guides/authoring/tables.qmd`, with the Quarto 1 differences
      (Q3, Q4).
- [ ] PR closing #1334; release in q2 v2.0.54; then gt Phase 2.
