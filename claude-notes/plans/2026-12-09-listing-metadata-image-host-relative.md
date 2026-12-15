---
title: 'listings: publish meta.listings item image relative to the host page'
date: 2026-12-09
description: 'The image of a listing item in meta.listings is now relative to the host page, as path already is, so pandoc.Image(it.image) works on pages in subfolders.'
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1559 (host_relative_url for item image in crates/quarto-core/src/project/listing/metadata.rs, with unit test)
braid:
  strand: bd-gke1lqjm
  priority: P2
  labels: [listings]
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1553> ·
**Strand:** bd-gke1lqjm

## Overview

**Before.** `item_to_config_value`
(`crates/quarto-core/src/project/listing/metadata.rs`) published an item's
`image` as stored. After hydration's rebase (bd-qv2lsab0) that value is
relative to the project root. `path` in the same map is already relative
to the host page. On a host page in a subfolder, `pandoc.Image({}, it.image)`
resolved the image from the page's directory and missed it (Q-5-6, and a
broken `src`).

**After.** `image` is published as
`helpers::host_relative_url(image, host_dir)`, the helper `image_html`
already uses. On `sub/page/index.qmd`, `sub/page/thumb.png` is published
as `thumb.png`. Remote URLs and `data:` URIs pass through. At the project
root nothing changes.

The template binding (`binding.rs`, `$it.image$`) hands the stored value
to templates the same way. That is a different contract, so it is filed
separately as bd-558gc3iy rather than changed here.

## Work items

- [x] Unit test `image_is_host_relative` in `metadata.rs` (fails before the fix)
- [x] Publish `image` through `host_relative_url`
- [x] Docs: the `image` row of the Lua item table in `docs/guides/projects/listings.qmd`
- [x] File bd-558gc3iy for the template binding's `$it.image$`
