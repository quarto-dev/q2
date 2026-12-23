---
title: 'revealjs: leave pinch zoom enabled (#1695)'
date: 2026-12-23
description: 'Drops the zoom limits from the viewport tag of revealjs decks.'
status: done
---

Strand: bd-uuvtvkc9. Issue: [#1695](https://github.com/quarto-dev/q2/issues/1695).

## Overview

The deck scaffold in `render_revealjs_document` (`crates/quarto-core/src/revealjs/assemble.rs`) hard-coded a viewport tag with `maximum-scale=1.0, user-scalable=no`. In browsers that honor those limits, a reader could not pinch to zoom in on a slide. The tag is now `width=device-width, initial-scale=1.0`. No other q2 template sets zoom limits.

## Work items

- [x] Unit test: the assembled deck has one viewport tag, without zoom limits (failed before the fix)
- [x] Remove the limits from the scaffold
- [x] Render the issue's example with `q2` and inspect the tag
