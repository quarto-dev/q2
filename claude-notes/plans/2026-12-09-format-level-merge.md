---
title: 'quarto-config: format-level settings merge with top-level ones'
date: 2026-12-09
description: 'A setting under format.html now merges with the top-level setting of the same name (lists join, maps merge), as in Quarto 1, instead of replacing it.'
status: done
braid:
  strand: bd-tbmfxolo
  priority: P2
  labels: [quarto-config]
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1524> ·
**Strand:** bd-tbmfxolo

## Overview

`resolve_format_config` (`crates/quarto-config/src/format.rs`) flattens one
metadata layer for a target format. For every key under `format.<fmt>`, it
removed the top-level entry of the same name and pushed the format's value in
its place, with only `execute:` merged one level deep. So a project with
top-level `filters: [a.lua]` and `format: html: filters: [b.lua]` ran only
`b.lua`, linked only the format's `css`, and lost the top-level keys of a map.

Quarto 1 merges the two levels with its usual config merge. Now the format's
entries merge over the top level with the rules `MergedConfig` uses between
metadata layers: two lists join (top-level entries first), two maps merge key
by key and recursively, and any other pair, or a `!prefer` value, replaces.
The new `merge_entries` and `merge_values` helpers replace the execute-only
`merge_execute_maps`. They keep the `!prefer` tags of the merged values, which
the later merge between layers reads (materializing a `MergedConfig` would
drop them).

## Work items

- [x] Unit tests in `format.rs`: lists join, maps merge, nested merge, `!prefer` replaces and keeps its tag, mismatched kinds replace.
- [x] Replace the remove-and-push loop with `merge_entries`.
- [x] End-to-end test in `crates/quarto-core/tests/integration/filter_paths.rs` mirroring the issue's repro (filters, css, a map).
