---
title: 'MathML aligned columns are centered in Chrome (bd-ksrepmg2)'
date: 2026-12-25
description: 'The MathML writer puts column alignment on each cell as a CSS style, which browsers follow, instead of the non-Core columnalign attribute.'
status: done
braid:
  strand: bd-ksrepmg2
---

Issue: <https://github.com/quarto-dev/q2/issues/1746>

## Overview

`Writer::matrix` in `crates/quarto-math/src/mathml.rs` wrote the alignment of
`aligned`, `cases` and `rcases` as `columnalign` on the `mtable`. That
attribute isn't in MathML Core, and Chrome ignores it, so every cell was
centered. The writer now puts the alignment on each `mtd` as a `text-align`
style, and no longer writes `columnalign`.

Left columns use `text-align: left`. Right columns can't use plain
`text-align: right`, which is what the issue suggests and Pandoc writes:
Chrome lays out a cell's content as a block, so `right` leaves it at the left
edge (measured in Chrome 159). They use `text-align: right; justify-items: end`
instead: Chrome 159 follows `justify-items`, and Firefox 162 and WebKit (macOS
27.2) follow `text-align`. `text-align: -webkit-right` also works in Chrome and
Firefox, but WebKit then spreads the row's symbols across the page.

A Chrome too old to apply `justify-items` to blocks shows right columns
left-aligned.

Matrices and `gathered` have no alignment and keep plain `mtd` cells, which
browsers center.

## Work items

- [x] Update the assertions in `tests/integration/mathml.rs`, including a row
      with a padding cell and a matrix nested in `aligned`; watch them fail
- [x] Write the alignment on each cell
- [x] Update the snapshots and check that only the alignment changed
- [x] Render the issue's example with `q2` and check the
      layout in Chrome, Firefox and WebKit
