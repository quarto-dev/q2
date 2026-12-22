---
title: "HTML: stop callout options leaking onto the callout div"
date: 2026-12-18
description: "Drop the appearance, icon, and collapse callout options from the rendered .callout div's attributes, as Quarto 1 does."
status: done
---

Strand: `bd-ivik2csi`. Issue: <https://github.com/quarto-dev/q2/issues/1655>.

## Overview

`CalloutResolveTransform` (`crates/quarto-core/src/transforms/callout_resolve.rs`,
`resolve_callout`) clones every source attribute of a callout onto the
outer `.callout` div and removes only `title` (GH #1600). The other
options `convert_div_to_callout` in `callout.rs` consumes into
`plain_data` (`appearance`, `icon`, `collapse`) therefore render as
`data-appearance`, `data-icon`, and `data-collapse`. Quarto 1 emits none
of them.

New behaviour: `resolve_callout` drops those three keys too. They stay on
the Callout node's attr, so filters can still read them; other user
attributes (e.g. `data-foo`) are kept.

## Work items

- [x] Regression tests in `callout.rs` (next to the #1600 tests) that the
      resolved outer div carries none of `appearance`, `icon`, `collapse`,
      and still keeps an unrelated attribute
- [x] Remove the three keys in `resolve_callout`
- [x] Verify: nextest, clippy (host and Windows), fmt, xtask lint, notes
      render, end-to-end render

## Verification

`q2 render` on the issue's reproduction (plus a `collapse="true"` callout
with `data-foo="bar"`) now emits, inspected by hand:

```html
<div class="callout callout-style-simple callout-note no-icon callout-titled">
<div class="callout callout-style-default callout-tip no-icon callout-titled">
<div class="callout callout-style-default callout-warning callout-titled" data-foo="bar">
```
