---
title: "lua: add_html_dependency writes head and links"
date: 2026-12-30
description: "Issue 1744: quarto.doc.add_html_dependency ignored its head and links fields. Both are now written in the document head, through the same path as meta."
status: done
---

**Strand:** bd-0g2xcvt1 ·
**Issue:** <https://github.com/quarto-dev/q2/issues/1744>

## Overview

Current behaviour: `quarto.doc.add_html_dependency` lists `head` and `links`
in `UNSUPPORTED_FIELDS` (`crates/pampa/src/lua/quarto_doc.rs`), so it warns
Q-11-1 and writes nothing.

New behaviour: both are supported. After the dedup early-return (so once per
distinct dependency), each `links` entry becomes a `<link rel href type>` tag
and `head` is added unchanged, through the in-header text includes that `meta`
already uses.

Position: the text includes come after the scripts of all dependencies, while
Quarto 1 writes `head` before the scripts of a later dependency. A maintainer
accepted the later position in the issue. The guide documents it.

HTML only: the in-header includes also reach LaTeX and Typst output. On `main`,
a dependency with `meta` makes a Typst render fail ("unclosed label"). Without
a guard, `head` and `links` would turn from a warning into the same failure,
so the shared code now adds the tags only when `FORMAT` is an HTML format. That
fixes `meta` too.

`href` is written as given. Quarto 1 joins a relative `href` with the working
directory, which gives a file system path that a published page cannot use.

`serviceworkers` stays unsupported (issue 1505).

## Work items

- [x] Unit tests: tags, order, escaping, dedup; invalid `links`; HTML formats
      only. Retarget the unsupported-field tests to `serviceworkers`.
- [x] Smoke-all fixture `filters/html-dependency-head-links.qmd`.
- [x] `dep_link_tags`, and the shared emission of `meta`, `links` and `head`.
- [x] Guide: `docs/guides/authoring/lua-filters.qmd`.
