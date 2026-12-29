---
title: 'Port `quarto.brand` to the q2 Lua environment (issue 1737)'
date: 2026-12-29
description: 'Give Lua filters, shortcodes and lmd cells the five `quarto.brand` functions of Quarto 1, with color and length conversion done in Rust.'
status: done
braid:
  strand: bd-k2nrlocb # related: bd-qnylgu69 (brand shortcode), bd-pqj37chw (Lua API parity)
  priority: P2
  labels: [lua, parity]
---

## Overview

`quarto.brand` is `nil` in the Lua environment q2 runs itself: every filter for
HTML and Reveal.js, all shortcodes, and filters before `quarto` in the other
formats. This plan ports all five functions: `has_mode`, `get_color_css`,
`get_color`, `get_typography` and `get_logo`.

Three of them are lookups. `get_color` and `get_typography` need a design,
because Quarto 1 implements them with its Typst CSS module (`typst_css.lua`),
which q2 should not depend on.

Triage, repro and recorded output of both versions:
`claude-notes/issue-reports/1737/`.

## Findings

**The data already exists.** `quarto_sass::resolve_brand_modes` loads the
brand, and returns a dark half only when the brand defines one.
`pandoc_filters/typst_brand.rs` builds Quarto 1's `processedData` shape.
`LuaOptions.host` (`HostContext`) already carries per-document values into both
the filter and the shortcode environment.

**Quarto 1 leaks Typst syntax into other formats.** In HTML and docx,
`get_typography` returns `rgb("#0066cc")` for a literal color and `0.9*12pt`
for `0.9rem`. Neither is valid CSS.

**Quarto 1's Typst conversion is incomplete.** In Typst, `get_color` returns
`nil` for `rebeccapurple` and for `hsl(...)`. CSS `red` becomes Typst's own
`red`, which is `#ff4136`.

**After `quarto`, docx has no brand.** The module is there, but `has_mode` is
false for both modes, because only the Typst target sends the `brand` filter
param. Quarto 1 sends it for every format.

**A dark-only brand is lost.** From reading `resolve_both_halves`:
`brand: {dark: slate.yml}` resolves to no brand. Quarto 1 has a smoke test
that expects `has_mode('dark')` to be true and `has_mode('light')` false.

## Design

### q2 computes, Lua looks up

quarto-core resolves the brand and converts its values for the output format,
then puts the result in a new field, `HostContext.brand`. pampa registers the
five functions over that data, and gains no brand or CSS dependency.

- `quarto.brand` is always registered. Without a brand, `has_mode` returns
  false and the other functions return `nil`.
- The brand is resolved only when `brand:` is set and Lua is going to run.
- Each call returns a fresh table, so a filter cannot change what the next one
  sees.

### What each function returns

- **`has_mode(mode)`, `get_color_css(mode, name)`, `get_logo(mode, name)`**:
  as in Quarto 1. Logo paths are relative to the project directory.
- **`get_color(mode, name)`**: the CSS value as written. In Typst, an
  `rgb("#rrggbb")` expression, or `rgb("#rrggbbaa")` for a translucent color.
- **`get_typography(mode, name)`**: `color` and `background-color` follow
  `get_color`, for brand names and for literal colors. `size` stays CSS, except
  in Typst: `px` becomes `pt`, `%` becomes `em`, and `rem` is multiplied by the
  base size. The other fields are unchanged.
- A mode other than `light` or `dark` is a Lua error, as in Quarto 1.
- A value that cannot be converted returns `nil`, with a warning at the Lua
  line that asked for it.

### Conversion mechanism

- **Colors**: the `color` crate (0.3.3). It parses CSS color syntax, including
  all named colors and `hsl()`. It is already in `Cargo.lock` through
  hephaestus, but only for native builds; this would add it to the WASM build,
  which has to be checked.
- **Lengths**: a small function in `quarto-brand`, next to the color one.

`cssparser` is also in the tree, but it only tokenizes: we would write the
color functions ourselves.

## Work items

### Phase 0: triage

- [x] Topic branch `issue-1737`, strand, repro and probe fixtures, triage doc
- [x] Pre-flight `cargo xtask verify --skip-hub-build`: every step green, over
  two runs, after rebuilding a stale WASM

### Phase 1: failing tests

- [x] `quarto-brand`: color conversion (hex, short hex, alpha, named, `rgb()`,
  `hsl()`, `transparent`, invalid) and length conversion (each unit, `rem` with
  and without a base size, invalid)
- [x] pampa: the five functions with a brand, with one mode, and with no brand;
  the bad-mode error; the warning location; the same table in the shortcode
  environment
- [x] `resolve_brand_modes` with a dark-only brand
- [x] Smoke tests: Quarto 1's four `dark-mode/lua-brand` documents, the issue's
  repro, a shortcode, and a Typst filter placed before `quarto`
- [x] A docx filter after `quarto` that reads a brand color
- [x] `crates/pampa/tests/wasm_lua.rs`: `quarto.brand` in the WASM state

### Phase 2: brand data

- [x] Add the conversions to `quarto-brand`
- [x] Move the `processedData` builder out of `typst_brand.rs`, so the Typst
  param and the Lua data share it
- [x] Let `resolve_brand_modes` report a dark-only brand, and update its other
  caller, the execute info for code cells

### Phase 3: Lua API

- [x] Add `HostContext.brand`, and register `quarto.brand` from it
- [x] Fill it for user filters, shortcodes and lmd cells

### Phase 4: filters after `quarto`

- [x] Send `brand` and `brand-mode` for every Pandoc format, not only Typst
- [x] Re-record the Pandoc recordings if they change: none did

### Phase 5: docs and verification

- [x] Document `quarto.brand` in `docs/guides/authoring/lua-filters.qmd`, with
  its differences from Quarto 1
- [x] Render the issue's repro and the probe end to end
- [x] Full `cargo xtask verify`, including the WASM leg

## Decisions

Approved on 2026-12-29:

1. **Typst colors** are exact CSS colors, not Quarto 1's output.
2. **Typst filters after `quarto`** keep Quarto 1's own `brand.lua`, from the
   `resources/pandoc-resources` subtree, which q2 never edits. Its values can
   differ from the ones a filter before `quarto` sees.
3. **Phase 4** is part of this PR.

## Implementation notes

- `rem` sizes in Typst are multiplied out (`10.8pt`), where Quarto 1 returned
  the expression `0.9*12pt`.
- A brand that does not load now fails a render that has a filter or an lmd
  cell before the script runs, and fails every Pandoc format. Before, only the
  formats that style the page with the brand reported it.
- `resolve_brand_variants`, which Typst uses, still ignores a dark-only brand.
- An `hsl()` brand color fails the Typst compile in both versions. That is the
  vendored `typst-brand-yaml.lua`, not `quarto.brand` (bd-6bvkglge).

## Out of scope

- The `brand` shortcode (bd-qnylgu69), which can reuse this data.
- The wider Lua environment design in issue 1743.
