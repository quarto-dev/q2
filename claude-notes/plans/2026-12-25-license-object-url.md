---
title: 'Link a license object to its url in the Reuse section'
date: 2026-12-25
description: 'A `license` object with a `url` gets a View License link in the Reuse section, as in Quarto 1.'
status: done
braid:
  strand: bd-2xu0fnvr
---

Issue: [GH #1727](https://github.com/quarto-dev/q2/issues/1727)

## Overview

`create_license_section` (`crates/quarto-core/src/transforms/appendix.rs`) read
the `text` or `type` of a `license` object and never its `url`. It now appends a
`rel="license"` link to the `url` after the text, as Quarto 1 does. The label is
the localized `appendix-view-license` term in parentheses: "(View License)".

`LinkRewriteTransform` runs before the appendix exists, so the section resolves
the `url` itself, with the helpers the navigation links use:
`resolve_metadata_path` (relative to the file that declares it, or to the
project root for a leading `/`), then `resolve_href_for_html` (`.qmd` to the
output page, relative to the current page).

The Creative Commons links for string licenses are GH #1725 (bd-o5bxhu2z) and
are not part of this change. An object without `text` or `type` still has no
Reuse section.

## Work items

- [x] Failing unit, `render_to_file` and website tests
- [x] Emit the link and resolve its `url`
- [x] List `license.url` in the path-resolution inventory
- [x] Render the issue's example with `q2`
