---
title: 'Code blocks on a list marker line no longer hide the next cell'
date: 2026-12-23
description: 'The unit scanner recognizes a fence opened on a list marker line, so its closing fence is not read as an opener (GH #1704).'
status: done
---

Strand: bd-yyo3rbhc. Issue: <https://github.com/quarto-dev/q2/issues/1704>.

## Overview

`scan_units` (`crates/quarto-core/src/engine/units.rs`) finds fences with
`FENCE_OPENER_LINE` (`engine/patterns.rs`), which allowed blockquote markers and
spaces before the backticks, but no list marker. The qmd writer keeps a code
block that starts a list item on the marker's line, so the scanner missed its
opening fence and read its closing fence as an opener. Everything up to the next
closing fence, usually that of the next cell, became literal text: the cell and
the inline spans before it were not units.

Now the opener accepts bullet, ordered and `(@)` markers, nested or mixed with
blockquote prefixes. Such a fence is literal, whatever its info string: it
yields no unit, as before, and hides nothing after its own closing fence.

A braced cell on a marker line stays without a unit on purpose. knitr's
`chunk.begin` pattern (checked with knitr 1.52) does not match there, so an id
line inserted by `insert_unit_ids` would show up in the block's text. The Jupyter
engine only runs cells that start at column 0.

## Work items

- [x] Failing unit test over marker, nesting and info-string combinations
- [x] Fixtures `fence_on_list_marker` and `cell_on_list_marker`
- [x] Opener pattern, closer pattern for list items, scanner
- [x] Render the issue's document with a real Python kernel
