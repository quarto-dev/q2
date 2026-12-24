---
title: "Echoed code of a labelled cell stays outside its figure"
date: 2026-12-22
description: "Split a labelled engine cell so only its display output becomes the float (GH 1664)"
status: done
---

Strand: bd-m1qti8rr. Issue: <https://github.com/quarto-dev/q2/issues/1664>.

## Overview

**Before:** a cell with `label: fig-x` became a `FloatRefTarget` around the whole
`.cell`, so the echoed code was part of the figure. In Typst the code was
centered and could not break across pages.

**After:** the cell stays outermost and holds the code, followed by a float with
only the `.cell-output-display` blocks and the caption. This is what Quarto 1's
`parse_float_div` does (`parsefiguredivs.lua`). It applies to every float kind
except listings, for every output format.

`split_engine_cell` in `crates/quarto-core/src/transforms/float_ref_target.rs`
does the split before the transform recurses, so the existing float conversion
handles the inner Div unchanged.

Not split, on purpose:

- cells with `layout`, `layout-ncol` or `layout-nrow` (the layout transform takes
  those apart);
- cells without display output, such as `eval: false`;
- a cell the author wrapped in `::: {#fig-x}` by hand. Quarto 1 keeps the code in
  the figure there. The wrapper Div made from `label:` has no `attr_source`,
  which is how the two are told apart.

One consequence in Typst: a labelled cell inside `::: {.column-margin}` is now a
`#figure` in a `#note`, no longer a `#notefigure`, because the vendored
`columns.lua` only looks for a float among the margin Div's direct children. The
note starts at its anchor line; `#notefigure` ended there and could run off the
top of the page. From reading the filters, Quarto 1 nests the two the same way.

## Work items

- [x] Unit tests for the split and for the cells left whole
- [x] `split_engine_cell`, `coalesce_code_blocks`
- [x] Dashboard: accept a float inside the cell (`wrap_floats_as_outputs`)
- [x] Smoke test over HTML and Typst (`float-cap-attr/cell-code-outside-float.qmd`)
- [x] Render the issue's documents with knitr
- [x] CI repair: preview-neutral selectors in the smoke test; `warning: false` in
  `margin-table-great-tables-shift.qmd`, whose new upstream `FutureWarning` made
  the two margin notes too tall for the page
