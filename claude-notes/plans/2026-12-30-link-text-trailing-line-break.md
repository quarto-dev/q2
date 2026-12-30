---
title: 'Line break before the closing bracket of a link, image or span'
date: 2026-12-30
description: 'Lets the text of a link, image or span end with a line break before its closing bracket, as Pandoc does, using the same soft-break rule as other inline content.'
status: done
braid:
  strand: bd-3o55cyjq
  priority: P2
  labels: [tree-sitter]
---

Issue: <https://github.com/quarto-dev/q2/issues/1836>

## Overview

**Before.** A link or image whose closing bracket starts a new line was a
parse error on the `]`:

```markdown
![A long caption
](image.png)
```

`_inlines` in `grammar.js` allows a `_soft_line_break` only between two
lines, and the closing tokens of `pandoc_span`, `pandoc_image` and `target`
allow only spaces and tabs before the `]`.

**After.** The three constructs parse, and the trailing break is dropped from
the content, which is what Pandoc does. A hard break before the `]` stays a
`LineBreak`, also as in Pandoc.

**Approach.** A maintainer comment on the issue asks for the behaviour of the
inline context used inside emphasis, so that `> ` markers work. The new rule
`_bracketed_inlines` is `_inlines` plus an optional trailing
`_soft_line_break`, the token that already consumes block-quote and list
continuation markers. Adding a line break to the closing token's regex would
not have handled those markers. The break ends up inside the `content` node,
and `process_content_node` in `span_link_helpers.rs` removes it.

Inline notes and editorial marks have the same limitation. They are out of
scope here and tracked in bd-c0mqlslk.

## Work items

- [x] Failing tests: `test_bracket_trailing_line_break.rs`, corpus `link.txt`
- [x] Grammar rule, regenerated parser
- [x] Drop the trailing break in pampa
- [x] Regenerate the error table (`build_error_table.ts`)
- [x] Verify
