---
title: 'EPUB: keep fig-alt on a captioned image'
date: 2026-12-28
description: 'A captioned image keeps its alt text in an EPUB instead of getting an empty alt.'
status: done
braid:
  strand: bd-aby61030
---

## Overview

GitHub issue: <https://github.com/quarto-dev/q2/issues/1794>

An image with both a caption and `fig-alt` got `alt=""` in an EPUB. q2 folds
`fig-alt` into the image's alt inlines, and the vendored Quarto 1 filters discard
those inlines for HTML-family output: `layout/pandoc3_figure.lua` for a `Figure`,
`customnodes/floatreftarget.lua` for every image in a float.
`quarto-post/html.lua` later turns `fig-alt` into `alt`, so an alt text spelled as
`fig-alt` survives.

`encode_standalone_image_alt` (`pandoc_filters/image_alt_encode.rs`) already
respells the alt that way for `Figure` images on the TeX family. For EPUB it now
does so for images in a `Figure` or a float, when the alt differs from the nearest
enclosing caption. The new `ImageContext::captioned_alt` in
`transforms/image_walk.rs` reports that.

The float filter strips every image, so alt text on images in a captioned table,
or beside text in a figure div, was lost too and now survives.

Not changed: an image with a caption and no alt text of its own still gets
`alt=""` in an EPUB, and other formats are untouched.

## Work items

- [x] EPUB tests in `tests/integration/fig_alt.rs`, seen failing first
- [x] `captioned_alt` in the image walk
- [x] Move the alt for EPUB in `encode_standalone_image_alt`
- [x] Compare the EPUB before and after with the real binary, including linked images, subfigures and layouts
