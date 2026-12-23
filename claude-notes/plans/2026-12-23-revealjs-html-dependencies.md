---
title: 'revealjs: link HTML dependencies registered by filters (bd-066us9z7)'
date: 2026-12-23
description: 'Links the scripts and stylesheets of `quarto.doc.add_html_dependency` in revealjs decks, where they were copied but never loaded.'
status: done
---

Strand: bd-066us9z7. Issue: <https://github.com/quarto-dev/q2/issues/1703>.

## Overview

`store_html_dependencies` (`crates/quarto-core/src/dependency.rs`) stores the files of an HTML
dependency as `css:{name}:…` / `js:{name}:…` artifacts under `libs/`. For `format: html`,
`ApplyTemplateStage` links every `css:` / `js:` artifact. Its revealjs branch collected only
`css:revealjs:*` / `js:revealjs:*`, to keep Bootstrap out of decks, so dependencies were copied but
not linked.

The branch now also collects the artifacts under `libs/`, which only HTML dependencies use:

- Stylesheets are linked before all of the deck's own sheets, so the theme wins the cascade, as in
  Quarto 1. The user's `css:` entries still come last.
- Scripts are loaded in `<head>`, between the math block and the header includes, as in the HTML
  template.
- The `attribs` of an entry are written on its tag.

The same store function serves engine dependencies (htmlwidgets) and the built-in `kbd` and `video`
shortcodes, so those are linked in decks too.

## Work items

- [x] Failing test: `revealjs_links_html_dependencies` in
  `crates/quarto-core/tests/integration/format_css.rs`
- [x] `is_html_dependency` in `dependency.rs`; collect dependencies in the revealjs branch of
  `apply_template.rs`
- [x] Emit stylesheet attributes and head scripts in `render_revealjs_document`
- [x] Render the issue's example with `q2`, plus a deck with `kbd` and `video`
