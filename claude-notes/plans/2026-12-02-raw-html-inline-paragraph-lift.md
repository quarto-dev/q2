---
title: 'pampa: lifted paragraph of explicit raw HTML inlines keeps its markdown spelling (bd-vgbx67th)'
date: 2026-12-02
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1455 (d2b52effd): treesitter_utils/paragraph.rs, test_html_block_lift.rs
description: 'A paragraph made only of block-level raw HTML inlines was lifted to a RawBlock that copied the source, backticks and raw attribute included.'
braid:
  strand: bd-vgbx67th
---

Strand: bd-vgbx67th. Issue: <https://github.com/quarto-dev/q2/issues/1428>.

## Overview

`process_paragraph` (`crates/pampa/src/pandoc/treesitter_utils/paragraph.rs`)
lifts a paragraph that opens with block-level raw HTML into a `RawBlock`. When
the paragraph holds nothing but raw tags, and for raw-text elements such as
`<pre>`, the block's text comes from `verbatim_text`, which copies the source
bytes. For naked HTML that is the tag itself. For an explicit raw inline it is
the markdown spelling, so `` `<hr />`{=html} `` reached the HTML output with
its backticks and `{=html}` attribute.

New behaviour: `verbatim_text` emits the raw content of a `{=html}` code span
in place of its source, through a new `raw_code_span_content` helper in
`code_span_helpers.rs` that reuses the code span's own text extraction. The
line structure and adjacency of the source are kept, so
`` `<ol>`{=html}`</ol>`{=html} `` becomes `<ol></ol>`.

## Work items

- [x] Reader tests in `crates/pampa/tests/integration/test_html_block_lift.rs` that fail before the fix
- [x] Substitute raw content for explicit raw HTML code spans in `verbatim_text`
- [x] pampa tests, clippy, Windows cross clippy, xtask lint, notes render
