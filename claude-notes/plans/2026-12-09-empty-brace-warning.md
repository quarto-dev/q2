---
title: "Warn when an empty `{}` is attached to nothing (GH #1542)"
date: 2026-12-09
description: "An unattached empty brace pair in running text is dropped silently; add a Q-2-64 warning."
status: done
---

**Strand:** bd-245wko5r ·
**Issue:** <https://github.com/quarto-dev/q2/issues/1542>

## Overview

An empty `{}` in running text parses as a standalone `attribute_specifier`.
Outside the places where it attaches (after math, at the end of a heading or
table caption, or as the attribute of a span, link, image, code span, div or
code block) no element takes it, and the writers drop it. So
`An empty dict {} is the default.` rendered as `An empty dict  is the default.`
with no diagnostic. A non-empty run such as `{guid}` is a parse error, Q-2-41.

Q-2-41's message ("Curly braces are reserved for attribute syntax ... If you
meant to attach an attribute ...") is an error for text that fails to parse; `{}`
parses fine, so it gets its own warning, Q-2-64, with the same escaping hint.

The check runs where the CST `attribute_specifier` is converted
(`crates/pampa/src/pandoc/treesitter.rs`, `empty_attribute_is_unattached`),
because several containers (span and link text, quotes, headings, table cells)
discard a standalone attribute during conversion, before postprocess could see
it. It warns when the specifier's parent is an inline container, except after
math and at the end of a heading or caption.

## Work items

- [x] Failing test: `crates/pampa/tests/integration/test_empty_brace_warning.rs`
  (every inline container, plus attached and escaped cases that stay silent)
- [x] Warning in `treesitter.rs`
- [x] Catalog entry Q-2-64, docs page `docs/errors/markdown/Q-2-64.qmd`, sidebar
- [x] Verify (pampa tests, clippy, Windows clippy, xtask lint, notes render)

## Notes

The first full `q2 render --strict claude-notes` with the warning found 12
`{}` in existing notes (`elem:walk{}`, `p{}`, `Wrap in {}`, ...). Every one was
a real instance of the bug: the braces were missing from the rendered note.
They are now in code spans.

The code was Q-2-63 until a merge from `main` brought in another Q-2-63
(unmatched closing bracket, #1551); this diagnostic was renumbered to Q-2-64.
