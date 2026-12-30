---
title: '`title-slide-attributes` reach the reveal.js title slide (bd-6vhx4yxc)'
date: 2026-12-30
description: 'The entries of `title-slide-attributes` are written on the title slide of a revealjs deck.'
status: done
braid:
  strand: bd-6vhx4yxc
---

Issue: <https://github.com/quarto-dev/q2/issues/1833>

## Overview

- **Before:** `build_title_slide` (`crates/quarto-core/src/revealjs/transform.rs`)
  gave the title slide an empty attribute map, so the option was dropped
  silently.
- **After:** every scalar entry is an attribute of the title slide, under the
  name it was given. `class` adds to the slide's classes and `id` is ignored. A
  deck without a title slide ignores the option.

## Decisions

- **No `data-` prefix.** The HTML writer adds `data-` to unknown attribute
  names. It skips that for the title slide only (`write_attr_with` in
  `crates/pampa/src/writers/html.rs`).
- **Values are not markdown.** `title-slide-attributes` joins the annotation
  table in `meta_annotations.rs`, so front matter does not turn `a--b` into an
  en dash.
- **Paths.** `data-background-image`, `data-background-video` and
  `data-background-iframe` go through `resolve_config_asset`, as `logo` does.
  `ResourceCollectorTransform` already copies the images and videos of a slide,
  so the transform only computes the URL. A value from a Lua filter is written
  as it is.
- **Extensions.** The three path keys are in `FORMAT_ASSET_PATTERNS` and
  `FRAGMENT_PATH_PATTERNS`. An extension's image is served from its
  `_extensions/` copy in the output, as an extension's `logo` is (Quarto 1 uses
  `site_libs/` in a website).

## Out of scope

- `title-slide-style`, `center-title-slide` and `format-resources` (left for
  later by the issue).
- `q2 preview` drops the key-value attributes of every slide; it has its own
  strand.

## Work items

- [x] Failing tests (`revealjs_format.rs`, `revealjs_website.rs`)
- [x] Read the option in `build_title_slide`
- [x] Writer exemption, annotation rows, path-table rows
- [x] User docs and the path inventory
