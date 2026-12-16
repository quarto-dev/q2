---
title: 'Callout title option no longer leaks as an HTML title attribute (bd-6ceuyo9u)'
date: 2026-12-16
description: 'Port of quarto-cli#15051: the callout `title=` option sets the title but is no longer copied onto the rendered `.callout` div.'
status: done
braid:
  strand: bd-6ceuyo9u
  priority: P2
  labels: [callout]
---

## Overview

GH issue: <https://github.com/quarto-dev/q2/issues/1600>

Current behaviour: `::: {.callout-note title="Titled"}` renders with
`title="Titled"` on the outer `.callout` div (html and revealjs), because
`CalloutResolveTransform` (`crates/quarto-core/src/transforms/callout_resolve.rs`)
copies every original attribute onto that div. Browsers show it as a
tooltip over the whole callout.

New behaviour: the outer div drops the `title` key. The option still
sets the callout title (via the title slot filled in
`crates/quarto-core/src/transforms/callout.rs`), and other attributes
such as `data-foo` are still copied. The key stays on the Callout
CustomNode's attr, so filters can still read it. Matches Quarto 1 after
quarto-cli#15051.

## Work items

- [x] Unit tests in `callout.rs` (id case and `data-foo` case) that fail while `title=` is on the rendered div
- [x] Drop `title` from the outer attrs in `callout_resolve.rs`
- [x] Reword the `title_from_attribute` doc comment in `callout.rs`
- [x] Verify: quarto-core tests, clippy (host + Windows), xtask lint, end-to-end render
