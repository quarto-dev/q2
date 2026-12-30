---
title: 'Load HTML dependencies in registration order'
date: 2026-12-30
description: 'Makes the scripts and stylesheets of add_html_dependency load in the order they are added, after the theme and the scripts that Quarto ships.'
status: done
braid:
  strand: bd-comxczd1
  priority: P2
  labels: [lua]
---

Issue: <https://github.com/quarto-dev/q2/issues/1820>

## Overview

**Before.** `collect_artifact_urls_where` in `apply_template.rs` sorts by
`(link_order, key)`. Every file of an HTML dependency had `link_order` 0, so
the files loaded in alphabetical order, mixed with Quarto's own assets. A
plugin could load before its library, and the name of a dependency decided
which side of the theme its stylesheet was on.

**After.** `store_html_dependencies` numbers the files from 1000 in
registration order. The next number is read from the store, so the order
continues across engines, filters and shortcodes. The numbers are above those
of the theme (10 to 30) and the dashboard scripts (10 to 13), so dependencies
load last, as in Quarto 1. `plan_record_dependencies` uses the same order, so
the preview of a record matches the render.

A `revealjs` deck still links dependency stylesheets before the deck theme.
`apply_template.rs` collects the two groups separately, so only the order
within the dependency group changes there.

## Work items

- [x] Tests that fail first: unit tests in `dependency.rs`, and renders in
      `tests/integration/html_dependency_order.rs`
- [x] Number the files in `store_html_dependencies`
- [x] Use the same order in `plan_record_dependencies`
- [x] Update the comments about `link_order`, and the Lua filters guide
