---
title: "A page's own canonical-url is ignored on a website (bd-pfmljqne)"
date: 2026-12-25
description: 'The canonical-url a page sets now wins over the one composed from site-url.'
status: done
braid:
  strand: bd-pfmljqne
---

Issue: <https://github.com/quarto-dev/q2/issues/1728>

## Overview

- **Before:** `apply_canonical_url`
  (`crates/quarto-core/src/transforms/website_canonical_url.rs`) set
  `canonical-url` on every page of a website with a `site-url`, and never read
  the value the page had set.
- **After:** a URL is used as written and `false` removes the link. A page
  without the key, or with `true`, keeps the composed link.

"As written" needs a second change. Front-matter strings are read as markdown,
which turned `a--b` into an en dash and dropped the underscores of `/_x_/`.
`canonical-url` joins the plain-string keys in
`crates/pampa/src/pandoc/meta_annotations.rs`, which exists for this purpose.

`canonical-url: true` without a `site-url` (GH #1729) is separate and out of
scope.

## Work items

- [x] Failing unit tests for the transform and the annotation, and a failing
      render test in `website_post_render.rs`
- [x] Keep the page's value in `apply_canonical_url`
- [x] Read `canonical-url` as a plain string
- [x] Render the issue's example with `q2 render`
