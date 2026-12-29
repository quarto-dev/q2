---
title: 'Reveal.js: write include-before-body to the deck'
date: 2026-12-29
description: 'Text from include-before-body now appears right after the opening body tag of a Reveal.js deck.'
status: done
braid:
  strand: bd-ukhfwn9v
---

## Overview

GitHub issue: <https://github.com/quarto-dev/q2/issues/1753>

`include-before-body` and `quarto.doc.include_text("before-body", ...)` had no
effect on Reveal.js decks. Both reach `rendered.includes.before-body`, but
`render_revealjs_document` (`crates/quarto-core/src/revealjs/assemble.rs`) builds
the deck by hand and wrote only the `header` and `after-body` slots.

It now writes the `before-body` slot right after the opening `body` tag, before
the `.reveal` element, as Quarto 1 does.

Not changed: the draft banner in decks (bd-4c7n9o1h) and the preview.

## Work items

- [x] Unit test and end-to-end tests (YAML key and Lua filter), seen failing first
- [x] Write the slot in `render_revealjs_document`
- [x] Check the output of the real binary
