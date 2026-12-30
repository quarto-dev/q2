---
title: 'Line break before the closing bracket of an inline note or editorial mark'
date: 2026-12-30
description: 'Extends the trailing line break rule for links, images and spans to inline notes and the four editorial marks.'
status: done
braid:
  strand: bd-c0mqlslk
  priority: P3
  labels: [tree-sitter]
---

Follow-up to [the plan for links, images and spans](2026-12-30-link-text-trailing-line-break.md)
(<https://github.com/quarto-dev/q2/issues/1836>, PR #1841).

## Overview

**Before.** A closing `]` at the start of a line was a parse error in inline
notes and in insert, delete, highlight and comment marks:

```markdown
A claim.^[A long note
]
```

**After.** All five parse, and the trailing break is dropped. A hard break
before the `]` is kept.

**Approach.** The five rules in `grammar.js` use `_bracketed_inlines`, added
for links, in place of `_inlines`. Block-quote and list continuation markers
are therefore handled the same way. Editorial marks already get their text
from a `content` node, where pampa drops the break. An inline note has no
`content` node, so its visitor in `treesitter.rs` calls the same helper,
`drop_trailing_soft_break`.

Not covered: quotes and strikeout, whose closers come from the external
scanner, and an inline note that holds only a line break.

## Work items

- [x] Failing tests: `test_bracket_trailing_line_break.rs`, corpus files
- [x] Grammar rules, regenerated parser and error table
- [x] Drop the trailing break in inline notes
- [x] Verify
