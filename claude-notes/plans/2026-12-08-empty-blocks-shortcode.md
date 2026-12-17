---
title: "Empty Blocks from a block shortcode"
date: 2026-12-08
status: done
description: "A block-context shortcode that returns an empty result removes its paragraph (GH 1453)."
---

Strand: bd-dvn0ol9k. Issue: https://github.com/quarto-dev/q2/issues/1453

## Overview

Currently an empty Lua `pandoc.Blocks({})` result is classified as empty
Inlines (`classify_table_result` in `crates/pampa/src/lua/shortcode.rs`), so
`resolve_blocks` in `crates/quarto-core/src/transforms/shortcode_resolve.rs`
leaves an empty paragraph. The splice branch also stepped `i += n.max(1)`,
skipping the block after a zero-block splice.

Now `resolve_blocks` removes the paragraph for an empty Inlines result in
block context, and the splice step advances by exactly `n`.

## Work items

- [x] Failing test: empty `Blocks({})` shortcode, two in a row, then a paragraph
- [x] Remove the paragraph on empty result; fix the step
- [x] Run checks
