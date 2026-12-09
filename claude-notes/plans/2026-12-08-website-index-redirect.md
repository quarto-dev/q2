---
title: "website: root index.html redirect when the project has no index page"
date: 2026-12-08
description: "Port Quarto 1's ensureIndexPage so a website with no index.qmd still serves its root URL (GH #1509)."
status: done
---

Strand: `bd-h9jo226s`. Issue: <https://github.com/quarto-dev/q2/issues/1509>.

## Overview

**Before.** A website project with no `index.qmd` renders no
`_site/index.html`, so the deployed site's root URL is a 404. Quarto 1's
`websitePostRender` ends with `ensureIndexPage`
(`src/project/types/website/website-navigation.ts`), which writes a
redirect page to the first input's output href when the output dir has no
`index.html`.

**After.** `WebsiteProjectType::post_render` (`project/orchestrator.rs`)
ends with `write_root_index_redirect` (`project/website_post_render.rs`).
If the render produced at least one HTML page, the project has no root
`index.*` page, and `<output_dir>/index.html` does not exist, it writes
Quarto 1's `redirect-simple.ejs` page pointing at the first linkable HTML
page in project-file order. Hidden drafts are skipped. The root-page check
uses the project's profiles, not the output dir, because a render of one
named file (`q2 render two.qmd`) leaves the index page unrendered; profile
hrefs follow the project's format, hence the `.html` filter on the target.
The HTML-output check matches Quarto 1, which calls `websitePostRender`
from books only when there is web output, so a book rendered to PDF gets no
stray `index.html`. Books delegate to the website hook, so an HTML book
gets the same behaviour.

## Work items

- [x] Integration tests in `tests/integration/website_post_render.rs`:
      the redirect is written without `index.qmd`, and not written over a
      rendered `index.qmd`.
- [x] `write_root_index_redirect` + `render_root_redirect`, reusing
      `aliases::html_escape`.
- [x] Call it last in the website post-render hook list.
- [x] Update `website_aliases` expectations: that fixture has no root page,
      so it now gets the redirect.
