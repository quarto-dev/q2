---
title: 'websites: markdown in sidebar section titles'
date: 2026-12-09
description: 'A sidebar `section:` title is parsed as inline markdown, so it renders formatted in the sidebar and both breadcrumb instances, with page-relative image paths.'
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1557 (sidebar section path in transforms/config_markdown.rs; tests in breadcrumbs_pipeline.rs)
braid:
  strand: bd-xygsu15r
  priority: P2
  labels: [parity, websites]
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1546> · **Strand:** bd-xygsu15r

## Overview

Before: `section: "**Bold** and *italic*"` in `_quarto.yml` reached the
page as literal text, in the sidebar and in the breadcrumbs, because
`section` was not in `MARKDOWN_CONFIG_PATHS`
(`crates/quarto-core/src/transforms/config_markdown.rs`). Sibling item
`text:` values were already parsed.

After: `website.sidebar.contents.**.section` and
`sidebar.contents.**.section` are registered, so section titles become
inlines at any depth. The sidebar already rewrote Link/Image targets in
section text (`sidebar_render.rs::rewrite_hrefs`); the two breadcrumb
renderers (`breadcrumbs_render.rs`, `secondary_nav_render.rs`) now run
crumb text through `rewrite_config_text` too, so an image in a title
resolves page-relative there as well.

Section ids come from the entry's tree position (`default_section_id`)
or an explicit `id:`, never from the title text, so they don't change.
The search index's crumbs use `as_plain_text()`, which flattens inlines.

## Work items

- [x] Integration test in `breadcrumbs_pipeline.rs` (the issue's repro):
  sidebar and both breadcrumb instances, positional ids, page-relative image
- [x] Unit test in `config_markdown.rs`: `section` parsed at depth, `id`/`href` stay scalar
- [x] Register the two `section` paths
- [x] Rewrite crumb text targets in both breadcrumb renderers
