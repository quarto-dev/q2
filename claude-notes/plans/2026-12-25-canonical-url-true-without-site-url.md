---
title: "canonical-url: true without a site-url writes a link to a page named true (bd-66zobshe)"
date: 2026-12-25
description: 'With no site-url to compose a URL from, canonical-url: true emits no canonical link.'
status: done
braid:
  strand: bd-66zobshe
---

Issue: <https://github.com/quarto-dev/q2/issues/1729>

## Overview

- **Before:** `apply_canonical_url`
  (`crates/quarto-core/src/transforms/website_canonical_url.rs`) did nothing
  when it could not compose a URL (no `site-url`, or no output href). The HTML
  template then printed the raw metadata value, `true`, as the `href`.
- **After:** in those cases a `canonical-url: true` is removed, so the page has
  no canonical link, as in Quarto 1. A URL set by the page is still used.

A page's own value on a website with a `site-url` (GH #1728, PR #1778) is
separate and out of scope.

## Work items

- [x] Failing unit tests, and a failing single-document render test in
      `website_post_render.rs`
- [x] Drop `true` in `apply_canonical_url` when no URL can be composed
- [x] Render the issue's example with `q2 render`
