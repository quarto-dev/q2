---
title: 'Lua: pandoc.utils.citeproc'
date: 2026-12-26
description: 'Filters that run inside q2 can call pandoc.utils.citeproc, and inline references accept a date written as one value.'
status: done
braid:
  strand: bd-yrs6wgs6
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1740>

`pandoc.utils.citeproc(doc)` was `nil` in the Lua API q2 gives filters, so a
filter that formats a reference stopped the render. It now runs q2's own
citeproc (`apply_citeproc_filter_with` in `crates/pampa/src/citeproc_filter.rs`)
and returns the document. `create_citeproc` sits beside `create_references` in
`crates/pampa/src/lua/references.rs`.

As in Pandoc 3.13:

- each `Cite` node is kept and holds its rendered text;
- the bibliography is appended in a `#refs` div, under a
  `reference-section-title` heading when the document sets one;
- a bibliography file that cannot be read raises a Lua error;
- an unknown citation key warns (Q-23-2).

One difference from Pandoc remains, shared with q2's own citeproc: a document
that declares neither `bibliography` nor `references` comes back unchanged,
where Pandoc warns about each key and prints `key?`.

The issue's example also needs `issued: 2020`. `extract_date` read only a
`date-parts` map, so the entry printed "n.d.". It now also reads a date written
as one value, in the EDTF subset Pandoc accepts: a year, year-month or full
date, a `start/end` range, and the `~` and `?` marks. Text that is not such a
date still gives an undated entry, as in Pandoc.

## Work items

- [x] Failing tests for the Lua function (`filter_tests.rs`) and for scalar
      dates (`citeproc_filter.rs`)
- [x] `parse_edtf_date`, used by `extract_date`
- [x] `create_citeproc`, registered in `constructors.rs`
- [x] Render the issue's example with the `q2` binary
