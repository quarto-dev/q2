---
title: "Collapsible callouts: a keyboard-operable toggle"
date: 2026-12-28
description: "Make the collapse toggle of an HTML callout a real button, named after the callout's title."
status: done
---

Strand: bd-vl6mrrea. Issue: <https://github.com/quarto-dev/q2/issues/1793>.

## Overview

A collapsible callout's header was a `div` with `data-bs-toggle` and no role or
`tabindex`, so a keyboard couldn't open the callout. Its `aria-label` was
"Toggle callout" for every callout.

`build_titled_content` in
`crates/quarto-core/src/transforms/callout_resolve.rs` now emits
`.callout-btn-toggle` as a `<button type="button">` that carries the Bootstrap
toggle attributes, `aria-controls` and `aria-expanded`. `aria-labelledby` names
it after the title container (`callout-N-title`).

- The header keeps its toggle attributes, so a click anywhere on it still
  works. A click on the button toggles once, because Bootstrap's delegated
  handler acts on the innermost match only.
- Output without Bootstrap's JS (reveal.js, `minimal`, `theme: none`) keeps the
  old markup. A button there would be a dead tab stop.
- `q2 preview` has no interactive toggle at all; that is bd-8nof7.

## Work items

- [x] Failing unit test, then the button in `callout_resolve.rs`
- [x] Button reset in `_bootstrap-rules.scss`, noted in `resources/vendored.toml`
- [x] Smoke test (`callouts-matrix.qmd`)
- [x] Re-capture the single-doc `styles.css` hash
- [x] Check Tab, Enter, Space and mouse clicks in Chrome
