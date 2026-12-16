---
title: "html: center captioned standalone figures"
date: 2026-12-08
description: "fig-align had no effect on a captioned standalone figure because the image was written bare inside the figure element."
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1515 (wrap_standalone_figure in crossref_render.rs; smoke-all lightbox fixtures)
---

Strand: bd-w4xjrndv. Issue: <https://github.com/quarto-dev/q2/issues/1500>.

## Overview

Before this fix, `![hello](img.jpg){fig-align="center"}` rendered as
`<div class="quarto-figure quarto-figure-center"><figure><img>…<figcaption>`.
The theme aligns figure content only through
`.quarto-figure-<align> > figure > p` (`resources/scss/bootstrap/_bootstrap-rules.scss`),
so the image stayed at the left. Quarto 1's `htmlImageFigure` puts the
image in a `Para`, which gives `<figure><p><img></p><figcaption>`.

After this fix, `wrap_standalone_figure`
(`crates/quarto-core/src/transforms/crossref_render.rs`) turns a figure's
lone-image `Plain` (an image, or a link around one) into a `Para`, which
matches the Quarto 1 DOM.

Follow-on adjustments:

- The llms markdown view (`crates/quarto-core/src/transforms/llms.rs`) turns
  that `Para` back into a `Plain`, so the companion still writes
  `![caption](img)`.
- The reveal.js theme (`resources/scss/revealjs/quarto-revealjs.scss`) now
  ports the `> figure > p` half of Quarto 1's alignment rule, which had
  nothing to match before.
- The lightbox smoke-all fixtures asserted the old bare `figure > img`
  shape. They now assert `figure > p`, as Quarto 1's 7516-b.qmd does.

## Work items

- [x] Unit test: the standalone figure's content is a `Para` holding the image
- [x] Wrap the lone-image `Plain` in a `Para` in `wrap_standalone_figure`
- [x] Keep the llms companion's `![caption](img)` form
- [x] reveal.js `> figure > p` alignment rules
- [x] Update the lightbox smoke-all regexes
